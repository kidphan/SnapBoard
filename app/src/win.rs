//! Moi cuoc goi he thong khong dinh toi giao dien: chup man hinh, clipboard, dan vao app cu, thu muc, tien trinh phu.

use crate::canvas::Area;
use anyhow::{Context, Result, bail, ensure};
use snapboard_core::picture::{PngSource, dib_size, dib_to_frame, png_into_dib};
use snapboard_core::tiles::TileFrame;
use std::ffi::c_void;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HGLOBAL, HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, HBITMAP, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::Storage::FileSystem::{GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_SHIFT, VK_V,
};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
};
use windows::core::{PCWSTR, PWSTR, w};

// ---- Man hinh ----

pub struct Screen {
    pub all: Area,
    /// Phan khong bi thanh tac vu che.
    pub work: Area,
    pub cursor: (i32, i32),
}

/// Man hinh dang chua con tro, toa do diem anh that.
pub fn cursor_screen() -> Screen {
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST), &mut info);
        Screen { all: info.rcMonitor.into(), work: info.rcWork.into(), cursor: (cursor.x, cursor.y) }
    }
}

/// Chup mot lan cho ca khung de hinh khong bi rach, roi lay ra tung dai va nen ngay.
pub fn grab(area: Area) -> Result<TileFrame> {
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, area.w, area.h);
        let old = SelectObject(memory, bitmap.into());
        let copied = BitBlt(memory, 0, 0, area.w, area.h, Some(screen), area.x, area.y, SRCCOPY | CAPTUREBLT);
        SelectObject(memory, old);
        let shared = bitmap.0 as isize;
        let frame = copied.context("Windows không cho chụp màn hình lúc này").and_then(|()| {
            TileFrame::build(area.w as u32, area.h as u32, |top, out| read_lines(shared, area.h, top as i32, area.w, out))
        });
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        frame
    }
}

fn read_lines(bitmap: isize, height: i32, top: i32, width: i32, out: &mut [u32]) -> Result<()> {
    let rows = out.len() as i32 / width;
    // GDI danh so dong tu duoi len.
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: height,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
    let copied = unsafe {
        let dc = CreateCompatibleDC(None);
        let (bitmap, start) = (HBITMAP(bitmap as *mut c_void), (height - top - rows) as u32);
        let bits = Some(out.as_mut_ptr().cast::<c_void>());
        let copied = GetDIBits(dc, bitmap, start, rows as u32, bits, &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        copied
    };
    ensure!(copied == rows, "Không đủ bộ nhớ để chụp màn hình");
    let width = width as usize;
    let (upper, lower) = out.split_at_mut(rows as usize / 2 * width);
    for (a, b) in upper.chunks_exact_mut(width).zip(lower.rchunks_exact_mut(width)) {
        a.swap_with_slice(b);
    }
    Ok(())
}

// ---- Clipboard ----

struct Formats {
    png: u32,
    html: u32,
    rtf: u32,
    /// Dau cua chinh SnapBoard, de khong ghi lai thu minh vua dat vao.
    own: u32,
    /// Trinh quan ly mat khau danh dau noi dung rieng tu bang cac dinh dang nay.
    private: [u32; 2],
    /// Gia tri 0 nghia la khong cho vao lich su.
    history: u32,
}

fn formats() -> &'static Formats {
    static FORMATS: OnceLock<Formats> = OnceLock::new();
    FORMATS.get_or_init(|| unsafe {
        Formats {
            png: RegisterClipboardFormatW(w!("PNG")),
            html: RegisterClipboardFormatW(w!("HTML Format")),
            rtf: RegisterClipboardFormatW(w!("Rich Text Format")),
            own: RegisterClipboardFormatW(w!("SnapBoard.Internal")),
            private: [
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
            ],
            history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
        }
    })
}

struct OpenedClipboard;

impl OpenedClipboard {
    /// App khac co the dang giu clipboard; thu lai trong khoang nua giay.
    fn open() -> Result<Self> {
        for _ in 0..25 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        bail!("Clipboard đang bị ứng dụng khác giữ, thử lại sau giây lát")
    }

    fn has(&self, format: u32) -> bool {
        unsafe { IsClipboardFormatAvailable(format) }.is_ok()
    }

    /// Cho xem thang vung nho cua clipboard, khong chep ra ban rieng.
    fn view<T>(&self, format: u32, max: usize, look: impl FnOnce(&[u8]) -> T) -> Option<T> {
        unsafe {
            let handle = HGLOBAL(GetClipboardData(format).ok()?.0);
            let size = GlobalSize(handle);
            if size == 0 || size > max {
                return None;
            }
            let source = GlobalLock(handle);
            if source.is_null() {
                return None;
            }
            let result = look(std::slice::from_raw_parts(source.cast::<u8>(), size));
            drop(GlobalUnlock(handle));
            Some(result)
        }
    }

    fn read(&self, format: u32, max: usize) -> Option<Vec<u8>> {
        self.view(format, max, <[u8]>::to_vec)
    }

    fn write(&self, format: u32, bytes: &[u8]) -> Result<()> {
        self.give(format, Handover::new(bytes.len(), |target| {
            target.copy_from_slice(bytes);
            Ok(())
        })?)
    }

    fn give(&self, format: u32, memory: Handover) -> Result<()> {
        // Thanh cong thi Windows giu vung nho nay, khong duoc giai phong.
        unsafe { SetClipboardData(format, Some(HANDLE(memory.0.0)))? };
        std::mem::forget(memory);
        Ok(())
    }
}

/// Vung nho se giao cho clipboard; chua giao duoc thi tu giai phong.
struct Handover(HGLOBAL);

impl Handover {
    fn new(size: usize, fill: impl FnOnce(&mut [u8]) -> Result<()>) -> Result<Self> {
        unsafe {
            let memory = Self(GlobalAlloc(GMEM_MOVEABLE, size.max(1)).context("Không đủ bộ nhớ cho clipboard")?);
            let target = GlobalLock(memory.0);
            ensure!(!target.is_null(), "Không đủ bộ nhớ cho clipboard");
            let filled = fill(std::slice::from_raw_parts_mut(target.cast::<u8>(), size));
            drop(GlobalUnlock(memory.0));
            filled.map(|()| memory)
        }
    }
}

impl Drop for Handover {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::GlobalFree(Some(self.0)) };
    }
}

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        unsafe { drop(CloseClipboard()) };
    }
}

pub enum Copied {
    Text { text: String, html: Option<Vec<u8>>, rtf: Option<Vec<u8>> },
    Png(Vec<u8>),
    Picture(TileFrame),
    Files(Vec<String>),
}

const MAX_TEXT: usize = 4 << 20;
const MAX_IMAGE: usize = 256 << 20;

/// None: noi dung rieng tu, do chinh SnapBoard dat vao, hoac dinh dang khong ho tro.
pub fn read_clipboard() -> Result<Option<Copied>> {
    let f = formats();
    let board = OpenedClipboard::open()?;
    let forbidden = board.has(f.history)
        && board.read(f.history, 64).is_some_and(|v| v.iter().take(4).all(|b| *b == 0));
    if board.has(f.own) || f.private.iter().any(|p| board.has(*p)) || forbidden {
        return Ok(None);
    }
    if board.has(CF_HDROP.0 as u32) {
        let files = read_files();
        return Ok((!files.is_empty()).then_some(Copied::Files(files)));
    }
    // Excel, Word dat ca chu lan anh: chu moi la thu nguoi dung can.
    if let Some(bytes) = board.read(CF_UNICODETEXT.0 as u32, MAX_TEXT) {
        let units: Vec<u16> =
            bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect();
        let text = String::from_utf16_lossy(&units);
        if !text.trim().is_empty() {
            let trimmed = |format| board.read(format, MAX_TEXT).map(cut_at_zero);
            return Ok(Some(Copied::Text { text, html: trimmed(f.html), rtf: trimmed(f.rtf) }));
        }
    }
    if let Some(png) = board.read(f.png, MAX_IMAGE) {
        return Ok(Some(Copied::Png(png)));
    }
    // Nen ngay tu vung nho cua clipboard: anh 4K tho nang 33 MB, khong chep them ban nao.
    board.view(CF_DIB.0 as u32, MAX_IMAGE, dib_to_frame).transpose().map(|frame| frame.map(Copied::Picture))
}

fn cut_at_zero(mut bytes: Vec<u8>) -> Vec<u8> {
    if let Some(end) = bytes.iter().position(|b| *b == 0) {
        bytes.truncate(end);
    }
    bytes
}

/// Goi khi clipboard dang mo.
fn read_files() -> Vec<String> {
    unsafe {
        let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32) else { return Vec::new() };
        let drop = HDROP(handle.0);
        (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                String::from_utf16_lossy(&name[..len])
            })
            .collect()
    }
}

fn replace_clipboard(items: &[(u32, Vec<u8>)]) -> Result<()> {
    let board = OpenedClipboard::open()?;
    unsafe { EmptyClipboard()? };
    for (format, bytes) in items {
        board.write(*format, bytes)?;
    }
    board.write(formats().own, &[1])
}

pub fn write_text(text: &str, html: Option<&[u8]>, rtf: Option<&[u8]>) -> Result<()> {
    let f = formats();
    let wide: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let mut items = vec![(CF_UNICODETEXT.0 as u32, wide)];
    for (format, bytes) in [(f.html, html), (f.rtf, rtf)] {
        if let Some(bytes) = bytes {
            items.push((format, [bytes, &[0]].concat()));
        }
    }
    replace_clipboard(&items)
}

/// Dat ca file PNG lan DIB, vi moi phan mem doc mot kieu.
pub fn write_png(path: &Path) -> Result<()> {
    let mut file = std::fs::File::open(path).context("Không thấy file ảnh trong thư mục lưu")?;
    let size = file.metadata()?.len() as usize;
    let mut picture = None;
    let png = Handover::new(size, |target| {
        file.read_exact(target)?;
        let source = PngSource::open(Cursor::new(&*target))?;
        let size = dib_size(source.width, source.height);
        picture = Some(Handover::new(size, |out| png_into_dib(source, out))?);
        Ok(())
    })?;
    let board = OpenedClipboard::open()?;
    unsafe { EmptyClipboard()? };
    board.give(formats().png, png)?;
    if let Some(picture) = picture {
        board.give(CF_DIB.0 as u32, picture)?;
    }
    board.write(formats().own, &[1])
}

pub fn write_files(files: &[String]) -> Result<()> {
    let header = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    let mut bytes = unsafe {
        std::slice::from_raw_parts((&raw const header).cast::<u8>(), size_of::<DROPFILES>()).to_vec()
    };
    for file in files {
        bytes.extend(file.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    replace_clipboard(&[(CF_HDROP.0 as u32, bytes)])
}

// ---- App dang dung va dan ----

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Ten exe cua app vua copy, vi du "chrome.exe".
pub fn clipboard_source() -> String {
    unsafe {
        let owner = GetClipboardOwner().unwrap_or_else(|_| GetForegroundWindow());
        process_name(owner).unwrap_or_default()
    }
}

fn process_name(window: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        drop(CloseHandle(process));
        ok.ok()?;
        let full = String::from_utf16_lossy(&path[..len as usize]);
        Some(full.rsplit('\\').next().unwrap_or_default().to_owned())
    }
}

pub fn focus(window: isize) {
    let _ = unsafe { SetForegroundWindow(HWND(window as *mut c_void)) };
}

/// Dua app cu len truoc roi bam Ctrl+V. Tra ve false khi app do khong nhan lai duoc tieu diem.
pub fn paste_into(window: isize) -> bool {
    let target = HWND(window as *mut c_void);
    unsafe {
        if target.is_invalid() || !SetForegroundWindow(target).as_bool() {
            return false;
        }
        for _ in 0..25 {
            if GetForegroundWindow() == target {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if GetForegroundWindow() != target {
            return false;
        }
        // Phim tat nguoi dung con giu (Ctrl, Shift...) se bien Ctrl+V thanh to hop khac.
        let held = [VK_SHIFT, VK_MENU, VK_CONTROL, VK_LWIN];
        for _ in 0..50 {
            if held.iter().all(|k| GetAsyncKeyState(k.0 as i32) >= 0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let up = KEYEVENTF_KEYUP;
        let down = KEYBD_EVENT_FLAGS(0);
        let keys = [key(VK_CONTROL, down), key(VK_V, down), key(VK_V, up), key(VK_CONTROL, up)];
        SendInput(&keys, size_of::<INPUT>() as i32) == keys.len() as u32
    }
}

fn key(code: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: code, dwFlags: flags, ..Default::default() } },
    }
}

/// Windows 11 mac dinh danh phim PrtSc cho Snipping Tool. Luc do dang ky phim van bao thanh cong
/// nhung app khong bao gio nhan duoc phim, nen phai tu xem cai dat nay. Thieu gia tri nghia la dang bat.
pub fn print_screen_taken() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Control Panel\Keyboard")
        .and_then(|k| k.get_value::<u32, _>("PrintScreenKeyForSnippingEnabled"))
        .map_or(true, |v| v != 0)
}

// ---- Tien trinh phu ----

/// Thung rac va hop chon thu muc keo theo ca vo Windows (hang chuc MB thu vien) va khong bao gio nha ra.
/// Cho chung chay o mot tien trinh rieng roi thoat, de app nam o khay van nho.
pub const TRASH: &str = "--thung-rac";
pub const PICK_FOLDER: &str = "--chon-thu-muc";

pub fn recycle(path: &Path) -> Result<()> {
    let status = std::process::Command::new(std::env::current_exe()?).arg(TRASH).arg(path).status()?;
    ensure!(status.success(), "Không đưa được ảnh vào Thùng rác");
    Ok(())
}

/// None: nguoi dung bam Huy.
pub fn pick_folder(owner: isize, title: &str, start: &Path) -> Result<Option<PathBuf>> {
    let mut command = std::process::Command::new(std::env::current_exe()?);
    let output = command.arg(PICK_FOLDER).arg(owner.to_string()).arg(title).arg(start).output()?;
    ensure!(output.status.success(), "Không mở được hộp chọn thư mục");
    let folder = String::from_utf8(output.stdout)?;
    Ok((!folder.is_empty()).then(|| PathBuf::from(folder)))
}

/// Phan chay ben trong tien trinh phu. None: day la lan chay binh thuong.
pub fn run_helper() -> Option<Result<()>> {
    let mut arguments = std::env::args_os().skip(1);
    match arguments.next()?.to_str()? {
        TRASH => Some(arguments.next().context("thieu duong dan").and_then(|path| Ok(trash::delete(path)?))),
        PICK_FOLDER => {
            let mut text = || arguments.next().unwrap_or_default().to_string_lossy().into_owned();
            let (owner, title, start) = (text().parse().unwrap_or(0), text(), text());
            Some(unsafe { show_folder_dialog(owner, &title, &start) }.map(|folder| print!("{folder}")))
        }
        _ => None,
    }
}

unsafe fn show_folder_dialog(owner: isize, title: &str, start: &str) -> Result<String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
        SIGDN_FILESYSPATH,
    };
    use windows::core::HSTRING;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start), None) {
            dialog.SetFolder(&folder)?;
        }
        // Bam Huy cung la mot ma loi; coi nhu khong chon gi.
        if dialog.Show(Some(HWND(owner as *mut c_void))).is_err() {
            return Ok(String::new());
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let folder = name.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0.cast()));
        Ok(folder?)
    }
}

/// (Anh, du lieu app) cua nguoi dung.
pub fn user_folders() -> Result<(PathBuf, PathBuf)> {
    use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    let find = |id| unsafe {
        let name = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let folder = name.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0.cast()));
        anyhow::Ok(PathBuf::from(folder?))
    };
    Ok((find(&FOLDERID_Pictures)?, find(&FOLDERID_LocalAppData)?))
}

// ---- Google Drive ----

/// Google Drive cho Windows gan mot o co ten "Google Drive", ben trong co thu muc My Drive.
pub fn google_drive() -> Option<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask & (1 << i) != 0).find_map(|i| {
        let root = format!("{}:\\", (b'A' + i) as char);
        let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
        let mut label = [0u16; 64];
        unsafe { GetVolumeInformationW(PCWSTR(wide.as_ptr()), Some(&mut label), None, None, None, None) }.ok()?;
        let label = String::from_utf16_lossy(&label);
        if !label.trim_end_matches('\0').starts_with("Google Drive") {
            return None;
        }
        // Ten thu muc doi theo ngon ngu cua tai khoan.
        ["My Drive", "Drive của tôi"].iter().map(|n| PathBuf::from(&root).join(n)).find(|p| p.is_dir())
    })
}

#[cfg(test)]
mod tests {
    /// Chi chay tay tren may co Google Drive: cargo test -p snapboard -- --ignored --nocapture
    #[test]
    #[ignore = "can Google Drive tren may"]
    fn tim_thay_google_drive() {
        let found = super::google_drive();
        println!("Google Drive: {found:?}; Windows giu PrtSc: {}", super::print_screen_taken());
        assert!(found.is_some());
    }
}
