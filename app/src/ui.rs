//! Bo dung giao dien nho tren Win32: cua so, nut, o nhap, menu, thanh cuon.
//! Nut va o nhap la control that cua Windows, nen bo go tieng Viet va trinh doc man hinh deu hieu; chi phan ve la rieng.

use crate::canvas::{Area, Canvas, Font, Ink, circle, handle, icon, polygon, rounded, text_size};
use anyhow::{Context, Result};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateRectRgn, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject,
    EndPaint, GetRegionData, GetStockObject, GetUpdateRgn, HDC, InvalidateRect, PAINTSTRUCT, RGNDATAHEADER,
    SetBkColor, SetTextColor, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETCUEBANNER, EM_SETSEL, ODS_DISABLED, TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW,
    TTM_SETMAXTIPWIDTH, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::Ime::{HIMC, ImmAssociateContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, GetKeyState, IsWindowEnabled, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE,
    TRACKMOUSEEVENT, TrackMouseEvent, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

pub mod color {
    pub const PRIMARY: u32 = 0x4F46E5;
    pub const PRIMARY_HOVER: u32 = 0x6059E9;
    pub const BACKGROUND: u32 = 0xF4F4F6;
    pub const SURFACE: u32 = 0xFFFFFF;
    pub const FOREGROUND: u32 = 0x2C2C2C;
    pub const MUTED: u32 = 0x6B6B70;
    pub const BORDER: u32 = 0xECECEF;
    pub const BORDER_STRONG: u32 = 0xDEDEE3;
    pub const BORDER_FOCUS: u32 = 0xA5A0F3;
    pub const RING: u32 = 0xEDECFC;
    pub const HOVER: u32 = 0xF1F1F3;
    pub const SELECTED: u32 = 0xEEEDFD;
    pub const DANGER: u32 = 0xBE123C;
    pub const DANGER_BG: u32 = 0xFEEBEF;
    pub const DANGER_HOVER: u32 = 0xFDDFE4;
    pub const WARNING: u32 = 0x92400E;
    pub const WARNING_BG: u32 = 0xFEF3C7;
    pub const WARNING_LINE: u32 = 0xD97706;
    pub const SWITCH_OFF: u32 = 0xC4C5CC;
    pub const TOAST: u32 = 0x26262B;
}
use color::*;

/// Ti le phong cua man hinh: thiet ke tinh bang diem giao dien, ve bang diem anh that.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale(pub f32);

impl Scale {
    pub fn of(window: HWND) -> Self {
        Self(unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0)
    }
    pub fn px(self, dip: f32) -> i32 {
        (dip * self.0).round() as i32
    }
    pub fn area(self, x: f32, y: f32, w: f32, h: f32) -> Area {
        let (left, top) = (self.px(x), self.px(y));
        Area::new(left, top, self.px(x + w) - left, self.px(y + h) - top)
    }
    pub fn font(self, dip: f32, bold: bool) -> Font {
        Font::ui(self.px(dip), bold)
    }
}

// ---- Cua so ----

pub trait Window {
    /// None: de Windows xu ly nhu mac dinh.
    fn message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<isize>;
}

pub const CLASS: PCWSTR = w!("SnapBoardWindow");

fn register() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(route),
            hInstance: instance,
            hIcon: LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
    });
}

pub fn open(
    target: Rc<dyn Window>,
    title: &str,
    style: WINDOW_STYLE,
    extended: WINDOW_EX_STYLE,
    area: Area,
    owner: Option<HWND>,
) -> Result<HWND> {
    register();
    let holder = Box::into_raw(Box::new(target));
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let window = CreateWindowExW(
            extended, CLASS, &HSTRING::from(title), style, area.x, area.y, area.w, area.h, owner, None, Some(instance),
            Some(holder.cast()),
        )
        .context("Windows không mở được cửa sổ")?;
        // Cua so khong phai o nhap: tat bo go, khong thi bo go tieng Viet nuot mat phim tat mot chu cai.
        ImmAssociateContext(window, HIMC::default());
        Ok(window)
    }
}

unsafe extern "system" fn route(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(l.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let holder = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Rc<dyn Window>;
        if holder.is_null() {
            return DefWindowProcW(window, message, w, l);
        }
        // Giu mot ban: cua so co the bi huy ngay trong luc xu ly tin nhan.
        let target = (*holder).clone();
        if message == WM_NCDESTROY {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            drop(Box::from_raw(holder));
        }
        if let Some(result) = target.message(window, message, w, l) {
            return LRESULT(result);
        }
        match message {
            WM_ERASEBKGND => LRESULT(1),
            WM_DRAWITEM => {
                draw_button(&*(l.0 as *const DRAWITEMSTRUCT));
                LRESULT(1)
            }
            WM_CTLCOLOREDIT => LRESULT(edit_colors(HDC(w.0 as _), FOREGROUND, SURFACE)),
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

pub fn colorref(color: u32) -> COLORREF {
    let [b, g, r, _] = color.to_le_bytes();
    COLORREF(u32::from_le_bytes([r, g, b, 0]))
}

fn edit_colors(dc: HDC, ink: u32, paper: u32) -> isize {
    unsafe {
        SetTextColor(dc, colorref(ink));
        SetBkColor(dc, colorref(paper));
        GetStockObject(WHITE_BRUSH).0 as isize
    }
}

/// Windows 11 bo goc va do bong cho cua so khong khung. Tra ve false tren Windows 10.
pub fn round_corners(window: HWND) -> bool {
    unsafe {
        let border = colorref(BORDER_STRONG);
        let _ = DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR, (&raw const border).cast(), 4);
        let round = DWMWCP_ROUND;
        DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4).is_ok()
    }
}

pub fn client(window: HWND) -> Area {
    let mut rect = RECT::default();
    let _ = unsafe { GetClientRect(window, &mut rect) };
    rect.into()
}

pub fn place(window: HWND, area: Area) {
    let _ = unsafe { SetWindowPos(window, None, area.x, area.y, area.w, area.h, SWP_NOZORDER | SWP_NOACTIVATE) };
}

pub fn show(window: HWND, visible: bool) {
    let _ = unsafe { ShowWindow(window, if visible { SW_SHOWNA } else { SW_HIDE }) };
}

pub fn is_visible(window: HWND) -> bool {
    unsafe { IsWindowVisible(window) }.as_bool()
}

pub fn refresh(window: HWND, area: Option<Area>) {
    let rect = area.map(|a| a.rect());
    let _ = unsafe { InvalidateRect(Some(window), rect.as_ref().map(|r| r as *const RECT), false) };
}

/// Ve lai dung cac o can ve. Moi lan goi `draw` nhan mot canvas nho, xong la chep len cua so va bo.
pub fn paint(window: HWND, band: i32, mut draw: impl FnMut(&mut Canvas)) {
    unsafe {
        let mut dirty = Vec::new();
        let region = CreateRectRgn(0, 0, 0, 0);
        GetUpdateRgn(window, region, false);
        let size = GetRegionData(region, 0, None);
        if size > 0 {
            // u64 de bo dem thang hang voi RGNDATA.
            let mut data = vec![0u64; (size as usize).div_ceil(8)];
            GetRegionData(region, size, Some(data.as_mut_ptr().cast()));
            let count = (*data.as_ptr().cast::<RGNDATAHEADER>()).nCount as usize;
            let first = data.as_ptr().cast::<u8>().add(size_of::<RGNDATAHEADER>()).cast::<RECT>();
            dirty.extend((0..count).map(|i| Area::from(*first.add(i))));
        }
        let _ = DeleteObject(region.into());
        let mut state = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut state);
        for area in dirty {
            let mut top = area.y;
            while top < area.bottom() {
                // Cat theo boi so cua `band` de moi o anh nen chi phai giai mot lan.
                let bottom = ((top.div_euclid(band) + 1) * band).min(area.bottom());
                if let Ok(mut canvas) = Canvas::new(Area::new(area.x, top, area.w, bottom - top)) {
                    draw(&mut canvas);
                    canvas.copy_to(dc);
                }
                top = bottom;
            }
        }
        let _ = EndPaint(window, &state);
    }
}

pub fn mouse(l: LPARAM) -> (i32, i32) {
    ((l.0 & 0xFFFF) as i16 as i32, (l.0 >> 16 & 0xFFFF) as i16 as i32)
}

pub fn track_leave(window: HWND) {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: window,
        dwHoverTime: 0,
    };
    let _ = unsafe { TrackMouseEvent(&mut track) };
}

pub fn held(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}

/// Cac phim giu kem, theo bit cua RegisterHotKey.
pub fn held_bits() -> u32 {
    let bit = |on: bool, value: u32| if on { value } else { 0 };
    bit(held(VK_MENU), 1) | bit(held(VK_CONTROL), 2) | bit(held(VK_SHIFT), 4) | bit(held(VK_LWIN) || held(VK_RWIN), 8)
}

// ---- Nut ----

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Plain,
    Primary,
    Ghost,
    Danger,
    QuietDanger,
    Link,
    Tab,
    Toggle,
    /// O phim tat: moi phim mot khung nho.
    Keys,
    Select,
    Tool,
    Color(u32),
    Dot(f32),
    Toast,
}

struct Face {
    kind: Kind,
    icon: &'static str,
    label: RefCell<String>,
    chips: RefCell<Vec<String>>,
    /// Mau nen phia sau nut, de goc bo tron khong lo vien.
    behind: Cell<u32>,
    on: Cell<bool>,
    bad: Cell<bool>,
    hot: Cell<bool>,
    pressed: Cell<bool>,
}

#[derive(Clone)]
pub struct Button {
    pub window: HWND,
    face: Rc<Face>,
}

thread_local! {
    static FACES: RefCell<HashMap<isize, Rc<Face>>> = RefCell::default();
    /// Vong focus chi hien khi nguoi dung dang di bang ban phim.
    static BY_KEYBOARD: Cell<bool> = const { Cell::new(false) };
}

fn plain_button_proc() -> WNDPROC {
    static PROC: OnceLock<WNDPROC> = OnceLock::new();
    *PROC.get_or_init(|| unsafe {
        let mut class = WNDCLASSW::default();
        let _ = GetClassInfoW(None, w!("BUTTON"), &mut class);
        class.lpfnWndProc
    })
}

impl Button {
    /// `name` la ten doc cho trinh doc man hinh; `label` la chu hien tren nut, co the rong.
    pub fn new(parent: HWND, id: u16, kind: Kind, icon: &'static str, label: &str, name: &str) -> Result<Self> {
        let face = Rc::new(Face {
            kind,
            icon,
            label: RefCell::new(label.to_owned()),
            chips: RefCell::default(),
            behind: Cell::new(SURFACE),
            on: Cell::new(false),
            bad: Cell::new(false),
            hot: Cell::new(false),
            pressed: Cell::new(false),
        });
        let name = if name.is_empty() { label } else { name };
        unsafe {
            let style = WS_CHILD | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32);
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("BUTTON"), &HSTRING::from(name), style, 0, 0, 0, 0, Some(parent),
                Some(HMENU(id as usize as _)), None, None,
            )?;
            ImmAssociateContext(window, HIMC::default());
            FACES.with_borrow_mut(|faces| faces.insert(window.0 as isize, face.clone()));
            SetWindowLongPtrW(window, GWLP_WNDPROC, button_proc as *const () as isize);
            Ok(Self { window, face })
        }
    }

    fn change<T: PartialEq + Copy>(&self, cell: &Cell<T>, value: T) {
        if cell.replace(value) != value {
            refresh(self.window, None);
        }
    }
    pub fn set_on(&self, on: bool) {
        self.change(&self.face.on, on);
    }
    pub fn set_bad(&self, bad: bool) {
        self.change(&self.face.bad, bad);
    }
    pub fn behind(self, color: u32) -> Self {
        self.face.behind.set(color);
        self
    }
    pub fn set_enabled(&self, enabled: bool) {
        if unsafe { IsWindowEnabled(self.window) }.as_bool() != enabled {
            let _ = unsafe { EnableWindow(self.window, enabled) };
            refresh(self.window, None);
        }
    }
    pub fn set_label(&self, label: &str) {
        if *self.face.label.borrow() != label {
            *self.face.label.borrow_mut() = label.to_owned();
            refresh(self.window, None);
        }
    }
    pub fn set_chips(&self, chips: Vec<String>) {
        *self.face.chips.borrow_mut() = chips;
        refresh(self.window, None);
    }
    pub fn rename(&self, name: &str) {
        set_text(self.window, name);
    }
    pub fn place(&self, area: Area) {
        place(self.window, area);
    }
    pub fn show(&self, visible: bool) {
        if is_visible(self.window) != visible || !visible {
            show(self.window, visible);
        }
    }
    /// Be rong vua voi noi dung, tinh bang diem anh.
    pub fn fit(&self, s: Scale, pad: f32) -> i32 {
        let label = self.face.label.borrow();
        let text = if label.is_empty() { 0 } else { text_size(&label, s.font(14.0, true)).0 };
        let icon = if self.face.icon.is_empty() { 0 } else { s.px(18.0) };
        let gap = if text > 0 && icon > 0 { s.px(6.0) } else { 0 };
        text + icon + gap + s.px(pad) * 2
    }
}

fn face_of(window: HWND) -> Option<Rc<Face>> {
    FACES.with_borrow(|faces| faces.get(&(window.0 as isize)).cloned())
}

/// Gui lenh qua hang doi: lenh co the huy ca cua so, ma luc nay chu thich noi van con dang xu ly cu bam tren nut.
fn click(window: HWND) {
    unsafe {
        if let Ok(parent) = GetParent(window) {
            let id = GetDlgCtrlID(window) as usize;
            let _ = PostMessageW(Some(parent), WM_COMMAND, WPARAM(id), LPARAM(window.0 as isize));
        }
    }
}

unsafe extern "system" fn button_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(face) = face_of(window) else {
        return unsafe { CallWindowProcW(plain_button_proc(), window, message, w, l) };
    };
    match message {
        WM_MOUSEMOVE => {
            if !face.hot.replace(true) {
                track_leave(window);
                refresh(window, None);
            }
        }
        WM_MOUSELEAVE => {
            face.hot.set(false);
            refresh(window, None);
        }
        // Khong lay tieu diem khi bam chuot: con tro van nam o o dang go.
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            BY_KEYBOARD.set(false);
            face.pressed.set(true);
            unsafe { SetCapture(window) };
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse(l);
            let pressed = face.pressed.replace(false);
            let _ = unsafe { ReleaseCapture() };
            if pressed && client(window).has(x, y) {
                click(window);
            }
            return LRESULT(0);
        }
        WM_SETFOCUS | WM_KILLFOCUS => refresh(window, None),
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCDESTROY => {
            FACES.with_borrow_mut(|faces| faces.remove(&(window.0 as isize)));
        }
        _ => {}
    }
    unsafe { CallWindowProcW(plain_button_proc(), window, message, w, l) }
}

const ONE_LINE: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT =
    windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_VCENTER.0 | DT_NOPREFIX.0 | DT_END_ELLIPSIS.0);

pub fn line(canvas: &mut Canvas, text: &str, area: Area, font: Font, color: u32) {
    canvas.text(text, area, font, color, ONE_LINE);
}

pub fn centered(canvas: &mut Canvas, text: &str, area: Area, font: Font, color: u32) {
    canvas.text(text, area, font, color, ONE_LINE | DT_CENTER);
}

pub fn draw_icon(canvas: &mut Canvas, name: &str, area: Area, ink: impl Into<Ink>) {
    if let Some((path, solid)) = icon(name, area) {
        if solid {
            canvas.fill(&path, ink);
        } else {
            canvas.stroke(&path, ink, 1.8 * area.w as f32 / 24.0, None);
        }
    }
}

/// Hinh bo tron co vien 1 diem giao dien nam gon trong `area`.
pub fn draw_box(canvas: &mut Canvas, area: Area, radius: f32, s: Scale, fill: u32, border: Option<u32>) {
    let round = |inset: f32, radius: f32| {
        let (x, y) = (area.x as f32 + inset, area.y as f32 + inset);
        rounded(x, y, area.w as f32 - inset * 2.0, area.h as f32 - inset * 2.0, radius)
    };
    let radius = radius * s.0;
    canvas.fill(&round(0.0, radius), border.unwrap_or(fill));
    if border.is_some() {
        let width = s.px(1.0).max(1) as f32;
        canvas.fill(&round(width, radius - width), fill);
    }
}

/// Khung nho quanh ten phim. Tra ve be rong.
pub fn draw_chip(canvas: &mut Canvas, text: &str, right_or_left: (i32, bool), y: i32, s: Scale, fill: u32, ink: u32) -> i32 {
    let (at, from_right) = right_or_left;
    let width = chip_width(text, s);
    let area = Area::new(if from_right { at - width } else { at }, y, width, s.px(20.0));
    draw_box(canvas, area, 5.0, s, fill, Some(BORDER_STRONG));
    centered(canvas, text, area, s.font(12.0, false), ink);
    width
}

fn chip_width(text: &str, s: Scale) -> i32 {
    (text_size(text, s.font(12.0, false)).0 + s.px(12.0)).max(s.px(22.0))
}

fn draw_button(item: &DRAWITEMSTRUCT) {
    let Some(face) = face_of(item.hwndItem) else { return };
    let area = Area::from(item.rcItem);
    let Ok(mut canvas) = Canvas::new(area) else { return };
    let s = Scale::of(item.hwndItem);
    canvas.clear(face.behind.get());
    let disabled = item.itemState.0 & ODS_DISABLED.0 != 0;
    face.draw(&mut canvas, area, s, face.hot.get() && !disabled);
    if disabled {
        let behind = face.behind.get();
        canvas.fill(&rounded(area.x as f32, area.y as f32, area.w as f32, area.h as f32, 0.0), Ink(behind, 0.6));
    }
    if BY_KEYBOARD.get() && unsafe { GetFocus() } == item.hwndItem {
        let inset = s.0 * 1.0;
        let ring = rounded(inset, inset, area.w as f32 - inset * 2.0, area.h as f32 - inset * 2.0, 8.0 * s.0);
        canvas.stroke(&ring, PRIMARY, 2.0 * s.0, None);
    }
    canvas.copy_to(item.hDC);
}

impl Face {
    fn draw(&self, canvas: &mut Canvas, area: Area, s: Scale, hot: bool) {
        let on = self.on.get();
        let behind = self.behind.get();
        let shade = |normal: u32, over: u32| if hot { over } else { normal };
        let (fill, border, ink) = match self.kind {
            Kind::Primary => (shade(PRIMARY, PRIMARY_HOVER), None, SURFACE),
            Kind::Ghost => (shade(behind, HOVER), None, FOREGROUND),
            Kind::Link => (shade(behind, HOVER), None, PRIMARY),
            Kind::Danger => (shade(DANGER_BG, DANGER_HOVER), None, DANGER),
            Kind::QuietDanger => (shade(behind, DANGER_BG), None, DANGER),
            Kind::Toast => (shade(0x424247, 0x515156), None, SURFACE),
            Kind::Tool if on => (SELECTED, None, PRIMARY),
            Kind::Tool | Kind::Color(_) => (shade(behind, HOVER), None, FOREGROUND),
            Kind::Dot(_) if on => (SELECTED, None, PRIMARY),
            Kind::Dot(_) => (shade(behind, HOVER), None, FOREGROUND),
            Kind::Tab => (behind, None, if on || hot { FOREGROUND } else { MUTED }),
            Kind::Plain | Kind::Select => (shade(SURFACE, HOVER), Some(BORDER_STRONG), FOREGROUND),
            Kind::Keys if on => (SURFACE, Some(BORDER_FOCUS), MUTED),
            Kind::Keys => (shade(SURFACE, HOVER), Some(if self.bad.get() { WARNING_LINE } else { BORDER_STRONG }), FOREGROUND),
            Kind::Toggle => return self.draw_toggle(canvas, area, s),
        };
        let radius = if matches!(self.kind, Kind::Keys | Kind::Select) { 12.0 } else { 8.0 };
        draw_box(canvas, area, radius, s, fill, border);
        let label = self.label.borrow();
        let center = (area.x as f32 + area.w as f32 / 2.0, area.y as f32 + area.h as f32 / 2.0);
        match self.kind {
            Kind::Color(color) => {
                if on {
                    canvas.fill(&circle(center.0, center.1, 13.0 * s.0), PRIMARY);
                    canvas.fill(&circle(center.0, center.1, 11.0 * s.0), SURFACE);
                }
                canvas.fill(&circle(center.0, center.1, 9.0 * s.0), color);
            }
            Kind::Dot(size) => canvas.fill(&circle(center.0, center.1, size / 2.0 * s.0), ink),
            Kind::Tab => {
                centered(canvas, &label, area, s.font(14.0, true), ink);
                if on {
                    let line = s.px(2.0);
                    canvas.fill_area(Area::new(area.x + s.px(10.0), area.bottom() - line, area.w - s.px(20.0), line), PRIMARY);
                }
            }
            Kind::Keys if !self.chips.borrow().is_empty() => {
                let (chips, gap) = (self.chips.borrow(), s.px(4.0));
                let total = chips.iter().map(|c| chip_width(c, s)).sum::<i32>() + gap * (chips.len() as i32 - 1);
                let mut x = area.x + (area.w - total) / 2;
                for chip in chips.iter() {
                    x += gap + draw_chip(canvas, chip, (x, false), area.y + (area.h - s.px(20.0)) / 2, s, BACKGROUND, FOREGROUND);
                }
            }
            Kind::Keys => centered(canvas, &label, area.grow(-s.px(4.0)), s.font(14.0, false), MUTED),
            Kind::Select => {
                let text = Area::new(area.x + s.px(12.0), area.y, area.w - s.px(40.0), area.h);
                line(canvas, &label, text, s.font(14.0, false), ink);
                let (x, y) = (area.right() as f32 - 20.0 * s.0, center.1);
                let arrow = polygon(&[(x - 4.0 * s.0, y - 2.0 * s.0), (x, y + 2.0 * s.0), (x + 4.0 * s.0, y - 2.0 * s.0)], false);
                canvas.stroke(&arrow.expect("ba diem"), MUTED, 1.6 * s.0, None);
            }
            _ => {
                let font = s.font(14.0, true);
                let text = if label.is_empty() { 0 } else { text_size(&label, font).0 };
                let size = if self.icon.is_empty() { 0 } else { s.px(18.0) };
                let gap = if text > 0 && size > 0 { s.px(6.0) } else { 0 };
                let mut x = area.x + (area.w - text - size - gap) / 2;
                if size > 0 {
                    draw_icon(canvas, self.icon, Area::new(x, area.y + (area.h - size) / 2, size, size), ink);
                    x += size + gap;
                }
                if text > 0 {
                    line(canvas, &label, Area::new(x, area.y, area.right() - x, area.h), font, ink);
                }
            }
        }
    }

    fn draw_toggle(&self, canvas: &mut Canvas, area: Area, s: Scale) {
        let on = self.on.get();
        draw_box(canvas, area, 12.0, s, if on { PRIMARY } else { SWITCH_OFF }, None);
        let x = area.x as f32 + if on { 28.0 } else { 12.0 } * s.0;
        canvas.fill(&circle(x, area.y as f32 + area.h as f32 / 2.0, 9.0 * s.0), SURFACE);
    }
}

// ---- Chu thich khi re chuot ----

pub struct Tips(HWND);

impl Tips {
    pub fn new(parent: HWND, s: Scale) -> Result<Self> {
        unsafe {
            let style = WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX);
            let window = CreateWindowExW(
                WS_EX_TOPMOST, TOOLTIPS_CLASSW, None, style, 0, 0, 0, 0, Some(parent), None, None, None,
            )?;
            // Co be rong toi da thi chu dai moi xuong dong.
            SendMessageW(window, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(s.px(320.0) as isize)));
            Ok(Self(window))
        }
    }

    fn tell(&self, message: u32, button: &Button, text: &str) {
        let mut wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let info = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: unsafe { GetParent(button.window) }.unwrap_or_default(),
            uId: button.window.0 as usize,
            lpszText: PWSTR(wide.as_mut_ptr()),
            ..Default::default()
        };
        unsafe { SendMessageW(self.0, message, None, Some(LPARAM(&raw const info as isize))) };
    }

    pub fn add(&self, button: &Button, text: &str) {
        self.tell(TTM_ADDTOOLW, button, text);
    }

    pub fn change(&self, button: &Button, text: &str) {
        self.tell(TTM_UPDATETIPTEXTW, button, text);
    }
}

// ---- O nhap ----

pub fn edit(parent: HWND, id: u16, style: i32, cue: &str, font: Font) -> Result<HWND> {
    unsafe {
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), None, WS_CHILD | WS_TABSTOP | WINDOW_STYLE(style as u32), 0, 0, 0, 0,
            Some(parent), Some(HMENU(id as usize as _)), None, None,
        )?;
        SendMessageW(window, WM_SETFONT, Some(WPARAM(handle(font).0 as usize)), None);
        if !cue.is_empty() {
            set_cue(window, cue);
        }
        Ok(window)
    }
}

pub fn set_cue(window: HWND, cue: &str) {
    let cue = HSTRING::from(cue);
    unsafe { SendMessageW(window, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(cue.as_ptr() as isize))) };
}

/// Dat o nhap mot dong nam giua khung cao `area.h`.
pub fn place_edit(window: HWND, area: Area, left: i32, right: i32, font: Font) {
    let height = text_size("Ấg", font).1 + 2;
    place(window, Area::new(area.x + left, area.y + (area.h - height) / 2, area.w - left - right, height));
}

pub fn draw_field(canvas: &mut Canvas, area: Area, focused: bool, s: Scale) {
    if focused {
        draw_box(canvas, area.grow(s.px(2.0)), 14.0, s, RING, None);
    }
    draw_box(canvas, area, 12.0, s, SURFACE, Some(if focused { BORDER_FOCUS } else { BORDER_STRONG }));
}

pub fn text_of(window: HWND) -> String {
    unsafe {
        let mut wide = vec![0u16; GetWindowTextLengthW(window) as usize + 1];
        let length = GetWindowTextW(window, &mut wide) as usize;
        String::from_utf16_lossy(&wide[..length]).replace("\r\n", "\n")
    }
}

/// O nhieu dong cua Windows chi xuong dong khi gap CRLF.
pub fn set_text(window: HWND, text: &str) {
    let text = HSTRING::from(text.replace("\r\n", "\n").replace('\n', "\r\n"));
    let _ = unsafe { SetWindowTextW(window, &text) };
}

pub fn selection(window: HWND) -> (usize, usize) {
    let (mut start, mut end) = (0u32, 0u32);
    let (w, l) = (WPARAM(&raw mut start as usize), LPARAM(&raw mut end as isize));
    unsafe { SendMessageW(window, windows::Win32::UI::Controls::EM_GETSEL, Some(w), Some(l)) };
    (start as usize, end as usize)
}

pub fn select(window: HWND, start: i32, end: i32) {
    unsafe { SendMessageW(window, EM_SETSEL, Some(WPARAM(start as usize)), Some(LPARAM(end as isize))) };
}

pub fn focus(window: HWND) {
    let _ = unsafe { SetFocus(Some(window)) };
}

pub fn has_focus(window: HWND) -> bool {
    unsafe { GetFocus() == window }
}

/// Tab va Shift+Tab giua cac control cua `root`.
pub fn move_focus(root: HWND, backwards: bool) {
    unsafe {
        BY_KEYBOARD.set(true);
        let current = GetFocus();
        let inside = IsChild(root, current).as_bool().then_some(current);
        if let Ok(next) = GetNextDlgTabItem(root, inside, backwards) {
            focus(next);
            if face_of(next).is_none() {
                select(next, 0, -1);
            }
        }
    }
}

/// Phim chung cho moi cua so: Enter bam nut dang co tieu diem; Ctrl+A, Ctrl+Backspace trong o nhap.
pub fn common_key(message: &MSG) -> bool {
    if message.message != WM_KEYDOWN {
        return false;
    }
    let key = VIRTUAL_KEY(message.wParam.0 as u16);
    if face_of(message.hwnd).is_some() {
        if key.0 == 0x0D && message.lParam.0 & (1 << 30) == 0 {
            click(message.hwnd);
        }
        return key.0 == 0x0D;
    }
    let mut class = [0u16; 8];
    let length = unsafe { GetClassNameW(message.hwnd, &mut class) } as usize;
    if held_bits() != 2 || !String::from_utf16_lossy(&class[..length]).eq_ignore_ascii_case("edit") {
        return false;
    }
    if key.0 == b'A' as u16 {
        select(message.hwnd, 0, -1);
        return true;
    }
    if key == VK_BACK {
        let (start, end) = selection(message.hwnd);
        let mut wide = vec![0u16; unsafe { GetWindowTextLengthW(message.hwnd) } as usize + 1];
        unsafe { GetWindowTextW(message.hwnd, &mut wide) };
        let from = if start == end { word_start(&wide[..start.min(wide.len())]) } else { start };
        select(message.hwnd, from as i32, end as i32);
        let empty = [0u16];
        let text = LPARAM(empty.as_ptr() as isize);
        unsafe { SendMessageW(message.hwnd, windows::Win32::UI::Controls::EM_REPLACESEL, Some(WPARAM(1)), Some(text)) };
        return true;
    }
    false
}

fn word_start(before: &[u16]) -> usize {
    let space = |unit: &u16| char::from_u32(*unit as u32).is_some_and(char::is_whitespace);
    let word_end = before.iter().rposition(|u| !space(u)).map_or(0, |i| i + 1);
    before[..word_end].iter().rposition(space).map_or(0, |i| i + 1)
}

// ---- Menu ----

/// Hien menu tai diem tren man hinh va cho chon. Dong trong la vach ngan.
pub fn menu(owner: HWND, items: &[(&str, bool)], at: (i32, i32), above: bool) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (index, (text, checked)) in items.iter().enumerate() {
            let flags = if text.is_empty() { MF_SEPARATOR } else { MF_STRING };
            let flags = if *checked { flags | MF_CHECKED } else { flags };
            // `&` trong ten nhom la ky tu that, khong phai phim tat.
            let _ = AppendMenuW(menu, flags, index + 1, &HSTRING::from(text.replace('&', "&&")));
        }
        let align = if above { TPM_BOTTOMALIGN } else { TPM_TOPALIGN };
        let picked = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_NONOTIFY | TPM_LEFTALIGN | align).0, at.0, at.1, owner, None);
        let _ = DestroyMenu(menu);
        (picked.0 > 0).then(|| picked.0 as usize - 1)
    }
}

pub fn on_screen(window: HWND, x: i32, y: i32) -> (i32, i32) {
    let mut point = POINT { x, y };
    let _ = unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(window, &mut point) };
    (point.x, point.y)
}

pub fn screen_area(window: HWND) -> Area {
    let mut rect = RECT::default();
    let _ = unsafe { GetWindowRect(window, &mut rect) };
    rect.into()
}

// ---- Cuon ----

#[derive(Default)]
pub struct Scroller {
    pub at: Cell<i32>,
    pub view: Cell<Area>,
    pub total: Cell<i32>,
    grab: Cell<Option<i32>>,
}

impl Scroller {
    fn limit(&self) -> i32 {
        (self.total.get() - self.view.get().h).max(0)
    }
    /// Tra ve true neu vi tri doi.
    pub fn set(&self, at: i32) -> bool {
        let at = at.clamp(0, self.limit());
        self.at.replace(at) != at
    }
    pub fn by(&self, delta: i32) -> bool {
        self.set(self.at.get() + delta)
    }
    pub fn reveal(&self, top: i32, bottom: i32) -> bool {
        let at = self.at.get();
        self.set(if top < at { top } else { at.max(bottom - self.view.get().h) })
    }
    fn thumb(&self, s: Scale) -> Option<Area> {
        let (view, total) = (self.view.get(), self.total.get());
        if self.limit() == 0 {
            return None;
        }
        let height = (view.h as i64 * view.h as i64 / total as i64).max(s.px(32.0) as i64) as i32;
        let top = (view.h - height) as i64 * self.at.get() as i64 / self.limit() as i64;
        Some(Area::new(view.right() - s.px(5.0), view.y + top as i32, s.px(4.0), height))
    }
    pub fn draw(&self, canvas: &mut Canvas, s: Scale) {
        if let Some(t) = self.thumb(s) {
            canvas.fill(&rounded(t.x as f32, t.y as f32, t.w as f32, t.h as f32, 2.0 * s.0), Ink(FOREGROUND, 0.22));
        }
    }
    /// Bam gan thanh cuon thi bat dau keo.
    pub fn press(&self, x: i32, y: i32, s: Scale) -> bool {
        let Some(thumb) = self.thumb(s) else { return false };
        let view = self.view.get();
        if x < view.right() - s.px(12.0) || x >= view.right() || y < view.y || y >= view.bottom() {
            return false;
        }
        if y < thumb.y || y >= thumb.bottom() {
            self.move_to(y - thumb.h / 2, thumb.h);
        }
        self.grab.set(self.thumb(s).map(|t| y - t.y));
        true
    }
    fn move_to(&self, top: i32, height: i32) -> bool {
        let view = self.view.get();
        self.set(((top - view.y) as i64 * self.limit() as i64 / (view.h - height).max(1) as i64) as i32)
    }
    pub fn drag(&self, y: i32, s: Scale) -> Option<bool> {
        let offset = self.grab.get()?;
        let height = self.thumb(s)?.h;
        Some(self.move_to(y - offset, height))
    }
    pub fn release(&self) -> bool {
        self.grab.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xoa_lui_mot_tu() {
        let at = |text: &str| word_start(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(at("báo giá"), 4);
        assert_eq!(at("báo giá  "), 4);
        assert_eq!(at("báo"), 0);
        assert_eq!(at(""), 0);
    }

    #[test]
    fn cuon_khong_vuot_hai_dau() {
        let scroll = Scroller::default();
        scroll.view.set(Area::new(0, 100, 400, 300));
        scroll.total.set(1000);
        assert!(scroll.by(5000) && scroll.at.get() == 700);
        assert!(scroll.reveal(50, 90) && scroll.at.get() == 50);
        assert!(scroll.reveal(500, 560) && scroll.at.get() == 260);
        assert!(!scroll.reveal(300, 400));
        // Keo het thanh xuong day la toi cuoi noi dung.
        assert!(scroll.press(398, 170, Scale(1.0)));
        scroll.drag(5000, Scale(1.0));
        assert_eq!(scroll.at.get(), 700);
        scroll.total.set(200);
        scroll.by(0);
        assert_eq!(scroll.at.get(), 0);
    }
}
