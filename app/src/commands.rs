//! Lenh giao dien goi vao. Chi chuyen tiep sang `state` va `shell`.

use crate::shell;
use crate::state::{App, SyncStatus, lock};
use crate::win;
use anyhow::{Context, anyhow};
use serde::{Serialize, Serializer};
use snapboard_core::picture::Rect;
use snapboard_core::settings::Settings;
use snapboard_core::store::{ClipRow, Shot, Snippet, new_id, now_ms};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, State};
use tauri_plugin_global_shortcut::GlobalShortcutExt;

/// Loi gui sang giao dien duoi dang mot cau.
pub struct Problem(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for Problem {
    fn from(error: E) -> Self {
        Self(error.into())
    }
}

impl Serialize for Problem {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        eprintln!("{:?}", self.0);
        serializer.serialize_str(&self.0.to_string())
    }
}

type Reply<T = ()> = Result<T, Problem>;
type Shared<'a> = State<'a, Arc<App>>;

// ---- Chup va ghi chu ----

#[tauri::command(async)]
pub fn capture_ready(app: AppHandle) -> Reply {
    Ok(shell::show_capture(&app)?)
}

#[tauri::command(async)]
pub fn begin_shot(state: Shared<'_>, rect: Rect) -> Reply<Shot> {
    Ok(state.begin_shot(rect)?)
}

#[tauri::command(async)]
pub fn recrop_shot(state: Shared<'_>, id: String, rect: Rect) -> Reply {
    Ok(state.recrop_shot(&id, rect)?)
}

/// Than yeu cau: 4 byte do dai net ve, net ve dang JSON, roi anh PNG.
#[tauri::command(async)]
pub fn save_shot(state: Shared<'_>, request: Request<'_>) -> Reply<Shot> {
    let InvokeBody::Raw(body) = request.body() else { return Err(anyhow!("thieu du lieu anh").into()) };
    let id = request.headers().get("x-shot").and_then(|v| v.to_str().ok()).context("thieu ma anh")?;
    let (head, rest) = body.split_first_chunk::<4>().context("du lieu anh hong")?;
    let (marks, png) = rest.split_at_checked(u32::from_le_bytes(*head) as usize).context("du lieu anh hong")?;
    Ok(state.save_shot(id, std::str::from_utf8(marks)?, png)?)
}

#[tauri::command(async)]
pub fn close_capture(app: AppHandle) -> Reply {
    Ok(shell::close_capture(&app)?)
}

#[tauri::command(async)]
pub fn edit_shot(app: AppHandle, id: String) -> Reply {
    Ok(shell::start_edit(&app, &id)?)
}

// ---- Bang chon nhanh ----

#[tauri::command(async)]
pub fn list_clips(state: Shared<'_>, query: String) -> Reply<Vec<ClipRow>> {
    Ok(state.store.list_clips(&query, 200)?)
}

#[tauri::command(async)]
pub fn list_snippets(state: Shared<'_>, query: String) -> Reply<Vec<Snippet>> {
    Ok(state.store.list_snippets(&query)?)
}

#[tauri::command(async)]
pub fn list_shots(state: Shared<'_>) -> Reply<Vec<Shot>> {
    Ok(state.store.list_shots(60)?)
}

#[tauri::command(async)]
pub fn copy_item(state: Shared<'_>, kind: String, id: String, plain: bool) -> Reply {
    copy(&state, &kind, &id, plain)
}

#[tauri::command(async)]
pub fn paste_item(app: AppHandle, state: Shared<'_>, kind: String, id: String, plain: bool) -> Reply {
    copy(&state, &kind, &id, plain)?;
    shell::paste_and_hide(&app);
    Ok(())
}

fn copy(state: &App, kind: &str, id: &str, plain: bool) -> Reply {
    match kind {
        "clips" => state.put_clip_on_clipboard(id, plain)?,
        "snippets" => {
            let snippet = state.store.snippet(id)?.context("Cụm này đã bị xoá")?;
            win::write_text(&snippet.content, None, None)?;
        }
        _ => {
            let path = state.image_path(&state.find_shot(id)?);
            win::write_png(&std::fs::read(path).context("Không thấy file ảnh trong thư mục lưu")?)?;
        }
    }
    Ok(())
}

#[tauri::command(async)]
pub fn delete_item(state: Shared<'_>, kind: String, id: String) -> Reply {
    match kind.as_str() {
        "clips" => state.store.set_clip_deleted(&id, Some(now_ms()))?,
        "snippets" => mark_snippet(&state, &id, true)?,
        _ => state.delete_shot(&id)?,
    }
    if kind != "clips" {
        state.request_sync();
    }
    Ok(())
}

#[tauri::command(async)]
pub fn restore_item(state: Shared<'_>, kind: String, id: String) -> Reply {
    if kind == "clips" {
        state.store.set_clip_deleted(&id, None)?;
    } else {
        mark_snippet(&state, &id, false)?;
        state.request_sync();
    }
    Ok(())
}

fn mark_snippet(state: &App, id: &str, deleted: bool) -> anyhow::Result<()> {
    let mut snippet = state.store.snippet(id)?.context("Không tìm thấy cụm này")?;
    snippet.updated_at = now_ms().max(snippet.updated_at + 1);
    snippet.deleted_at = deleted.then_some(snippet.updated_at);
    state.store.put_snippet(&snippet)
}

#[tauri::command(async)]
pub fn clip_text(state: Shared<'_>, id: String) -> Reply<(String, String)> {
    let text = state.store.clip_content(&id)?.text;
    Ok((snapboard_core::text::title_from(&text), text))
}

#[tauri::command(async)]
pub fn save_snippet(state: Shared<'_>, id: Option<String>, title: String, group: String, content: String) -> Reply<String> {
    if content.trim().is_empty() {
        return Err(anyhow!("Nội dung đang trống").into());
    }
    let old = id.as_deref().map(|id| state.store.snippet(id)).transpose()?.flatten();
    let title = title.trim();
    let snippet = Snippet {
        id: id.unwrap_or_else(new_id),
        title: if title.is_empty() { snapboard_core::text::title_from(&content) } else { title.to_owned() },
        group: group.trim().to_owned(),
        content,
        updated_at: old.map_or(0, |s| s.updated_at + 1).max(now_ms()),
        deleted_at: None,
    };
    state.store.put_snippet(&snippet)?;
    state.request_sync();
    Ok(snippet.id)
}

#[tauri::command(async)]
pub fn reveal_shot(state: Shared<'_>, id: String) -> Reply {
    use std::os::windows::process::CommandExt;
    let path = state.image_path(&state.find_shot(&id)?);
    // Explorer can dau nhay bao dung phan duong dan, khong bao ca tham so.
    let path = path.to_string_lossy().replace('/', "\\");
    std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn()?;
    Ok(())
}

#[tauri::command(async)]
pub fn hide_board(app: AppHandle) {
    shell::hide_board(&app);
}

#[tauri::command]
pub fn keep_board(state: Shared<'_>, keep: bool) {
    state.keep_board.store(keep, Ordering::Relaxed);
}

// ---- Cai dat ----

#[derive(Serialize)]
pub struct SettingsView {
    settings: Settings,
    hotkey_errors: BTreeMap<&'static str, String>,
    sync: SyncStatus,
    sync_dir: Option<std::path::PathBuf>,
}

#[tauri::command(async)]
pub fn open_settings(app: AppHandle) -> Reply {
    Ok(shell::open_settings(&app)?)
}

#[tauri::command(async)]
pub fn get_settings(state: Shared<'_>) -> SettingsView {
    let sync = lock(&state.sync_status).clone();
    SettingsView { settings: state.settings(), hotkey_errors: shell::hotkey_problems(&state), sync, sync_dir: state.sync_dir() }
}

#[tauri::command(async)]
pub fn set_settings(app: AppHandle, state: Shared<'_>, mut settings: Settings) -> Reply<SettingsView> {
    settings.clip_limit = settings.clip_limit.clamp(20, 5000);
    settings.updated_at = now_ms();
    let old = state.settings();
    if settings.image_dir == old.image_dir {
        state.save_settings(settings)?;
    } else {
        state.move_images(settings)?;
    }
    shell::register_hotkeys(&app);
    shell::apply_autostart(&app)?;
    state.request_sync();
    Ok(get_settings(state))
}

/// Tat phim tat trong luc nguoi dung bam to hop moi, khong thi bam PrintScreen la chup luon.
#[tauri::command(async)]
pub fn pause_hotkeys(app: AppHandle, paused: bool) -> Reply {
    if paused {
        app.global_shortcut().unregister_all()?;
    } else {
        shell::register_hotkeys(&app);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn sync_now(state: Shared<'_>) {
    state.request_sync();
}

#[tauri::command(async)]
pub fn clear_history(app: AppHandle, state: Shared<'_>) -> Reply {
    use tauri::Emitter;
    let files = state.store.clear_clips()?;
    state.remove_clip_images(&files);
    app.emit_to("board", "changed", "clips")?;
    Ok(())
}

/// Mo dung trang Windows co muc "Use the Print screen key to open screen capture".
#[tauri::command(async)]
pub fn open_keyboard_settings() -> Reply {
    std::process::Command::new("explorer.exe").arg("ms-settings:easeofaccess-keyboard").spawn()?;
    Ok(())
}
