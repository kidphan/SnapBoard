//! Cai dat cua mot may, luu thanh JSON canh kho du lieu.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hotkey_region: String,
    pub hotkey_screen: String,
    pub hotkey_board: String,
    pub image_dir: PathBuf,
    pub watch_clipboard: bool,
    pub clip_limit: u32,
    pub ignored_apps: Vec<String>,
    pub sync_enabled: bool,
    /// Trong = tu tim o Google Drive.
    pub sync_dir: Option<PathBuf>,
    pub autostart: bool,
    /// 0 = nguoi dung chua doi gi; khi do lan dong bo dau lay lai cai dat da sao luu.
    pub updated_at: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey_region: "PrintScreen".into(),
            hotkey_screen: "Ctrl+PrintScreen".into(),
            hotkey_board: "Ctrl+Backquote".into(),
            image_dir: PathBuf::new(),
            watch_clipboard: true,
            clip_limit: 500,
            ignored_apps: Vec::new(),
            sync_enabled: true,
            sync_dir: None,
            autostart: true,
            updated_at: 0,
        }
    }
}

/// Phan cai dat mang sang may khac duoc. Duong dan va khoi dong cung Windows la chuyen rieng tung may.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedSettings {
    pub hotkey_region: String,
    pub hotkey_screen: String,
    pub hotkey_board: String,
    pub clip_limit: u32,
    pub ignored_apps: Vec<String>,
    pub updated_at: i64,
}

impl Settings {
    /// None: chua co file, tuc la lan chay dau.
    pub fn load(path: &Path) -> Result<Option<Self>> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, &serde_json::to_vec_pretty(self)?)
    }

    pub fn shared(&self) -> SharedSettings {
        SharedSettings {
            hotkey_region: self.hotkey_region.clone(),
            hotkey_screen: self.hotkey_screen.clone(),
            hotkey_board: self.hotkey_board.clone(),
            clip_limit: self.clip_limit,
            ignored_apps: self.ignored_apps.clone(),
            updated_at: self.updated_at,
        }
    }

    pub fn adopt(&mut self, from: &SharedSettings) {
        self.hotkey_region = from.hotkey_region.clone();
        self.hotkey_screen = from.hotkey_screen.clone();
        self.hotkey_board = from.hotkey_board.clone();
        self.clip_limit = from.clip_limit;
        self.ignored_apps = from.ignored_apps.clone();
        self.updated_at = from.updated_at;
    }
}

/// Ghi ra file tam roi doi ten, de mat dien hay Drive doc giua chung khong thay file do dang.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_with(path, |file| Ok(std::io::Write::write_all(file, bytes)?))
}

pub fn write_atomic_with(path: &Path, write: impl FnOnce(&mut BufWriter<File>) -> Result<()>) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    let temp = path.with_file_name(name);
    let mut file = BufWriter::new(File::create(&temp)?);
    if let Err(error) = write(&mut file).and_then(|()| Ok(std::io::Write::flush(&mut file)?)) {
        drop(file);
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    drop(file);
    std::fs::rename(&temp, path)?;
    Ok(())
}
