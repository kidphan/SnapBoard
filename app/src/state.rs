//! Trang thai chung va nghiep vu: nap clipboard, luu anh chup, dan. Khong ve giao dien o day.

use crate::win::{self, Copied};
use anyhow::{Context, Result};
use serde::Serialize;
use snapboard_core::picture::{self, Frame, Rect};
use snapboard_core::settings::{Settings, write_atomic};
use snapboard_core::store::{ClipKind, NewClip, Shot, Store, new_id, now_ms};
use snapboard_core::text::hash;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard};

/// Thu muc du lieu rieng, tach khoi du lieu that; dung khi kiem thu.
const HOME_VAR: &str = "SNAPBOARD_HOME";
const THUMB: u32 = 420;

#[derive(Debug, Clone, Serialize)]
pub struct SyncStatus {
    /// "off", "syncing", "ok", "error"
    pub state: &'static str,
    pub message: String,
    pub at: i64,
}

pub struct App {
    pub store: Store,
    pub home: PathBuf,
    pub device: String,
    /// Dang chay voi du lieu thu: khong tu dung vao Google Drive hay khoi dong cung Windows.
    pub sandbox: bool,
    pub frame: Mutex<Option<Frame>>,
    pub frame_no: AtomicU64,
    pub editing: Mutex<Option<String>>,
    pub previous_window: AtomicIsize,
    /// Dang dien form trong bang: bam ra ngoai thi khong dong.
    pub keep_board: AtomicBool,
    pub sync_status: Mutex<SyncStatus>,
    pub hotkey_errors: Mutex<BTreeMap<&'static str, String>>,
    settings: Mutex<Settings>,
    sync_signal: Sender<()>,
}

pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl App {
    /// Tra ve kem co bao day la lan chay dau.
    pub fn open(pictures: PathBuf, local_data: PathBuf, sync_signal: Sender<()>) -> Result<(Self, bool)> {
        let custom = std::env::var_os(HOME_VAR).map(PathBuf::from);
        let sandbox = custom.is_some();
        let home = custom.unwrap_or_else(|| local_data.join("SnapBoard"));
        for dir in ["clip_anh", "goc", "thumb"] {
            std::fs::create_dir_all(home.join(dir)).with_context(|| format!("tạo {}", home.display()))?;
        }
        let device_file = home.join("ma_may.txt");
        let device = match std::fs::read_to_string(&device_file) {
            Ok(id) if !id.trim().is_empty() => id.trim().to_owned(),
            _ => {
                let id = new_id();
                write_atomic(&device_file, id.as_bytes())?;
                id
            }
        };
        let saved = Settings::load(&home.join("cai_dat.json")).context("đọc cai_dat.json")?;
        let first_run = saved.is_none();
        let settings = saved.unwrap_or_else(|| Settings {
            image_dir: if sandbox { home.join("anh") } else { pictures.join("SnapBoard") },
            ..Settings::default()
        });
        settings.save(&home.join("cai_dat.json"))?;
        let app = Self {
            store: Store::open(&home.join("kho.db"))?,
            home,
            device,
            sandbox,
            frame: Mutex::default(),
            frame_no: AtomicU64::new(0),
            editing: Mutex::default(),
            previous_window: AtomicIsize::new(0),
            keep_board: AtomicBool::new(false),
            sync_status: Mutex::new(SyncStatus { state: "off", message: String::new(), at: 0 }),
            hotkey_errors: Mutex::default(),
            settings: Mutex::new(settings),
            sync_signal,
        };
        Ok((app, first_run))
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    pub fn save_settings(&self, settings: Settings) -> Result<()> {
        settings.save(&self.home.join("cai_dat.json"))?;
        *lock(&self.settings) = settings;
        Ok(())
    }

    /// Doi noi luu: chep het anh sang truoc, luu cai dat, roi moi xoa ban cu. Hong giua chung thi khong mat gi.
    pub fn move_images(&self, settings: Settings) -> Result<()> {
        let (from, to) = (self.settings().image_dir, settings.image_dir.clone());
        std::fs::create_dir_all(&to).context("Không tạo được thư mục ảnh ở đó")?;
        let mut moved = Vec::new();
        for shot in self.store.all_shots()? {
            let (old, new) = (from.join(&shot.file), to.join(&shot.file));
            if shot.deleted_at.is_some() || !old.exists() || new.exists() {
                continue;
            }
            std::fs::create_dir_all(new.parent().context("đường dẫn ảnh không hợp lệ")?)?;
            std::fs::copy(&old, &new).context("Không chép được ảnh cũ sang thư mục mới")?;
            moved.push(old);
        }
        self.save_settings(settings)?;
        for old in moved {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    }

    /// Thu muc SnapBoard tren Drive; None khi khong tim thay Google Drive.
    pub fn sync_dir(&self) -> Option<PathBuf> {
        let chosen = self.settings().sync_dir;
        chosen.or_else(|| if self.sandbox { None } else { win::google_drive() }).map(|d| d.join("SnapBoard"))
    }

    pub fn request_sync(&self) {
        let _ = self.sync_signal.send(());
    }

    // ---- Clipboard ----

    /// Doc clipboard vao lich su. Tra ve true neu co muc moi.
    pub fn collect_clipboard(&self) -> Result<bool> {
        let settings = self.settings();
        if !settings.watch_clipboard {
            return Ok(false);
        }
        let exe = win::clipboard_source();
        if settings.ignored_apps.iter().any(|a| same_app(a, &exe)) {
            return Ok(false);
        }
        let source = exe.strip_suffix(".exe").or(exe.strip_suffix(".EXE")).unwrap_or(&exe).to_owned();
        let blank = NewClip {
            kind: ClipKind::Text,
            text: String::new(),
            html: None,
            rtf: None,
            image_file: None,
            width: 0,
            height: 0,
            hash: String::new(),
            source,
        };
        let clip = match win::read_clipboard()? {
            None => return Ok(false),
            Some(Copied::Text { text, html, rtf }) => {
                NewClip { hash: hash(text.as_bytes()), text, html, rtf, ..blank }
            }
            Some(Copied::Files(files)) => {
                let text = files.join("\n");
                NewClip { kind: ClipKind::Files, hash: hash(format!("files\n{text}").as_bytes()), text, ..blank }
            }
            Some(Copied::Png(png)) => self.image_clip(png, blank)?,
            Some(Copied::Dib(dib)) => self.image_clip(picture::dib_to_png(&dib)?, blank)?,
        };
        self.store.add_clip(&clip, now_ms())?;
        self.tidy()?;
        Ok(true)
    }

    fn image_clip(&self, png: Vec<u8>, blank: NewClip) -> Result<NewClip> {
        let (width, height) = picture::png_size(&png)?;
        let hash = hash(&png);
        let name = format!("{}.png", &hash[..24]);
        let path = self.home.join("clip_anh").join(&name);
        if !path.exists() {
            write_atomic(&path, &png)?;
        }
        Ok(NewClip { kind: ClipKind::Image, image_file: Some(name), width, height, hash, ..blank })
    }

    /// Don lich su qua gioi han va muc da xoa het han hoan tac.
    pub fn tidy(&self) -> Result<()> {
        let files = self.store.trim_clips(self.settings().clip_limit, now_ms())?;
        self.remove_clip_images(&files);
        Ok(())
    }

    pub fn remove_clip_images(&self, files: &[String]) {
        for name in files {
            for dir in ["clip_anh", "thumb"] {
                drop(std::fs::remove_file(self.home.join(dir).join(name)));
            }
        }
    }

    pub fn put_clip_on_clipboard(&self, id: &str, plain: bool) -> Result<()> {
        let clip = self.store.clip_content(id)?;
        match (clip.kind, clip.image_file) {
            (ClipKind::Image, Some(name)) => win::write_png(&std::fs::read(self.home.join("clip_anh").join(name))?)?,
            (ClipKind::Files, _) if !plain => {
                win::write_files(&clip.text.lines().map(str::to_owned).collect::<Vec<_>>())?
            }
            _ if plain => win::write_text(&clip.text, None, None)?,
            _ => win::write_text(&clip.text, clip.html.as_deref(), clip.rtf.as_deref())?,
        }
        self.store.touch_clip(id, now_ms())
    }

    // ---- Anh chup ----

    /// Luu ngay luc tha chuot, truoc khi nguoi dung kip ve gi.
    pub fn begin_shot(&self, rect: Rect) -> Result<Shot> {
        let png = self.crop_frame(rect)?;
        let (id, now) = (new_id(), chrono::Local::now());
        let shot = Shot {
            file: format!("{}/SnapBoard_{}_{}.png", now.format("%Y-%m"), now.format("%Y%m%d_%H%M%S"), &id[..4]),
            id,
            width: rect.width,
            height: rect.height,
            created_at: now.timestamp_millis(),
            updated_at: now.timestamp_millis(),
            deleted_at: None,
        };
        // Danh dau dang sua TRUOC khi vao kho, de dong bo khong kip dua ban chua che mo len Drive.
        *lock(&self.editing) = Some(shot.id.clone());
        write_atomic(&self.original_path(&shot.id), &png)?;
        write_atomic(&self.image_path(&shot), &png)?;
        self.store.put_shot(&shot, 0)?;
        Ok(shot)
    }

    pub fn recrop_shot(&self, id: &str, rect: Rect) -> Result<()> {
        write_atomic(&self.original_path(id), &self.crop_frame(rect)?)
    }

    fn crop_frame(&self, rect: Rect) -> Result<Vec<u8>> {
        lock(&self.frame).as_ref().context("Ảnh chụp đã đóng")?.crop_png(rect)
    }

    pub fn save_shot(&self, id: &str, marks: &str, png: &[u8]) -> Result<Shot> {
        let (width, height) = picture::png_size(png)?;
        let shot = self.find_shot(id)?;
        write_atomic(&self.image_path(&shot), png)?;
        self.forget_thumb(id);
        self.store.update_shot(id, width, height, marks, now_ms().max(shot.updated_at + 1))?;
        self.find_shot(id)
    }

    pub fn find_shot(&self, id: &str) -> Result<Shot> {
        self.store.shot(id)?.filter(|s| s.deleted_at.is_none()).context("Ảnh này đã bị xoá")
    }

    pub fn image_path(&self, shot: &Shot) -> PathBuf {
        self.settings().image_dir.join(Path::new(&shot.file))
    }

    pub fn original_path(&self, id: &str) -> PathBuf {
        self.home.join("goc").join(format!("{id}.png"))
    }

    /// Anh tu may khac khong co ban goc: lay chinh anh da ghi chu lam nen de ve tiep.
    pub fn ensure_original(&self, shot: &Shot) -> Result<()> {
        let original = self.original_path(&shot.id);
        if !original.exists() {
            let final_image = std::fs::read(self.image_path(shot)).context("Không thấy file ảnh trong thư mục lưu")?;
            write_atomic(&original, &final_image)?;
        }
        Ok(())
    }

    pub fn delete_shot(&self, id: &str) -> Result<()> {
        let shot = self.find_shot(id)?;
        let path = self.image_path(&shot);
        if path.exists() {
            trash::delete(&path).context("Không đưa được ảnh vào Thùng rác")?;
        }
        self.store.delete_shot(id, now_ms().max(shot.updated_at + 1))?;
        self.forget_original(id);
        Ok(())
    }

    pub fn forget_original(&self, id: &str) {
        drop(std::fs::remove_file(self.original_path(id)));
        self.forget_thumb(id);
    }

    fn forget_thumb(&self, id: &str) {
        drop(std::fs::remove_file(self.home.join("thumb").join(format!("{id}.png"))));
    }

    // ---- Anh cho giao dien ----

    /// Duong dan dang "/loai/ma": frame, shot, goc, thumb, clip.
    pub fn picture(&self, path: &str) -> Result<(&'static str, Vec<u8>)> {
        let (kind, id) = path.trim_matches('/').split_once('/').context("thieu ma anh")?;
        let bytes = match kind {
            "frame" => {
                return Ok(("image/bmp", lock(&self.frame).as_ref().context("het anh chup")?.to_bmp()));
            }
            "goc" => std::fs::read(self.original_path(&self.find_shot(id)?.id))?,
            "thumb" => {
                let shot = self.find_shot(id)?;
                self.cached_thumb(&format!("{}.png", shot.id), &self.image_path(&shot))?
            }
            "clip" => {
                let name = self.store.clip_content(id)?.image_file.context("muc nay khong phai anh")?;
                self.cached_thumb(&name, &self.home.join("clip_anh").join(&name))?
            }
            _ => anyhow::bail!("khong co loai anh {kind}"),
        };
        Ok(("image/png", bytes))
    }

    fn cached_thumb(&self, name: &str, source: &Path) -> Result<Vec<u8>> {
        let cached = self.home.join("thumb").join(name);
        if let Ok(bytes) = std::fs::read(&cached) {
            return Ok(bytes);
        }
        let bytes = picture::thumbnail(&std::fs::read(source)?, THUMB)?;
        write_atomic(&cached, &bytes)?;
        Ok(bytes)
    }
}

/// "1Password", "1password.exe" deu khop voi "1Password.exe".
fn same_app(rule: &str, exe: &str) -> bool {
    let plain = |s: &str| {
        let s = s.trim().to_lowercase();
        s.strip_suffix(".exe").map(str::to_owned).unwrap_or(s)
    };
    let rule = plain(rule);
    !rule.is_empty() && rule == plain(exe)
}

#[cfg(test)]
mod tests {
    use super::same_app;

    #[test]
    fn ten_app_bo_qua_khop_khong_can_exe() {
        assert!(same_app(" 1password ", "1Password.exe"));
        assert!(same_app("KeePass.exe", "keepass.EXE"));
        assert!(!same_app("", ""));
        assert!(!same_app("chrome", "chromium.exe"));
    }
}
