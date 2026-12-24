#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod shell;
mod state;
mod win;

use state::App;
use std::sync::{Arc, mpsc};
use tauri::Manager;
use tauri::http::Response;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Err(error) = shell::toggle_board(app) {
                eprintln!("{error:#}");
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("snap", |context, request, responder| {
            let app = context.app_handle().clone();
            std::thread::spawn(move || {
                // Khung hinh 4K nang 33 MB: khong de trinh duyet giu lai trong bo dem.
                let keep = if request.uri().path().starts_with("/thumb/") { "max-age=60" } else { "no-store" };
                let reply = Response::builder()
                    .header("Access-Control-Allow-Origin", "*")
                    .header("Cache-Control", keep);
                let reply = match shell::state(&app).picture(request.uri().path()) {
                    Ok((mime, bytes)) => reply.header("Content-Type", mime).body(bytes),
                    Err(error) => reply.status(404).body(error.to_string().into_bytes()),
                };
                responder.respond(reply.expect("phan hoi anh"));
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::capture_ready,
            commands::begin_shot,
            commands::recrop_shot,
            commands::save_shot,
            commands::close_capture,
            commands::edit_shot,
            commands::list_clips,
            commands::list_snippets,
            commands::list_shots,
            commands::copy_item,
            commands::paste_item,
            commands::delete_item,
            commands::restore_item,
            commands::clip_text,
            commands::save_snippet,
            commands::reveal_shot,
            commands::hide_board,
            commands::keep_board,
            commands::open_settings,
            commands::get_settings,
            commands::set_settings,
            commands::pause_hotkeys,
            commands::sync_now,
            commands::clear_history,
            commands::open_keyboard_settings,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let (sync_signal, sync_requests) = mpsc::channel();
            let (clip_signal, clip_changes) = mpsc::channel();
            let (state, first_run) =
                App::open(app.path().picture_dir()?, app.path().local_data_dir()?, sync_signal)?;
            app.manage(Arc::new(state));
            shell::create_windows(&handle)?;
            shell::create_tray(&handle)?;
            shell::register_hotkeys(&handle);
            shell::apply_autostart(&handle)?;
            win::watch_clipboard(clip_signal);
            shell::run_clipboard(handle.clone(), clip_changes);
            shell::run_sync(handle.clone(), sync_requests);
            // Khoi dong cung Windows thi nam yen o khay; tu mo tay thi cho thay app dang chay.
            if first_run {
                shell::open_settings(&handle)?;
            } else if !std::env::args().any(|a| a == "--nen") {
                shell::toggle_board(&handle)?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("khong khoi tao duoc SnapBoard")
        .run(|_, event| {
            // Dong cua so Cai dat khong duoc tat ca app dang nam o khay.
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = event {
                api.prevent_exit();
            }
        });
}
