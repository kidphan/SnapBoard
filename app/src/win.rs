//! Moi cuoc goi Win32 nam o day: chup man hinh, clipboard, dan vao app cu, tim o Google Drive.

use anyhow::{Context, Result, bail};
use snapboard_core::picture::Frame;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::Sender;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::Storage::FileSystem::{GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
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
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW,
    GetWindowThreadProcessId, HWND_MESSAGE, MSG, RegisterClassW, SetForegroundWindow, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_CLIPBOARDUPDATE, WNDCLASSW,
};
use windows::core::{PCWSTR, PWSTR, w};

// ---- Man hinh ----

/// Toa do diem anh that cua man hinh, khong theo ti le phong.
pub fn grab(left: i32, top: i32, width: i32, height: i32) -> Result<Frame> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits: *mut c_void = std::ptr::null_mut();
        let result = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .context("Không đủ bộ nhớ để chụp màn hình")
            .and_then(|bitmap| {
                let old = SelectObject(memory, HGDIOBJ(bitmap.0));
                let copied =
                    BitBlt(memory, 0, 0, width, height, Some(screen), left, top, SRCCOPY | CAPTUREBLT);
                let mut bgra = vec![0u8; width as usize * height as usize * 4];
                if copied.is_ok() {
                    std::ptr::copy_nonoverlapping(bits.cast::<u8>(), bgra.as_mut_ptr(), bgra.len());
                }
                SelectObject(memory, old);
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                copied.context("Windows không cho chụp màn hình lúc này")?;
                // GDI de kenh alpha tuy y; anh chup luon duc.
                bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|px| px[3] = 255);
                Ok(Frame { width: width as u32, height: height as u32, bgra })
            });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result
    }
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

    fn read(&self, format: u32, max: usize) -> Option<Vec<u8>> {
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
            let bytes = std::slice::from_raw_parts(source.cast::<u8>(), size).to_vec();
            drop(GlobalUnlock(handle));
            Some(bytes)
        }
    }

    fn write(&self, format: u32, bytes: &[u8]) -> Result<()> {
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
            let target = GlobalLock(handle);
            if target.is_null() {
                bail!("Không đủ bộ nhớ cho clipboard");
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target.cast::<u8>(), bytes.len());
            drop(GlobalUnlock(handle));
            // Thanh cong thi Windows giu vung nho nay, khong duoc giai phong.
            SetClipboardData(format, Some(HANDLE(handle.0)))?;
            Ok(())
        }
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
    Dib(Vec<u8>),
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
    Ok(board.read(CF_DIB.0 as u32, MAX_IMAGE).map(Copied::Dib))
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

pub fn write_png(png: &[u8]) -> Result<()> {
    let dib = snapboard_core::picture::png_to_dib(png)?;
    replace_clipboard(&[(formats().png, png.to_vec()), (CF_DIB.0 as u32, dib)])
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

/// Bao qua `signal` moi khi clipboard doi. Chay tren luong rieng, song het doi app.
pub fn watch_clipboard(signal: Sender<()>) {
    static SIGNAL: OnceLock<Sender<()>> = OnceLock::new();
    unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == WM_CLIPBOARDUPDATE {
            if let Some(signal) = SIGNAL.get() {
                let _ = signal.send(());
            }
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(window, message, w, l) }
    }
    if SIGNAL.set(signal).is_err() {
        return;
    }
    std::thread::spawn(|| unsafe {
        let name = w!("SnapBoardClipboard");
        let instance = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW { lpfnWndProc: Some(handle), hInstance: instance, lpszClassName: name, ..Default::default() };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0), name, PCWSTR::null(), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None,
            Some(instance), None,
        );
        let Ok(window) = window else { return };
        if AddClipboardFormatListener(window).is_err() {
            return;
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    });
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
