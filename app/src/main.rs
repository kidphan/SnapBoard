#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod board;
mod canvas;
mod capture;
mod keys;
mod marks;
mod settings_window;
mod shell;
mod state;
mod ui;
mod when;
mod win;

fn main() {
    if let Some(result) = win::run_helper() {
        if let Err(error) = result {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(error) = shell::run() {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
        let text = windows::core::HSTRING::from(format!("Không mở được SnapBoard.\n\n{error:#}"));
        unsafe { MessageBoxW(None, &text, windows::core::w!("SnapBoard"), MB_ICONERROR) };
        std::process::exit(1);
    }
}
