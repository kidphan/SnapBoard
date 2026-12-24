//! Cua so cai dat. Doi gi luu ngay cai do, khong co nut Luu.

use crate::canvas::{Area, Canvas, Font, text_height, text_size};
use crate::keys;
use crate::shell::{on_ui, shell};
use crate::state::{App, SyncStatus};
use crate::ui::{self, Button, Kind, Scale, Scroller, Window, color};
use crate::when::ago;
use crate::win;
use anyhow::{Context, Result};
use snapboard_core::settings::Settings;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{DT_EDITCONTROL, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Controls::{TASKDIALOG_BUTTON, TASKDIALOGCONFIG};
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HRESULT, HSTRING, PCWSTR, s, w};

const NOTE_TIMER: usize = 1;
const LIMITS: [u32; 5] = [100, 200, 500, 1000, 2000];
const HOTKEYS: [(&str, &str); 3] =
    [("hotkey_region", "Chụp vùng"), ("hotkey_screen", "Chụp cả màn hình"), ("hotkey_board", "Mở bảng chọn nhanh")];

mod id {
    pub const KEYS: u16 = 1;
    pub const WINDOWS_KEYS: u16 = 5;
    pub const RETRY: u16 = 6;
    pub const PICK_IMAGES: u16 = 7;
    pub const WATCH: u16 = 8;
    pub const LIMIT: u16 = 9;
    pub const IGNORED: u16 = 10;
    pub const CLEAR: u16 = 11;
    pub const SYNC: u16 = 12;
    pub const SYNC_NOW: u16 = 13;
    pub const PICK_SYNC: u16 = 14;
    pub const AUTOSTART: u16 = 15;
}

struct Facts {
    settings: Settings,
    problems: BTreeMap<&'static str, String>,
    sync: SyncStatus,
    sync_dir: Option<PathBuf>,
}

struct Controls {
    keys: Vec<Button>,
    windows_keys: Button,
    retry: Button,
    pick_images: Button,
    watch: Button,
    limit: Button,
    ignored: HWND,
    clear: Button,
    sync: Button,
    sync_now: Button,
    pick_sync: Button,
    autostart: Button,
}

/// Hinh da xep cho, toa do tinh tu dau noi dung.
enum Shape {
    Card(Area),
    Rule(Area),
    Notice(Area),
    Field(Area),
    Text { area: Area, text: String, font: Font, color: u32 },
}

struct Line<'a> {
    title: &'a str,
    note: String,
    control: Option<&'a Button>,
}

pub struct SettingsWindow {
    app: Arc<App>,
    window: Cell<HWND>,
    s: Cell<Scale>,
    icon: Cell<HICON>,
    controls: OnceCell<Controls>,
    facts: RefCell<Facts>,
    recording: Cell<Option<usize>>,
    note: RefCell<(String, bool)>,
    shapes: RefCell<Vec<Shape>>,
    scroll: Scroller,
    /// Vi tri cua tung control, toa do tinh tu dau noi dung.
    spots: RefCell<Vec<(HWND, Area)>>,
}

impl SettingsWindow {
    pub fn open(app: Arc<App>) -> Result<Rc<Self>> {
        let facts = RefCell::new(facts(&app));
        let this = Rc::new(Self {
            app,
            window: Cell::default(),
            s: Cell::new(Scale(1.0)),
            icon: Cell::default(),
            controls: OnceCell::new(),
            facts,
            recording: Cell::new(None),
            note: RefCell::default(),
            shapes: RefCell::default(),
            scroll: Scroller::default(),
            spots: RefCell::default(),
        });
        let work = win::cursor_screen().work;
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let window =
            ui::open(this.clone(), "Cài đặt SnapBoard", style, WINDOW_EX_STYLE(0), Area::new(work.x, work.y, 10, 10), None)?;
        this.window.set(window);
        this.set_scale(Scale::of(window));
        this.controls.set(this.create_controls()?).ok().context("cua so cai dat da mo")?;
        let (w, h) = this.outer(640.0, 760.0);
        let (w, h) = (w.min(work.w), h.min(work.h));
        ui::place(window, Area::new(work.x + (work.w - w) / 2, work.y + (work.h - h) / 2, w, h));
        this.show_facts();
        let _ = unsafe { ShowWindow(window, SW_SHOW) };
        this.to_front();
        Ok(this)
    }

    pub fn to_front(&self) {
        unsafe {
            if IsIconic(self.window.get()).as_bool() {
                let _ = ShowWindow(self.window.get(), SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.window.get());
        }
    }

    pub fn window(&self) -> HWND {
        self.window.get()
    }

    fn outer(&self, w: f32, h: f32) -> (i32, i32) {
        let s = self.s.get();
        let mut rect = RECT { right: s.px(w), bottom: s.px(h), ..Default::default() };
        let _ = unsafe {
            AdjustWindowRectExForDpi(&mut rect, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), (s.0 * 96.0) as u32)
        };
        (rect.right - rect.left, rect.bottom - rect.top)
    }

    fn set_scale(&self, s: Scale) {
        self.s.set(s);
        let size = s.px(32.0);
        let icon = unsafe {
            let instance = GetModuleHandleW(None).unwrap_or_default().into();
            LoadImageW(Some(instance), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
        };
        let old = self.icon.replace(icon.map(|i| HICON(i.0)).unwrap_or_default());
        let _ = unsafe { DestroyIcon(old) };
    }

    fn create_controls(&self) -> Result<Controls> {
        let window = self.window.get();
        let button = |id, kind, label: &str, name: &str| Button::new(window, id, kind, "", label, name);
        Ok(Controls {
            keys: HOTKEYS.iter().zip(id::KEYS..).map(|(k, id)| button(id, Kind::Keys, "", k.1)).collect::<Result<_>>()?,
            windows_keys: button(id::WINDOWS_KEYS, Kind::Plain, "Mở cài đặt bàn phím", "")?.behind(color::WARNING_BG),
            retry: button(id::RETRY, Kind::Plain, "Thử lại", "")?.behind(color::WARNING_BG),
            pick_images: button(id::PICK_IMAGES, Kind::Plain, "Đổi thư mục", "Đổi thư mục lưu ảnh")?,
            watch: button(id::WATCH, Kind::Toggle, "", "Ghi nhớ những gì đã copy")?,
            limit: button(id::LIMIT, Kind::Select, "", "Số mục giữ lại")?,
            ignored: ui::edit(
                window, id::IGNORED, ES_AUTOHSCROLL, "Tên ứng dụng, cách nhau bằng dấu phẩy. Ví dụ: 1Password, KeePass",
                self.s.get().font(14.0, false),
            )?,
            clear: button(id::CLEAR, Kind::Danger, "Xoá lịch sử", "")?,
            sync: button(id::SYNC, Kind::Toggle, "", "Sao lưu lên Google Drive")?,
            sync_now: button(id::SYNC_NOW, Kind::Plain, "Đồng bộ ngay", "")?,
            pick_sync: button(id::PICK_SYNC, Kind::Plain, "Đổi thư mục", "Đổi thư mục đồng bộ")?,
            autostart: button(id::AUTOSTART, Kind::Toggle, "", "Mở cùng Windows")?,
        })
    }

    // ---- Du lieu ----

    pub fn refresh(&self) {
        if self.recording.get().is_none() {
            self.facts.replace(facts(&self.app));
            self.show_facts();
        }
    }

    fn show_facts(&self) {
        let Some(c) = self.controls.get() else { return };
        {
            let facts = self.facts.borrow();
            let set = &facts.settings;
            for (i, (button, (name, title))) in c.keys.iter().zip(HOTKEYS).enumerate() {
                let recording = self.recording.get() == Some(i);
                let labels = keys::labels(&hotkey(&mut set.clone(), i).clone());
                button.set_on(recording);
                button.set_bad(!recording && facts.problems.contains_key(name));
                button.set_label(if recording { "Bấm tổ hợp phím…" } else { "Chưa đặt" });
                let state = if recording { "đang chờ phím".to_owned() } else { labels.join(" + ") };
                button.rename(&format!("{title}: {state}"));
                button.set_chips(if recording { Vec::new() } else { labels });
            }
            c.watch.set_on(set.watch_clipboard);
            c.sync.set_on(set.sync_enabled);
            c.autostart.set_on(set.autostart);
            c.limit.set_label(&set.clip_limit.to_string());
            if !ui::has_focus(c.ignored) {
                ui::set_text(c.ignored, &set.ignored_apps.join(", "));
            }
        }
        self.arrange();
    }

    pub fn sync_changed(&self, status: SyncStatus) {
        self.facts.borrow_mut().sync = status;
        self.arrange();
    }

    pub fn say(&self, text: &str, bad: bool) {
        self.note.replace((text.to_owned(), bad));
        if !bad {
            unsafe { SetTimer(Some(self.window.get()), NOTE_TIMER, 2000, None) };
        }
        ui::refresh(self.window.get(), None);
    }

    fn save(&self, edit: impl FnOnce(&mut Settings)) {
        let mut settings = self.app.settings();
        edit(&mut settings);
        if settings.image_dir != self.app.settings().image_dir {
            self.say("Đang chép ảnh sang thư mục mới…", false);
        }
        shell().save_settings(settings, |shell, result| {
            if let Some(window) = shell.settings_window() {
                window.refresh();
                match result {
                    Ok(()) => window.say("Đã lưu", false),
                    Err(error) => window.say(&error.to_string(), true),
                }
            }
        });
    }

    // ---- Ghi phim tat ----

    fn record(&self, index: Option<usize>) {
        self.recording.set(index);
        // Khong tat phim tat thi bam PrintScreen se chup luon.
        if index.is_some() {
            shell().pause_hotkeys();
            self.show_facts();
        } else {
            shell().register_hotkeys();
            self.refresh();
        }
    }

    fn record_key(&self, index: usize, message: &MSG) -> bool {
        let vk = message.wParam.0 as u32;
        let print_screen = vk == VK_SNAPSHOT.0 as u32;
        // Windows chi bao PrintScreen luc nha phim, cac phim khac lay luc bam xuong.
        let released = matches!(message.message, WM_KEYUP | WM_SYSKEYUP);
        if released != print_screen {
            return true;
        }
        let bits = ui::held_bits();
        if vk == VK_ESCAPE.0 as u32 {
            self.record(None);
            return true;
        }
        let new = if vk == VK_BACK.0 as u32 && bits == 0 {
            String::new()
        } else {
            let Some(name) = keys::name_of(vk) else { return true };
            if !keys::stands_alone(vk) && bits & !4 == 0 {
                self.say("Cần kèm Ctrl, Alt hoặc Win", true);
                return true;
            }
            keys::join(bits, &name)
        };
        let mut settings = self.app.settings();
        let twin = (0..HOTKEYS.len()).any(|i| i != index && !new.is_empty() && *hotkey(&mut settings, i) == new);
        if twin {
            self.say("Tổ hợp này đã dùng cho việc khác", true);
            return true;
        }
        self.recording.set(None);
        self.save(|s| *hotkey(s, index) = new);
        true
    }

    pub fn key(&self, message: &MSG) -> bool {
        if let Some(index) = self.recording.get() {
            return self.record_key(index, message);
        }
        if message.message != WM_KEYDOWN {
            return false;
        }
        let Some(c) = self.controls.get() else { return false };
        let page = self.scroll.view.get().h * 9 / 10;
        match VIRTUAL_KEY(message.wParam.0 as u16) {
            VK_TAB => {
                ui::move_focus(self.window.get(), ui::held(VK_SHIFT));
                self.reveal_focus();
            }
            // Roi o nhap de luu, khong dong cua so.
            VK_RETURN if ui::has_focus(c.ignored) => ui::focus(self.window.get()),
            VK_NEXT => self.scroll_by(page),
            VK_PRIOR => self.scroll_by(-page),
            VK_DOWN if !ui::has_focus(c.ignored) => self.scroll_by(self.s.get().px(60.0)),
            VK_UP if !ui::has_focus(c.ignored) => self.scroll_by(-self.s.get().px(60.0)),
            _ => return false,
        }
        true
    }

    fn reveal_focus(&self) {
        let pad = self.s.get().px(24.0);
        let area = self.spots.borrow().iter().find(|(window, _)| ui::has_focus(*window)).map(|(_, a)| *a);
        if area.is_some_and(|a| self.scroll.reveal(a.y - pad, a.bottom() + pad)) {
            self.move_controls();
        }
    }

    // ---- Xep cho ----

    fn arrange(&self) {
        let Some(c) = self.controls.get() else { return };
        let (s, view) = (self.s.get(), ui::client(self.window.get()));
        let facts = self.facts.borrow();
        let set = &facts.settings;
        let mut page = Page::new(s, view.w);
        for button in &c.keys {
            page.size(button, 150.0, 40.0);
        }
        for toggle in [&c.watch, &c.sync, &c.autostart] {
            page.size(toggle, 40.0, 24.0);
        }
        page.size(&c.limit, 110.0, 40.0);
        let line = |title, note: &str, control| Line { title, note: note.to_owned(), control: Some(control) };

        page.section("Phím tắt");
        for (button, (_, title)) in c.keys.iter().zip(HOTKEYS) {
            page.line(line(title, "", button));
        }
        let print_screen = facts.problems.keys().any(|k| hotkey_named(set, k) == "PrintScreen");
        if !facts.problems.is_empty() {
            page.notice(&notice(&facts), if print_screen { vec![&c.windows_keys, &c.retry] } else { vec![&c.retry] });
        }
        page.end();

        page.section("Ảnh chụp");
        page.line(line("Nơi lưu", &set.image_dir.to_string_lossy(), &c.pick_images));
        page.end();

        page.section("Clipboard");
        let private = "Nội dung được trình quản lý mật khẩu đánh dấu riêng tư luôn bị bỏ qua.";
        page.line(line("Ghi nhớ những gì đã copy", private, &c.watch));
        page.line(line("Số mục giữ lại", "", &c.limit));
        page.field("Không ghi khi copy từ", c.ignored);
        page.line(line("Lịch sử clipboard", "Cụm ghim và ảnh chụp không bị ảnh hưởng.", &c.clear));
        page.end();

        page.section("Đồng bộ Google Drive");
        let what = "Gồm ảnh chụp, cụm ghim và cài đặt. Lịch sử clipboard và ảnh gốc trước khi che mờ chỉ nằm trên máy này.";
        page.line(line("Sao lưu lên Google Drive", what, &c.sync));
        if set.sync_enabled {
            let (title, note) = match facts.sync.state {
                "ok" => ("Đã đồng bộ", format!("Lần cuối: {}", ago(facts.sync.at))),
                "syncing" => ("Đang đồng bộ…", String::new()),
                "error" => ("Chưa đồng bộ được", facts.sync.message.clone()),
                _ => ("Đang tắt", String::new()),
            };
            page.line(line(title, &note, &c.sync_now));
            let missing = "Chưa tìm thấy Google Drive trên máy này".to_owned();
            let folder = facts.sync_dir.as_ref().map_or(missing, |d| d.to_string_lossy().into_owned());
            page.line(line("Thư mục", &folder, &c.pick_sync));
        }
        page.end();

        page.section("Windows");
        page.line(line("Mở cùng Windows", "SnapBoard nằm ở khay hệ thống, không hiện cửa sổ.", &c.autostart));
        page.end();

        let shown: Vec<HWND> = page.spots.iter().map(|(window, _)| *window).collect();
        for button in [&c.windows_keys, &c.retry, &c.sync_now, &c.pick_sync] {
            if !shown.contains(&button.window) {
                button.show(false);
            }
        }
        self.scroll.view.set(view);
        self.scroll.total.set(page.y + s.px(16.0));
        self.scroll.by(0);
        self.shapes.replace(page.shapes);
        self.spots.replace(page.spots);
        drop(facts);
        self.move_controls();
    }

    fn move_controls(&self) {
        let at = self.scroll.at.get();
        for (window, area) in self.spots.borrow().iter() {
            let area = Area { y: area.y - at, ..*area };
            ui::place(*window, area);
            if !ui::is_visible(*window) {
                ui::show(*window, true);
            }
        }
        ui::refresh(self.window.get(), None);
    }

    fn scroll_by(&self, delta: i32) {
        if self.scroll.by(delta) {
            self.move_controls();
        }
    }

    pub fn wheel(&self, delta: i32) {
        self.scroll_by(-delta * self.s.get().px(120.0) / 120);
    }

    // ---- Ve ----

    fn paint(&self) {
        let (s, at) = (self.s.get(), self.scroll.at.get());
        let Some(c) = self.controls.get() else { return };
        ui::paint(self.window.get(), 300, |canvas| {
            canvas.clear(color::BACKGROUND);
            self.draw_header(canvas, at);
            for shape in self.shapes.borrow().iter() {
                let up = |a: &Area| Area { y: a.y - at, ..*a };
                match shape {
                    Shape::Card(a) => ui::draw_box(canvas, up(a), 12.0, s, color::SURFACE, Some(color::BORDER)),
                    Shape::Rule(a) => canvas.fill_area(up(a), color::BORDER),
                    Shape::Notice(a) => ui::draw_box(canvas, up(a), 12.0, s, color::WARNING_BG, None),
                    Shape::Field(a) => ui::draw_field(canvas, up(a), ui::has_focus(c.ignored), s),
                    Shape::Text { area, text, font, color } => {
                        canvas.text(text, up(area), *font, *color, DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL)
                    }
                }
            }
            self.scroll.draw(canvas, s);
        });
    }

    fn draw_header(&self, canvas: &mut Canvas, at: i32) {
        let (s, (left, width)) = (self.s.get(), column(self.s.get(), self.scroll.view.get().w));
        let y = s.px(20.0) - at;
        let size = s.px(32.0);
        let (x, top) = (left - canvas.area.x, y - canvas.area.y);
        let _ = unsafe { DrawIconEx(canvas.dc(), x, top, self.icon.get(), size, size, 0, None, DI_NORMAL) };
        let title = Area::new(left + s.px(42.0), y, s.px(200.0), size);
        ui::line(canvas, "SnapBoard", title, s.font(20.0, true), color::FOREGROUND);
        let (text, bad) = &*self.note.borrow();
        let note = Area::new(left + s.px(180.0), y, width - s.px(180.0), size);
        let ink = if *bad { color::DANGER } else { color::MUTED };
        canvas.text(text, note, s.font(12.0, false), ink, DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
    }

    // ---- Lenh ----

    fn command(&self, command: u16) {
        match command {
            id::KEYS..=3 => {
                let index = (command - id::KEYS) as usize;
                self.record(if self.recording.get() == Some(index) { None } else { Some(index) });
            }
            id::WINDOWS_KEYS => {
                let opened = std::process::Command::new("explorer.exe").arg("ms-settings:easeofaccess-keyboard").spawn();
                if let Err(error) = opened {
                    self.say(&error.to_string(), true);
                }
            }
            id::RETRY => {
                shell().register_hotkeys();
                self.refresh();
            }
            id::PICK_IMAGES => self.pick_folder("Chọn thư mục lưu ảnh", self.app.settings().image_dir, |s, d| s.image_dir = d),
            id::PICK_SYNC => {
                let start = self.app.settings().sync_dir.or_else(win::google_drive).unwrap_or_default();
                self.pick_folder("Chọn thư mục trên Google Drive", start, |s, d| s.sync_dir = Some(d));
            }
            id::WATCH => self.save(|s| s.watch_clipboard = !s.watch_clipboard),
            id::SYNC => self.save(|s| s.sync_enabled = !s.sync_enabled),
            id::AUTOSTART => self.save(|s| s.autostart = !s.autostart),
            id::SYNC_NOW => self.app.request_sync(),
            id::LIMIT => self.pick_limit(),
            id::CLEAR => self.clear_history(),
            _ => {}
        }
    }

    fn pick_limit(&self) {
        let Some(c) = self.controls.get() else { return };
        let current = self.app.settings().clip_limit;
        let mut limits = LIMITS.to_vec();
        if !limits.contains(&current) {
            limits.push(current);
        }
        let texts: Vec<String> = limits.iter().map(u32::to_string).collect();
        let items: Vec<(&str, bool)> = texts.iter().zip(&limits).map(|(t, l)| (t.as_str(), *l == current)).collect();
        let button = ui::screen_area(c.limit.window);
        if let Some(index) = ui::menu(self.window.get(), &items, (button.x, button.bottom() + 2), false) {
            self.save(|s| s.clip_limit = limits[index]);
        }
    }

    fn pick_folder(&self, title: &'static str, start: PathBuf, set: fn(&mut Settings, PathBuf)) {
        let owner = self.window.get().0 as isize;
        let _ = unsafe { EnableWindow(self.window.get(), false) };
        std::thread::spawn(move || {
            let picked = win::pick_folder(owner, title, &start);
            on_ui(move |shell| {
                let Some(this) = shell.settings_window() else { return };
                let _ = unsafe { EnableWindow(this.window.get(), true) };
                this.to_front();
                match picked {
                    Ok(Some(folder)) => this.save(|s| set(s, folder)),
                    Ok(None) => {}
                    Err(error) => this.say(&error.to_string(), true),
                }
            });
        });
    }

    fn clear_history(&self) {
        let question = ("Xoá toàn bộ lịch sử clipboard?", "Không khôi phục lại được.", "Xoá lịch sử");
        if !confirm(self.window.get(), question) {
            return;
        }
        match self.app.clear_history() {
            Ok(()) => self.say("Đã xoá lịch sử", false),
            Err(error) => self.say(&error.to_string(), true),
        }
    }
}

fn facts(app: &App) -> Facts {
    let sync = crate::state::lock(&app.sync_status).clone();
    Facts { settings: app.settings(), problems: app.hotkey_problems(), sync, sync_dir: app.sync_dir() }
}

fn hotkey(settings: &mut Settings, index: usize) -> &mut String {
    match index {
        0 => &mut settings.hotkey_region,
        1 => &mut settings.hotkey_screen,
        _ => &mut settings.hotkey_board,
    }
}

fn hotkey_named(settings: &Settings, name: &str) -> String {
    let index = HOTKEYS.iter().position(|k| k.0 == name).unwrap_or(0);
    hotkey(&mut settings.clone(), index).clone()
}

fn notice(facts: &Facts) -> String {
    let keys: Vec<String> = facts.problems.keys().map(|k| hotkey_named(&facts.settings, k)).collect();
    let others: Vec<String> =
        keys.iter().filter(|k| *k != "PrintScreen").map(|k| keys::labels(k).join(" + ")).collect();
    let mut text = String::new();
    if keys.len() > others.len() {
        text += "Windows đang dành phím PrtSc cho Snipping Tool. Bấm Mở cài đặt bàn phím, tắt mục “Use the Print screen key to open…”, rồi quay lại đây. ";
    }
    if !others.is_empty() {
        text += &format!("{} đang bị ứng dụng khác dùng. ", others.join(", "));
    }
    text + "Muốn dùng phím khác thì bấm vào ô phím ở trên."
}

/// Hop hoi cua Windows voi chu tren nut do minh dat. Lay ham luc can dung vi chi ban comctl32 moi moi co.
fn confirm(owner: HWND, (title, text, yes): (&str, &str, &str)) -> bool {
    type TaskDialog = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut i32) -> HRESULT;
    let (title, text, yes, no) = (HSTRING::from(title), HSTRING::from(text), HSTRING::from(yes), HSTRING::from("Huỷ"));
    unsafe {
        let found = GetModuleHandleW(w!("comctl32.dll")).ok().and_then(|m| GetProcAddress(m, s!("TaskDialogIndirect")));
        let Some(found) = found else {
            return MessageBoxW(Some(owner), &text, &title, MB_OKCANCEL | MB_ICONWARNING) == IDOK;
        };
        let show: TaskDialog = std::mem::transmute(found);
        let buttons = [
            TASKDIALOG_BUTTON { nButtonID: 100, pszButtonText: PCWSTR(yes.as_ptr()) },
            TASKDIALOG_BUTTON { nButtonID: IDCANCEL.0, pszButtonText: PCWSTR(no.as_ptr()) },
        ];
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: owner,
            // Cho phep Esc va dat hop giua cua so cai dat.
            dwFlags: windows::Win32::UI::Controls::TASKDIALOG_FLAGS(0x0008 | 0x1000),
            pszWindowTitle: w!("SnapBoard"),
            pszMainInstruction: PCWSTR(title.as_ptr()),
            pszContent: PCWSTR(text.as_ptr()),
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            nDefaultButton: IDCANCEL.0,
            ..Default::default()
        };
        let mut picked = 0;
        show(&config, &mut picked, std::ptr::null_mut(), std::ptr::null_mut()).is_ok() && picked == 100
    }
}

/// (Mep trai, be rong) cua cot noi dung.
fn column(s: Scale, width: i32) -> (i32, i32) {
    let outer = width.min(s.px(680.0));
    let pad = s.px(if width < s.px(520.0) { 12.0 } else { 20.0 });
    ((width - outer) / 2 + pad, outer - pad * 2)
}

/// Xep cac dong tu tren xuong.
struct Page {
    s: Scale,
    x: i32,
    w: i32,
    y: i32,
    pad: i32,
    /// Vi tri tam the dang mo trong `shapes`.
    top: usize,
    first: bool,
    shapes: Vec<Shape>,
    spots: Vec<(HWND, Area)>,
    sizes: Vec<(HWND, i32, i32)>,
}

impl Page {
    fn new(s: Scale, width: i32) -> Self {
        let (x, w) = column(s, width);
        let pad = s.px(if width < s.px(520.0) { 14.0 } else { 20.0 });
        Self { s, x, w, y: s.px(68.0), pad, top: 0, first: true, shapes: vec![], spots: vec![], sizes: vec![] }
    }

    fn size(&mut self, button: &Button, w: f32, h: f32) {
        self.sizes.push((button.window, self.s.px(w), self.s.px(h)));
    }

    fn size_of(&self, button: &Button) -> (i32, i32) {
        let fixed = self.sizes.iter().find(|s| s.0 == button.window).map(|s| (s.1, s.2));
        fixed.unwrap_or_else(|| (button.fit(self.s, 12.0), self.s.px(36.0)))
    }

    fn text(&mut self, area: Area, text: &str, font: Font, color: u32) {
        self.shapes.push(Shape::Text { area, text: text.to_owned(), font, color });
    }

    fn section(&mut self, title: &str) {
        self.top = self.shapes.len();
        // Cho san cho the nen, biet chieu cao roi moi dien.
        self.shapes.push(Shape::Card(Area::new(self.x, self.y, self.w, 0)));
        self.y += self.s.px(17.0);
        let area = Area::new(self.x + self.pad, self.y, self.w - self.pad * 2, self.s.px(26.0));
        self.text(area, title, self.s.font(16.0, true), color::FOREGROUND);
        self.y += self.s.px(24.0);
        self.first = true;
    }

    fn end(&mut self) {
        self.y += self.s.px(9.0);
        let bottom = self.y;
        if let Shape::Card(area) = &mut self.shapes[self.top] {
            area.h = bottom - area.y;
        }
        self.y += self.s.px(16.0);
    }

    fn rule(&mut self) {
        if !self.first {
            let line = self.s.px(1.0).max(1);
            self.shapes.push(Shape::Rule(Area::new(self.x + self.pad, self.y, self.w - self.pad * 2, line)));
        }
        self.first = false;
    }

    fn line(&mut self, line: Line<'_>) {
        self.rule();
        let s = self.s;
        let (w, h) = line.control.map_or((0, 0), |c| self.size_of(c));
        let left = self.x + self.pad;
        let width = self.w - self.pad * 2 - w - s.px(24.0);
        let font = s.font(13.0, false);
        let note = if line.note.is_empty() { 0 } else { text_height(&line.note, font, width) };
        let body = s.px(20.0) + note;
        let height = s.px(60.0).max(body + s.px(20.0)).max(h + s.px(20.0));
        let top = self.y + (height - body) / 2;
        self.text(Area::new(left, top, width, s.px(22.0)), line.title, s.font(14.0, true), color::FOREGROUND);
        if note > 0 {
            self.text(Area::new(left, top + s.px(20.0), width, note + s.px(4.0)), &line.note, font, color::MUTED);
        }
        if let Some(control) = line.control {
            let area = Area::new(self.x + self.w - self.pad - w, self.y + (height - h) / 2, w, h);
            self.spots.push((control.window, area));
        }
        self.y += height;
    }

    fn field(&mut self, title: &str, edit: HWND) {
        self.rule();
        let s = self.s;
        let (left, width) = (self.x + self.pad, self.w - self.pad * 2);
        self.text(Area::new(left, self.y + s.px(10.0), width, s.px(22.0)), title, s.font(14.0, true), color::FOREGROUND);
        let field = Area::new(left, self.y + s.px(38.0), width, s.px(40.0));
        self.shapes.push(Shape::Field(field));
        let height = text_size("Ấg", s.font(14.0, false)).1 + 2;
        let inner = Area::new(field.x + s.px(12.0), field.y + (field.h - height) / 2, field.w - s.px(24.0), height);
        self.spots.push((edit, inner));
        self.y += s.px(88.0);
    }

    fn notice(&mut self, text: &str, buttons: Vec<&Button>) {
        let s = self.s;
        let (left, width) = (self.x + self.pad, self.w - self.pad * 2);
        let font = s.font(14.0, false);
        let height = text_height(text, font, width - s.px(28.0));
        let top = self.y + s.px(4.0);
        self.shapes.push(Shape::Notice(Area::new(left, top, width, height + s.px(70.0))));
        self.text(Area::new(left + s.px(14.0), top + s.px(12.0), width - s.px(28.0), height + 4), text, font, color::WARNING);
        let mut x = left + s.px(14.0);
        for button in buttons {
            let (w, h) = self.size_of(button);
            self.spots.push((button.window, Area::new(x, top + height + s.px(22.0), w, h)));
            x += w + s.px(8.0);
        }
        self.y = top + height + s.px(82.0);
    }
}

impl Window for SettingsWindow {
    fn message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        self.controls.get()?;
        match message {
            WM_PAINT => self.paint(),
            WM_SIZE => self.arrange(),
            WM_GETMINMAXINFO => {
                let info = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
                let (w, h) = self.outer(420.0, 480.0);
                info.ptMinTrackSize = windows::Win32::Foundation::POINT { x: w, y: h };
            }
            WM_DPICHANGED => {
                self.set_scale(Scale((w.0 & 0xFFFF) as f32 / 96.0));
                if let Some(c) = self.controls.get() {
                    let font = WPARAM(crate::canvas::handle(self.s.get().font(14.0, false)).0 as usize);
                    unsafe { SendMessageW(c.ignored, WM_SETFONT, Some(font), None) };
                }
                ui::place(window, Area::from(unsafe { *(l.0 as *const RECT) }));
                self.arrange();
            }
            WM_ACTIVATE => {
                if w.0 & 0xFFFF == WA_INACTIVE as usize {
                    if self.recording.get().is_some() {
                        self.record(None);
                    }
                } else {
                    // Nguoi dung co the vua tat muc PrtSc trong cai dat Windows.
                    self.refresh();
                }
                return None;
            }
            WM_COMMAND => {
                let (command, code) = (w.0 as u16, (w.0 >> 16) as u32);
                match (command, code) {
                    (id::IGNORED, EN_KILLFOCUS) => {
                        let text = ui::text_of(HWND(l.0 as _));
                        let apps: Vec<String> =
                            text.split(',').map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned).collect();
                        if apps != self.app.settings().ignored_apps {
                            self.save(|s| s.ignored_apps = apps);
                        }
                        ui::refresh(window, None);
                    }
                    (id::IGNORED, EN_SETFOCUS) => ui::refresh(window, None),
                    (id::IGNORED, _) => {}
                    (command, 0) => self.command(command),
                    _ => {}
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ui::mouse(l);
                ui::focus(window);
                if self.scroll.press(x, y, self.s.get()) {
                    unsafe { SetCapture(window) };
                    self.move_controls();
                }
            }
            WM_MOUSEMOVE => {
                if self.scroll.drag(ui::mouse(l).1, self.s.get()) == Some(true) {
                    self.move_controls();
                }
            }
            WM_LBUTTONUP => {
                if self.scroll.release() {
                    let _ = unsafe { ReleaseCapture() };
                }
            }
            WM_TIMER if w.0 == NOTE_TIMER => {
                let _ = unsafe { KillTimer(Some(window), NOTE_TIMER) };
                if !self.note.borrow().1 {
                    self.note.take();
                    ui::refresh(window, None);
                }
            }
            WM_DESTROY => {
                if self.recording.take().is_some() {
                    shell().register_hotkeys();
                }
                let _ = unsafe { DestroyIcon(self.icon.take()) };
                shell().settings_closed();
            }
            _ => return None,
        }
        Some(0)
    }
}
