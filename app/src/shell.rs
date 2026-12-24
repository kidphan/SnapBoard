//! Cua so, phim tat, khay he thong va hai luong nen (clipboard, dong bo).

use crate::state::{App, SyncStatus, lock};
use crate::win;
use anyhow::{Context, Result};
use serde_json::json;
use snapboard_core::{store::now_ms, sync};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::Color;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, Monitor, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const BOARD: (f64, f64) = (440.0, 600.0);
const TRAY: &str = "khay";

pub fn state(app: &AppHandle) -> Arc<App> {
    app.state::<Arc<App>>().inner().clone()
}

fn window(app: &AppHandle, label: &str) -> Result<WebviewWindow> {
    app.get_webview_window(label).with_context(|| format!("thiếu cửa sổ {label}"))
}

/// Hai cua so nay tao san luc khoi dong va chi an di, de bam phim la hien ngay.
pub fn create_windows(app: &AppHandle) -> Result<()> {
    WebviewWindowBuilder::new(app, "capture", WebviewUrl::App("capture.html".into()))
        .title("SnapBoard - Chụp")
        .visible(false)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .background_color(Color(27, 27, 31, 255))
        .build()?;
    let board = WebviewWindowBuilder::new(app, "board", WebviewUrl::App("board.html".into()))
        .title("SnapBoard")
        .visible(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .inner_size(BOARD.0, BOARD.1)
        .background_color(Color(255, 255, 255, 255))
        .build()?;
    let handle = app.clone();
    board.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event
            && !state(&handle).keep_board.load(Ordering::Relaxed)
        {
            hide_board(&handle);
        }
    });
    Ok(())
}

pub fn open_settings(app: &AppHandle) -> Result<()> {
    if let Some(open) = app.get_webview_window("settings") {
        open.unminimize()?;
        return Ok(open.set_focus()?);
    }
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Cài đặt SnapBoard")
        .inner_size(640.0, 760.0)
        .min_inner_size(420.0, 480.0)
        .center()
        .background_color(Color(244, 244, 246, 255))
        .build()?;
    Ok(())
}

fn cursor_monitor(app: &AppHandle) -> Result<(Monitor, PhysicalPosition<f64>)> {
    let cursor = app.cursor_position()?;
    let monitor = app.monitor_from_point(cursor.x, cursor.y)?.or(app.primary_monitor()?);
    Ok((monitor.context("không tìm thấy màn hình")?, cursor))
}

/// Ghi lai app dang dung de sau do tra tieu diem ve; bo qua chinh cac cua so cua minh.
fn remember_window(app: &AppHandle) {
    let current = win::foreground();
    let own = app.webview_windows().values().any(|w| w.hwnd().is_ok_and(|h| h.0 as isize == current));
    if !own {
        state(app).previous_window.store(current, Ordering::Relaxed);
    }
}

// ---- Chup ----

pub fn start_capture(app: &AppHandle, whole_screen: bool) -> Result<()> {
    let capture = window(app, "capture")?;
    if capture.is_visible()? {
        return Ok(());
    }
    let state = state(app);
    remember_window(app);
    let (monitor, _) = cursor_monitor(app)?;
    let (at, size) = (*monitor.position(), *monitor.size());
    let frame = win::grab(at.x, at.y, size.width as i32, size.height as i32)?;
    *lock(&state.frame) = Some(frame);
    let number = state.frame_no.fetch_add(1, Ordering::Relaxed) + 1;
    capture.set_position(at)?;
    capture.set_size(size)?;
    // Giao dien ve xong se goi `capture_ready` de hien cua so, nen khong nhay hinh cu.
    app.emit_to(
        "capture",
        "capture",
        json!({ "url": format!("/frame/{number}"), "width": size.width, "height": size.height, "whole": whole_screen }),
    )?;
    Ok(())
}

pub fn start_edit(app: &AppHandle, id: &str) -> Result<()> {
    let state = state(app);
    let capture = window(app, "capture")?;
    if capture.is_visible()? {
        return Ok(());
    }
    let shot = state.find_shot(id)?;
    state.ensure_original(&shot)?;
    *lock(&state.editing) = Some(shot.id.clone());
    let (monitor, _) = cursor_monitor(app)?;
    let size = *monitor.size();
    capture.set_position(*monitor.position())?;
    capture.set_size(size)?;
    hide_board(app);
    app.emit_to(
        "capture",
        "edit",
        json!({ "url": format!("/goc/{}?v={}", shot.id, now_ms()), "shot": shot, "marks": state.store.shot_marks(id)?,
            "screen": { "width": size.width, "height": size.height } }),
    )?;
    Ok(())
}

pub fn show_capture(app: &AppHandle) -> Result<()> {
    let capture = window(app, "capture")?;
    capture.show()?;
    Ok(capture.set_focus()?)
}

pub fn close_capture(app: &AppHandle) -> Result<()> {
    window(app, "capture")?.hide()?;
    let state = state(app);
    *lock(&state.frame) = None;
    let edited = lock(&state.editing).take().is_some();
    win::focus(state.previous_window.load(Ordering::Relaxed));
    if edited {
        state.request_sync();
        app.emit_to("board", "changed", "shots")?;
    }
    Ok(())
}

// ---- Bang chon nhanh ----

pub fn toggle_board(app: &AppHandle) -> Result<()> {
    let board = window(app, "board")?;
    if board.is_visible()? && board.is_focused()? {
        hide_board(app);
        return Ok(());
    }
    remember_window(app);
    let (monitor, cursor) = cursor_monitor(app)?;
    let (scale, area) = (monitor.scale_factor(), *monitor.work_area());
    let (width, height) = (BOARD.0 * scale, BOARD.1 * scale);
    let gap = 8.0 * scale;
    // Nam canh con tro, tron trong vung lam viec.
    let fit = |at: f64, start: i32, length: u32, own: f64| {
        let (low, high) = (start as f64 + gap, start as f64 + length as f64 - own - gap);
        at.min(high).max(low)
    };
    let x = fit(cursor.x + gap, area.position.x, area.size.width, width);
    let y = fit(cursor.y + gap, area.position.y, area.size.height, height);
    board.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32))?;
    board.set_size(LogicalSize::new(BOARD.0, BOARD.1))?;
    app.emit_to("board", "opened", ())?;
    board.show()?;
    Ok(board.set_focus()?)
}

pub fn hide_board(app: &AppHandle) {
    if let Ok(board) = window(app, "board") {
        drop(board.hide());
    }
}

/// Clipboard da co noi dung; dua app cu len roi dan ho.
pub fn paste_and_hide(app: &AppHandle) {
    let target = state(app).previous_window.load(Ordering::Relaxed);
    let app = app.clone();
    std::thread::spawn(move || {
        win::paste_into(target);
        hide_board(&app);
    });
}

// ---- Phim tat ----

pub fn register_hotkeys(app: &AppHandle) {
    let settings = state(app).settings();
    drop(app.global_shortcut().unregister_all());
    let actions: [(&'static str, String, fn(&AppHandle) -> Result<()>); 3] = [
        ("hotkey_region", settings.hotkey_region, |a| start_capture(a, false)),
        ("hotkey_screen", settings.hotkey_screen, |a| start_capture(a, true)),
        ("hotkey_board", settings.hotkey_board, toggle_board),
    ];
    let mut errors = std::collections::BTreeMap::new();
    for (name, keys, action) in actions {
        if keys.is_empty() {
            continue;
        }
        let result = app.global_shortcut().on_shortcut(keys.as_str(), move |app, _, event| {
            if event.state() == ShortcutState::Pressed {
                report(app, action(app));
            }
        });
        if let Err(error) = result {
            eprintln!("phim tat {keys}: {error}");
            errors.insert(name, "Phím này đang bị Windows hoặc ứng dụng khác dùng".to_owned());
        }
    }
    *lock(&state(app).hotkey_errors) = errors;
    update_tray(app);
}

/// Loi dang ky cong voi truong hop Windows giu phim PrtSc; xem lai moi lan hoi vi nguoi dung co the vua tat.
pub fn hotkey_problems(state: &App) -> std::collections::BTreeMap<&'static str, String> {
    let settings = state.settings();
    let mut problems = lock(&state.hotkey_errors).clone();
    for (name, keys) in [
        ("hotkey_region", &settings.hotkey_region),
        ("hotkey_screen", &settings.hotkey_screen),
        ("hotkey_board", &settings.hotkey_board),
    ] {
        if keys == "PrintScreen" && win::print_screen_taken() {
            problems.insert(name, "Windows đang dành phím này cho Snipping Tool".to_owned());
        }
    }
    problems
}

/// Loi tu phim tat hay khay khong co cho hien ngay, nen dua len chu thich o khay.
fn report(app: &AppHandle, result: Result<()>) {
    if let Err(error) = result {
        eprintln!("{error:#}");
        if let Some(tray) = app.tray_by_id(TRAY) {
            drop(tray.set_tooltip(Some(format!("SnapBoard: {error}"))));
        }
    }
}

// ---- Khay he thong ----

pub fn create_tray(app: &AppHandle) -> Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let line = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[
            &item("region", "Chụp vùng")?,
            &item("screen", "Chụp cả màn hình")?,
            &item("board", "Mở SnapBoard")?,
            &line()?,
            &item("settings", "Cài đặt")?,
            &line()?,
            &item("quit", "Thoát")?,
        ],
    )?;
    TrayIconBuilder::with_id(TRAY)
        .icon(app.default_window_icon().context("thiếu icon")?.clone())
        .tooltip("SnapBoard")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let action = event.id().0.clone();
            if action == "quit" {
                app.exit(0);
            }
            let app = app.clone();
            std::thread::spawn(move || {
                // Cho menu khay dong han roi moi chup, khong thi menu dinh vao anh.
                std::thread::sleep(Duration::from_millis(250));
                let result = match action.as_str() {
                    "region" => start_capture(&app, false),
                    "screen" => start_capture(&app, true),
                    "settings" => open_settings(&app),
                    _ => toggle_board(&app),
                };
                report(&app, result);
            });
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                report(tray.app_handle(), toggle_board(tray.app_handle()));
            }
        })
        .build(app)?;
    Ok(())
}

fn update_tray(app: &AppHandle) {
    let state = state(app);
    let sync = lock(&state.sync_status).clone();
    let text = if !hotkey_problems(&state).is_empty() {
        "SnapBoard: có phím tắt chưa dùng được, mở Cài đặt để đổi".to_owned()
    } else if sync.state == "error" {
        format!("SnapBoard: chưa đồng bộ. {}", sync.message)
    } else {
        "SnapBoard".to_owned()
    };
    if let Some(tray) = app.tray_by_id(TRAY) {
        drop(tray.set_tooltip(Some(text)));
    }
}

// ---- Luong nen ----

pub fn run_clipboard(app: AppHandle, changes: Receiver<()>) {
    std::thread::spawn(move || {
        while changes.recv().is_ok() {
            // Mot lan copy co the bao nhieu lan; gop lai va cho app nguon dat du dinh dang.
            std::thread::sleep(Duration::from_millis(60));
            while changes.try_recv().is_ok() {}
            match state(&app).collect_clipboard() {
                Ok(true) => drop(app.emit_to("board", "changed", "clips")),
                Ok(false) => {}
                Err(error) => eprintln!("clipboard: {error:#}"),
            }
        }
    });
}

pub fn run_sync(app: AppHandle, requests: Receiver<()>) {
    std::thread::spawn(move || {
        loop {
            sync_once(&app);
            if let Err(error) = state(&app).tidy() {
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
    });
}

fn sync_once(app: &AppHandle) {
    let state = state(app);
    if !state.settings().sync_enabled {
        return set_sync(app, "off", String::new());
    }
    let Some(remote) = state.sync_dir() else {
        return set_sync(app, "error", "Không thấy Google Drive. Mở Google Drive rồi SnapBoard tự đồng bộ tiếp.".into());
    };
    if lock(&state.sync_status).state != "ok" {
        set_sync(app, "syncing", String::new());
    }
    match pull_and_push(app, &state, &remote) {
        Ok(()) => set_sync(app, "ok", String::new()),
        Err(error) => set_sync(app, "error", format!("{error:#}")),
    }
}

fn pull_and_push(app: &AppHandle, state: &App, remote: &std::path::Path) -> Result<()> {
    let settings = state.settings();
    let outcome = sync::run(&sync::SyncInput {
        store: &state.store,
        remote,
        image_dir: &settings.image_dir,
        device: &state.device,
        device_name: &std::env::var("COMPUTERNAME").unwrap_or_default(),
        settings: settings.shared(),
        editing: &|id| lock(&state.editing).as_deref() == Some(id),
    })?;
    for path in outcome.removed.iter().filter(|p| p.exists()) {
        trash::delete(path)?;
    }
    for id in &outcome.replaced {
        state.forget_original(id);
    }
    if let Some(shared) = outcome.settings {
        let mut settings = state.settings();
        settings.adopt(&shared);
        state.save_settings(settings)?;
        register_hotkeys(app);
        app.emit_to("settings", "changed", "settings")?;
    }
    if outcome.changed {
        app.emit_to("board", "changed", "all")?;
    }
    Ok(())
}

fn set_sync(app: &AppHandle, state_name: &'static str, message: String) {
    let status = SyncStatus { state: state_name, message, at: now_ms() };
    *lock(&state(app).sync_status) = status.clone();
    drop(app.emit("sync", status));
    update_tray(app);
}

// ---- Khoi dong cung Windows ----

pub fn apply_autostart(app: &AppHandle) -> Result<()> {
    let state = state(app);
    if state.sandbox {
        return Ok(());
    }
    let run = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?
        .0;
    if state.settings().autostart {
        run.set_value("SnapBoard", &format!("\"{}\" --nen", std::env::current_exe()?.display()))?;
    } else if let Err(error) = run.delete_value("SnapBoard")
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(error.into());
    }
    Ok(())
}
