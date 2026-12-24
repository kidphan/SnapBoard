//! Vo ung dung: mot cua so an nhan phim tat, khay va clipboard; goi ba cua so kia; hai viec nen (clipboard, dong bo).

use crate::board::Board;
use crate::canvas::Area;
use crate::capture::{Capture, Pen};
use crate::keys;
use crate::settings_window::SettingsWindow;
use crate::state::{App, List, SyncStatus, lock};
use crate::ui::{self, Window};
use crate::win;
use anyhow::{Context, Result};
use snapboard_core::settings::Settings;
use snapboard_core::store::now_ms;
use snapboard_core::{sync, text};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const TASK: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
/// Ban thu hai vua duoc mo: hien bang cua ban dang chay.
const SHOW: u32 = WM_APP + 3;
const CLIP_TIMER: usize = 1;
const MENU_TIMER: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Region,
    Screen,
    Board,
    Settings,
}

pub struct Shell {
    pub app: Arc<App>,
    pub pen: Cell<Pen>,
    window: Cell<HWND>,
    board: RefCell<Option<Rc<Board>>>,
    capture: RefCell<Option<Rc<Capture>>>,
    settings: RefCell<Option<Rc<SettingsWindow>>>,
    /// App dang dung truoc khi mo cua so cua minh, de tra tieu diem ve.
    previous: Cell<isize>,
    /// Muc vua chon o menu khay, cho menu dong han roi moi lam.
    pending: Cell<Option<Action>>,
    quitting: Cell<bool>,
    icon: Cell<HICON>,
    taskbar_created: u32,
}

thread_local! {
    static SHELL: OnceCell<Rc<Shell>> = const { OnceCell::new() };
}

/// Chi goi tu luong giao dien.
pub fn shell() -> Rc<Shell> {
    SHELL.with(|s| s.get().expect("goi tu luong giao dien, sau khi khoi dong").clone())
}

type Task = Box<dyn FnOnce(&Shell) + Send>;
static TASKS: Mutex<Vec<Task>> = Mutex::new(Vec::new());
static MAIN: AtomicIsize = AtomicIsize::new(0);

/// Nho luong giao dien lam viec nay; goi duoc tu moi luong.
pub fn on_ui(task: impl FnOnce(&Shell) + Send + 'static) {
    lock(&TASKS).push(Box::new(task));
    let _ = unsafe { PostMessageW(Some(HWND(MAIN.load(Ordering::Relaxed) as _)), TASK, WPARAM(0), LPARAM(0)) };
}

pub fn run() -> Result<()> {
    let (pictures, local_data) = win::user_folders()?;
    let home = App::home(&local_data);
    // Moi thu muc du lieu chi co mot ban chay.
    let title = HSTRING::from(format!("SnapBoard {}", text::hash(home.to_string_lossy().to_lowercase().as_bytes())));
    let _only = unsafe { CreateMutexW(None, true, &title) }?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return wake_other(&title);
    }
    let (sync_signal, sync_requests) = channel();
    let (app, first_run) = App::open(home, pictures, sync_signal)?;
    let shell = Rc::new(Shell {
        app: Arc::new(app),
        pen: Cell::default(),
        window: Cell::default(),
        board: RefCell::default(),
        capture: RefCell::default(),
        settings: RefCell::default(),
        previous: Cell::new(0),
        pending: Cell::new(None),
        quitting: Cell::new(false),
        icon: Cell::default(),
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
    });
    let window = ui::open(
        Rc::new(MainWindow), &title.to_string(), WS_POPUP, WS_EX_TOOLWINDOW, Area::new(0, 0, 0, 0), None,
    )?;
    shell.window.set(window);
    MAIN.store(window.0 as isize, Ordering::Relaxed);
    SHELL.with(|s| s.set(shell.clone())).ok().context("khoi dong hai lan")?;

    shell.add_tray();
    shell.register_hotkeys();
    shell.app.apply_autostart()?;
    unsafe { AddClipboardFormatListener(window) }?;
    let app = shell.app.clone();
    std::thread::spawn(move || run_sync(&app, &sync_requests));
    // Khoi dong cung Windows thi nam yen o khay; tu mo tay thi cho thay app dang chay.
    if first_run {
        shell.open_settings()?;
    } else if !std::env::args().any(|a| a == "--nen") {
        shell.toggle_board()?;
    }

    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if !shell.before(&message) {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    shell.tray(NIM_DELETE, "");
    Ok(())
}

fn wake_other(title: &HSTRING) -> Result<()> {
    unsafe {
        let window = FindWindowW(ui::CLASS, title)?;
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let _ = AllowSetForegroundWindow(process);
        Ok(PostMessageW(Some(window), SHOW, WPARAM(0), LPARAM(0))?)
    }
}

struct MainWindow;

impl Window for MainWindow {
    fn message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        let shell = SHELL.with(|s| s.get().cloned())?;
        match message {
            TASK => {
                let tasks = std::mem::take(&mut *lock(&TASKS));
                tasks.into_iter().for_each(|task| task(&shell));
            }
            SHOW => shell.report(shell.toggle_board()),
            TRAY => match l.0 as u32 & 0xFFFF {
                WM_LBUTTONUP => shell.report(shell.toggle_board()),
                WM_RBUTTONUP => shell.tray_menu(),
                _ => {}
            },
            WM_HOTKEY => shell.act([Action::Region, Action::Screen, Action::Board][w.0.min(2)]),
            // Mot lan copy co the bao nhieu lan; gop lai va cho app nguon dat du dinh dang.
            WM_CLIPBOARDUPDATE => {
                unsafe { SetTimer(Some(window), CLIP_TIMER, 60, None) };
            }
            WM_TIMER => {
                let _ = unsafe { KillTimer(Some(window), w.0) };
                match w.0 {
                    CLIP_TIMER => collect_clipboard(shell.app.clone()),
                    _ => shell.pending.take().into_iter().for_each(|action| shell.act(action)),
                }
            }
            // Explorer khoi dong lai thi khay mat het icon.
            _ if message == shell.taskbar_created => shell.add_tray(),
            _ => return None,
        }
        Some(0)
    }
}

impl Shell {
    pub fn board(&self) -> Option<Rc<Board>> {
        self.board.borrow().clone()
    }
    pub fn capture(&self) -> Option<Rc<Capture>> {
        self.capture.borrow().clone()
    }
    pub fn settings_window(&self) -> Option<Rc<SettingsWindow>> {
        self.settings.borrow().clone()
    }

    /// Phim va con lan chuot di qua day truoc khi toi control dang co tieu diem.
    fn before(&self, message: &MSG) -> bool {
        let keyboard = matches!(message.message, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP);
        if !keyboard && message.message != WM_MOUSEWHEEL {
            return false;
        }
        let root = unsafe { GetAncestor(message.hwnd, GA_ROOT) };
        let settings = self.settings_window().filter(|w| w.window() == root);
        let board = self.board().filter(|b| b.window() == root);
        if message.message == WM_MOUSEWHEEL {
            let delta = (message.wParam.0 >> 16) as i16 as i32;
            // O nhieu dong trong form tu cuon lay.
            match (settings, board.filter(|b| !b.is_editing())) {
                (Some(window), _) => window.wheel(delta),
                (_, Some(board)) => board.wheel(delta),
                _ => return false,
            }
            return true;
        }
        if let Some(window) = settings {
            return window.key(message) || ui::common_key(message);
        }
        if ui::common_key(message) {
            return true;
        }
        if let Some(board) = board {
            return board.key(message);
        }
        self.capture().filter(|c| c.owns(root)).is_some_and(|c| c.key(message))
    }

    fn act(&self, action: Action) {
        self.report(match action {
            Action::Region => self.start_capture(false),
            Action::Screen => self.start_capture(true),
            Action::Board => self.toggle_board(),
            Action::Settings => self.open_settings(),
        });
    }

    /// Loi tu phim tat hay khay khong co cho hien ngay, nen dua len chu thich o khay.
    fn report(&self, result: Result<()>) {
        if let Err(error) = result {
            eprintln!("{error:#}");
            self.tray(NIM_MODIFY, &format!("SnapBoard: {error}"));
        }
    }

    fn remember_window(&self) {
        let current = win::foreground();
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(HWND(current as _), Some(&mut process)) };
        if process != std::process::id() {
            self.previous.set(current);
        }
    }

    // ---- Chup ----

    fn start_capture(&self, whole_screen: bool) -> Result<()> {
        if self.capture().is_some() {
            return Ok(());
        }
        self.remember_window();
        let screen = win::cursor_screen().all;
        let frame = win::grab(screen)?;
        let capture = Capture::select(self.app.clone(), frame, screen, whole_screen)?;
        self.capture.replace(Some(capture));
        Ok(())
    }

    pub fn start_edit(&self, id: &str) -> Result<()> {
        if self.capture().is_some() {
            return Ok(());
        }
        // Danh dau truoc khi doc, de dong bo khong thay ban goc giua chung.
        *lock(&self.app.editing) = Some(id.to_owned());
        let opened = self.app.reopen_shot(id).and_then(|(shot, frame, marks)| {
            Capture::edit(self.app.clone(), frame, win::cursor_screen().all, shot, marks)
        });
        match opened {
            Ok(capture) => {
                self.capture.replace(Some(capture));
                self.hide_board();
                Ok(())
            }
            Err(error) => {
                *lock(&self.app.editing) = None;
                Err(error)
            }
        }
    }

    pub fn close_capture(&self) {
        let Some(capture) = self.capture.take() else { return };
        capture.destroy();
        drop(capture);
        let edited = lock(&self.app.editing).take().is_some();
        if self.quitting.get() {
            return unsafe { PostQuitMessage(0) };
        }
        win::focus(self.previous.get());
        if edited {
            self.app.request_sync();
            self.changed(Some(List::Shots));
        }
    }

    // ---- Bang chon nhanh ----

    pub fn toggle_board(&self) -> Result<()> {
        let open = self.board();
        if let Some(board) = &open
            && ui::is_visible(board.window())
            && win::foreground() == board.window().0 as isize
        {
            self.hide_board();
            return Ok(());
        }
        self.remember_window();
        let board = match open {
            Some(board) => board,
            None => Board::open(self.app.clone())?,
        };
        self.board.replace(Some(board.clone()));
        board.present(&win::cursor_screen());
        Ok(())
    }

    /// Dang dien form do thi chi an di; con lai huy han cho nhe.
    pub fn hide_board(&self) {
        let Some(board) = self.board() else { return };
        if board.is_editing() {
            return ui::show(board.window(), false);
        }
        self.board.take();
        let _ = unsafe { DestroyWindow(board.window()) };
    }

    /// Nguoi dung vua chuyen sang cua so khac.
    pub fn leave_board(&self) {
        if self.board().is_some_and(|b| !b.is_editing() && win::foreground() != b.window().0 as isize) {
            self.hide_board();
        }
    }

    /// Clipboard da co noi dung; dua app cu len roi dan ho.
    pub fn paste_and_hide(&self) {
        let target = self.previous.get();
        std::thread::spawn(move || {
            win::paste_into(target);
            on_ui(|shell| shell.hide_board());
        });
    }

    /// `None`: moi danh sach deu co the da doi.
    pub fn changed(&self, list: Option<List>) {
        if let Some(board) = self.board() {
            board.changed(list);
        }
    }

    // ---- Cai dat ----

    pub fn open_settings(&self) -> Result<()> {
        if let Some(open) = self.settings_window() {
            open.to_front();
            return Ok(());
        }
        let window = SettingsWindow::open(self.app.clone())?;
        self.settings.replace(Some(window));
        Ok(())
    }

    pub fn open_settings_from_board(&self) {
        self.report(self.open_settings());
        self.hide_board();
    }

    pub fn settings_closed(&self) {
        self.settings.take();
    }

    /// Doi thu muc anh phai chep ca kho, nen lam o luong rieng.
    pub fn save_settings(&self, mut settings: Settings, done: fn(&Shell, Result<()>)) {
        settings.clip_limit = settings.clip_limit.clamp(20, 5000);
        settings.updated_at = now_ms();
        let apply = move |shell: &Shell, saved: Result<()>| {
            shell.register_hotkeys();
            let result = saved.and_then(|()| shell.app.apply_autostart());
            shell.app.request_sync();
            done(shell, result);
        };
        if settings.image_dir == self.app.settings().image_dir {
            return apply(self, self.app.save_settings(settings));
        }
        let app = self.app.clone();
        std::thread::spawn(move || {
            let result = app.move_images(settings);
            on_ui(move |shell| apply(shell, result));
        });
    }

    // ---- Phim tat ----

    pub fn pause_hotkeys(&self) {
        for id in 0..3 {
            let _ = unsafe { UnregisterHotKey(Some(self.window.get()), id) };
        }
    }

    pub fn register_hotkeys(&self) {
        self.pause_hotkeys();
        let mut errors = std::collections::BTreeMap::new();
        for (id, (name, keys)) in self.app.settings_hotkeys().into_iter().enumerate() {
            if keys.is_empty() {
                continue;
            }
            let registered = keys::parse(&keys).is_some_and(|(bits, key)| unsafe {
                RegisterHotKey(Some(self.window.get()), id as i32, HOT_KEY_MODIFIERS(bits) | MOD_NOREPEAT, key).is_ok()
            });
            if !registered {
                errors.insert(name, "Phím này đang bị Windows hoặc ứng dụng khác dùng".to_owned());
            }
        }
        *lock(&self.app.hotkey_errors) = errors;
        self.update_tray();
    }

    // ---- Khay he thong ----

    fn add_tray(&self) {
        if self.icon.get().is_invalid() {
            let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
            let icon = unsafe {
                let instance = GetModuleHandleW(None).unwrap_or_default().into();
                LoadImageW(Some(instance), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            };
            self.icon.set(icon.map(|i| HICON(i.0)).unwrap_or_default());
        }
        self.tray(NIM_ADD, "SnapBoard");
    }

    fn tray(&self, action: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE, tip: &str) {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window.get(),
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TRAY,
            hIcon: self.icon.get(),
            ..Default::default()
        };
        let room = data.szTip.len() - 1;
        for (slot, unit) in data.szTip[..room].iter_mut().zip(tip.encode_utf16()) {
            *slot = unit;
        }
        let _ = unsafe { Shell_NotifyIconW(action, &data) };
    }

    fn update_tray(&self) {
        let sync = lock(&self.app.sync_status).clone();
        let text = if !self.app.hotkey_problems().is_empty() {
            "SnapBoard: có phím tắt chưa dùng được, mở Cài đặt để đổi".to_owned()
        } else if sync.state == "error" {
            format!("SnapBoard: chưa đồng bộ. {}", sync.message)
        } else {
            "SnapBoard".to_owned()
        };
        self.tray(NIM_MODIFY, &text);
    }

    fn tray_menu(&self) {
        let items = ["Chụp vùng", "Chụp cả màn hình", "Mở SnapBoard", "", "Cài đặt", "", "Thoát"].map(|t| (t, false));
        let window = self.window.get();
        // Khong dua cua so len truoc thi bam ra ngoai menu khong dong.
        self.remember_window();
        let _ = unsafe { SetForegroundWindow(window) };
        let picked = ui::menu(window, &items, win::cursor_screen().cursor, true);
        let action = match picked {
            Some(0) => Action::Region,
            Some(1) => Action::Screen,
            Some(2) => Action::Board,
            Some(4) => Action::Settings,
            Some(6) => return self.quit(),
            _ => return,
        };
        // Cho menu dong han roi moi chup, khong thi menu dinh vao anh.
        self.pending.set(Some(action));
        unsafe { SetTimer(Some(window), MENU_TIMER, 250, None) };
    }

    fn quit(&self) {
        self.quitting.set(true);
        // Dang ghi chu do thi luu xong roi moi thoat.
        match self.capture() {
            Some(capture) => capture.finish(false),
            None => unsafe { PostQuitMessage(0) },
        }
    }
}

// ---- Viec nen ----

fn collect_clipboard(app: Arc<App>) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    std::thread::spawn(move || {
        let _turn = lock(&ONE_AT_A_TIME);
        match app.collect_clipboard() {
            Ok(true) => on_ui(|shell| shell.changed(Some(List::Clips))),
            Ok(false) => {}
            Err(error) => eprintln!("clipboard: {error:#}"),
        }
    });
}

fn run_sync(app: &App, requests: &Receiver<()>) {
    loop {
        sync_once(app);
        if let Err(error) = app.tidy() {
            eprintln!("don lich su: {error:#}");
        }
        // Moi phut nhin xem may khac co gi moi; co thay doi thi gop trong 2 giay roi dong bo.
        match requests.recv_timeout(Duration::from_secs(60)) {
            Ok(()) => {
                std::thread::sleep(Duration::from_secs(2));
                while requests.try_recv().is_ok() {}
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn sync_once(app: &App) {
    if !app.settings().sync_enabled {
        return set_sync(app, "off", String::new());
    }
    let Some(remote) = app.sync_dir() else {
        return set_sync(app, "error", "Không thấy Google Drive. Mở Google Drive rồi SnapBoard tự đồng bộ tiếp.".into());
    };
    if lock(&app.sync_status).state != "ok" {
        set_sync(app, "syncing", String::new());
    }
    match pull_and_push(app, &remote) {
        Ok(()) => set_sync(app, "ok", String::new()),
        Err(error) => set_sync(app, "error", format!("{error:#}")),
    }
}

fn pull_and_push(app: &App, remote: &std::path::Path) -> Result<()> {
    let settings = app.settings();
    let outcome = sync::run(&sync::SyncInput {
        store: &app.store,
        remote,
        image_dir: &settings.image_dir,
        device: &app.device,
        device_name: &std::env::var("COMPUTERNAME").unwrap_or_default(),
        settings: settings.shared(),
        editing: &|id| lock(&app.editing).as_deref() == Some(id),
    })?;
    for path in outcome.removed.iter().filter(|p| p.exists()) {
        win::recycle(path)?;
    }
    for id in &outcome.replaced {
        app.forget_original(id);
    }
    if let Some(shared) = outcome.settings {
        let mut settings = app.settings();
        settings.adopt(&shared);
        app.save_settings(settings)?;
        on_ui(|shell| {
            shell.register_hotkeys();
            if let Some(window) = shell.settings_window() {
                window.refresh();
            }
        });
    }
    if outcome.changed {
        on_ui(|shell| shell.changed(None));
    }
    Ok(())
}

fn set_sync(app: &App, state: &'static str, message: String) {
    let status = SyncStatus { state, message, at: now_ms() };
    *lock(&app.sync_status) = status.clone();
    on_ui(move |shell| {
        shell.update_tray();
        if let Some(window) = shell.settings_window() {
            window.sync_changed(status);
        }
    });
}
