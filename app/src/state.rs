//! Trang thai chung va nghiep vu: nap clipboard, luu anh chup, dan. Khong ve giao dien o day.

use crate::marks::{Mark, write_marked};
use crate::win::{self, Copied};
use anyhow::{Context, Result, ensure};
use snapboard_core::picture::{self, PngSource, Rect, Small};
use snapboard_core::settings::{Settings, write_atomic, write_atomic_with};
use snapboard_core::store::{ClipKind, NewClip, Shot, Snippet, Store, new_id, now_ms};
use snapboard_core::text::{hash, title_from};
use snapboard_core::tiles::TileFrame;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard};

/// Thu muc du lieu rieng, tach khoi du lieu that; dung khi kiem thu.
const HOME_VAR: &str = "SNAPBOARD_HOME";
const THUMB: u32 = 420;

/// Ba danh sach trong bang chon nhanh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Clips,
    Snippets,
    Shots,
}

#[derive(Debug, Clone)]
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
    pub editing: Mutex<Option<String>>,
    pub sync_status: Mutex<SyncStatus>,
    pub hotkey_errors: Mutex<BTreeMap<&'static str, String>>,
    settings: Mutex<Settings>,
    sync_signal: Sender<()>,
}

pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl App {
    pub fn home(local_data: &Path) -> PathBuf {
        std::env::var_os(HOME_VAR).map_or_else(|| local_data.join("SnapBoard"), PathBuf::from)
    }

    /// Tra ve kem co bao day la lan chay dau.
    pub fn open(home: PathBuf, pictures: PathBuf, sync_signal: Sender<()>) -> Result<(Self, bool)> {
        let sandbox = std::env::var_os(HOME_VAR).is_some();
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
            editing: Mutex::default(),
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

    pub fn settings_hotkeys(&self) -> [(&'static str, String); 3] {
        let s = self.settings();
        [("hotkey_region", s.hotkey_region), ("hotkey_screen", s.hotkey_screen), ("hotkey_board", s.hotkey_board)]
    }

    /// Loi dang ky cong voi truong hop Windows giu phim PrtSc; xem lai moi lan hoi vi nguoi dung co the vua tat.
    pub fn hotkey_problems(&self) -> BTreeMap<&'static str, String> {
        let mut problems = lock(&self.hotkey_errors).clone();
        for (name, keys) in self.settings_hotkeys() {
            if keys == "PrintScreen" && win::print_screen_taken() {
                problems.insert(name, "Windows đang dành phím này cho Snipping Tool".to_owned());
            }
        }
        problems
    }

    pub fn apply_autostart(&self) -> Result<()> {
        if self.sandbox {
            return Ok(());
        }
        let run = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?
            .0;
        if self.settings().autostart {
            run.set_value("SnapBoard", &format!("\"{}\" --nen", std::env::current_exe()?.display()))?;
        } else if let Err(error) = run.delete_value("SnapBoard")
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error.into());
        }
        Ok(())
    }

    // ---- Viec lam voi mot dong trong danh sach ----

    pub fn copy_item(&self, list: List, id: &str, plain: bool) -> Result<()> {
        match list {
            List::Clips => self.put_clip_on_clipboard(id, plain),
            List::Snippets => {
                win::write_text(&self.store.snippet(id)?.context("Cụm này đã bị xoá")?.content, None, None)
            }
            List::Shots => self.copy_shot(id),
        }
    }

    pub fn delete_item(&self, list: List, id: &str) -> Result<()> {
        match list {
            List::Clips => return self.store.set_clip_deleted(id, Some(now_ms())),
            List::Snippets => self.mark_snippet(id, true)?,
            List::Shots => self.delete_shot(id)?,
        }
        self.request_sync();
        Ok(())
    }

    /// Anh chup da vao Thung rac nen khong khoi phuc o day.
    pub fn restore_item(&self, list: List, id: &str) -> Result<()> {
        if list == List::Clips {
            return self.store.set_clip_deleted(id, None);
        }
        self.mark_snippet(id, false)?;
        self.request_sync();
        Ok(())
    }

    fn mark_snippet(&self, id: &str, deleted: bool) -> Result<()> {
        let mut snippet = self.store.snippet(id)?.context("Không tìm thấy cụm này")?;
        snippet.updated_at = now_ms().max(snippet.updated_at + 1);
        snippet.deleted_at = deleted.then_some(snippet.updated_at);
        self.store.put_snippet(&snippet)
    }

    pub fn save_snippet(&self, id: Option<String>, title: &str, group: &str, content: &str) -> Result<String> {
        ensure!(!content.trim().is_empty(), "Nội dung đang trống");
        let old = id.as_deref().map(|id| self.store.snippet(id)).transpose()?.flatten();
        let title = title.trim();
        let snippet = Snippet {
            id: id.unwrap_or_else(new_id),
            title: if title.is_empty() { title_from(content) } else { title.to_owned() },
            group: group.trim().to_owned(),
            content: content.to_owned(),
            updated_at: old.map_or(0, |s| s.updated_at + 1).max(now_ms()),
            deleted_at: None,
        };
        self.store.put_snippet(&snippet)?;
        self.request_sync();
        Ok(snippet.id)
    }

    pub fn clear_history(&self) -> Result<()> {
        let files = self.store.clear_clips()?;
        self.remove_clip_images(&files);
        Ok(())
    }

    pub fn reveal_shot(&self, id: &str) -> Result<()> {
        use std::os::windows::process::CommandExt;
        let path = self.image_path(&self.find_shot(id)?);
        // Explorer can dau nhay bao dung phan duong dan, khong bao ca tham so.
        let path = path.to_string_lossy().replace('/', "\\");
        std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn()?;
        Ok(())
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
            Some(Copied::Png(png)) => self.image_clip(&png, blank)?,
            Some(Copied::Picture(frame)) => {
                let mut png = Vec::new();
                let all = Rect { x: 0, y: 0, width: frame.width, height: frame.height };
                picture::write_frame(&mut png, &frame, all)?;
                self.image_clip(&png, blank)?
            }
        };
        self.store.add_clip(&clip, now_ms())?;
        self.tidy()?;
        Ok(true)
    }

    fn image_clip(&self, png: &[u8], blank: NewClip) -> Result<NewClip> {
        let (width, height) = picture::png_size(png)?;
        let hash = hash(png);
        let name = format!("{}.png", &hash[..24]);
        let path = self.home.join("clip_anh").join(&name);
        if !path.exists() {
            write_atomic(&path, png)?;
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
            (ClipKind::Image, Some(name)) => win::write_png(&self.home.join("clip_anh").join(name))?,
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
    pub fn begin_shot(&self, frame: &TileFrame, rect: Rect) -> Result<Shot> {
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
        self.recrop_shot(&shot.id, frame, rect)?;
        self.copy_file(&self.original_path(&shot.id), &self.image_path(&shot))?;
        self.store.put_shot(&shot, 0)?;
        Ok(shot)
    }

    pub fn recrop_shot(&self, id: &str, frame: &TileFrame, rect: Rect) -> Result<()> {
        write_atomic_with(&self.original_path(id), |file| picture::write_frame(file, frame, rect))
    }

    fn copy_file(&self, from: &Path, to: &Path) -> Result<()> {
        let mut source = File::open(from).context("Không thấy file ảnh trong thư mục lưu")?;
        write_atomic_with(to, |file| {
            std::io::copy(&mut source, file)?;
            Ok(())
        })
    }

    /// `marks` tinh theo toa do cua khung; luu vao kho thi doi ve toa do cua anh da cat.
    pub fn save_shot(&self, id: &str, frame: &TileFrame, crop: Rect, marks: &[Mark]) -> Result<()> {
        let shot = self.find_shot(id)?;
        write_atomic_with(&self.image_path(&shot), |file| write_marked(file, frame, crop, marks))?;
        self.forget_thumb(id);
        let mut local = marks.to_vec();
        local.iter_mut().for_each(|mark| mark.shift(-(crop.x as f32), -(crop.y as f32)));
        let at = now_ms().max(shot.updated_at + 1);
        self.store.update_shot(id, crop.width, crop.height, &serde_json::to_string(&local)?, at)
    }

    pub fn copy_shot(&self, id: &str) -> Result<()> {
        win::write_png(&self.image_path(&self.find_shot(id)?))
    }

    /// Ban goc va net ve, de mo ra sua tiep.
    pub fn reopen_shot(&self, id: &str) -> Result<(Shot, TileFrame, Vec<Mark>)> {
        let shot = self.find_shot(id)?;
        let original = self.original_path(id);
        // Anh tu may khac khong co ban goc: lay chinh anh da ghi chu lam nen de ve tiep.
        if !original.exists() {
            self.copy_file(&self.image_path(&shot), &original)?;
        }
        let frame = PngSource::open(BufReader::new(File::open(original)?))?.into_frame()?;
        let marks = serde_json::from_str(&self.store.shot_marks(id)?).context("Ghi chú của ảnh này bị hỏng")?;
        Ok((shot, frame, marks))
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

    pub fn delete_shot(&self, id: &str) -> Result<()> {
        let shot = self.find_shot(id)?;
        let path = self.image_path(&shot);
        if path.exists() {
            win::recycle(&path)?;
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

    // ---- Anh nho cho danh sach ----

    /// Anh vua khit o `width` x `height`: phu kin va cat bot (muc clipboard) hoac nam gon ben trong (anh chup).
    pub fn tile(&self, source: &TileSource, width: u32, height: u32) -> Result<Small> {
        let (name, path) = match source {
            TileSource::Clip(id) => {
                let name = self.store.clip_content(id)?.image_file.context("muc nay khong phai anh")?;
                let path = self.home.join("clip_anh").join(&name);
                (name, path)
            }
            TileSource::Shot(id) => (format!("{id}.png"), self.image_path(&self.find_shot(id)?)),
        };
        let cached = self.home.join("thumb").join(name);
        if !cached.exists() {
            let small = PngSource::open(BufReader::new(File::open(path)?))?.into_small(THUMB, THUMB)?;
            write_atomic_with(&cached, |file| picture::write_small(file, &small))?;
        }
        let png = PngSource::open(BufReader::new(File::open(cached)?))?;
        if let TileSource::Shot(_) = source {
            return png.into_small(width, height);
        }
        let ratio = (width as f64 / png.width as f64).max(height as f64 / png.height as f64);
        let cover = |size: u32| (size as f64 * ratio).ceil() as u32;
        let limit = (cover(png.width), cover(png.height));
        Ok(crop_middle(png.into_small(limit.0, limit.1)?, width, height))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TileSource {
    Clip(String),
    Shot(String),
}

fn crop_middle(image: Small, width: u32, height: u32) -> Small {
    let (w, h) = (width.min(image.width), height.min(image.height));
    let (left, top) = ((image.width - w) / 2, (image.height - h) / 2);
    let rows = image.pixels.chunks_exact(image.width as usize).skip(top as usize).take(h as usize);
    let pixels = rows.flat_map(|row| &row[left as usize..(left + w) as usize]).copied().collect();
    Small { width: w, height: h, pixels }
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
    use super::*;

    #[test]
    fn ten_app_bo_qua_khop_khong_can_exe() {
        assert!(same_app(" 1password ", "1Password.exe"));
        assert!(same_app("KeePass.exe", "keepass.EXE"));
        assert!(!same_app("", ""));
        assert!(!same_app("chrome", "chromium.exe"));
    }
    #[test]
    fn cat_giua_anh_nho() {
        let image = Small { width: 4, height: 3, pixels: (0..12).collect() };
        assert_eq!(crop_middle(image.clone(), 2, 3).pixels, [1, 2, 5, 6, 9, 10]);
        assert_eq!(crop_middle(image.clone(), 4, 1).pixels, [4, 5, 6, 7]);
        assert_eq!(crop_middle(image.clone(), 9, 9), image, "anh nho hon o thi giu nguyen");
    }
}
