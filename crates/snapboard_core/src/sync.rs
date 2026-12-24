//! Dong bo qua mot thu muc chung (thu muc Google Drive tren may).
//!
//! Moi may chi ghi file `thiet_bi/<ma may>.json` cua chinh no, nen hai may khong bao gio ghi de len nhau.
//! Gop theo ban sua sau cung; xoa cung la mot ban sua (co `deleted_at`).
//! KHONG dua len Drive: lich su clipboard, anh goc truoc khi che mo, va net ve con sua duoc.

use crate::settings::{SharedSettings, write_atomic};
use crate::store::{Shot, Snippet, Store};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceFile {
    pub version: u32,
    pub device: String,
    pub name: String,
    pub settings: SharedSettings,
    pub snippets: Vec<Snippet>,
    pub shots: Vec<Shot>,
}

pub struct SyncInput<'a> {
    pub store: &'a Store,
    /// Thu muc SnapBoard tren Drive.
    pub remote: &'a Path,
    pub image_dir: &'a Path,
    pub device: &'a str,
    pub device_name: &'a str,
    pub settings: SharedSettings,
    /// Anh dang mo de ghi chu: chua che mo xong thi chua duoc dua len Drive.
    /// Hoi lai cho tung anh, vi nguoi dung co the chup them khi dang dong bo do.
    pub editing: &'a dyn Fn(&str) -> bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct SyncOutcome {
    pub changed: bool,
    /// Cai dat sao luu moi nhat tu may khac, chi tra ve khi may nay chua doi cai dat lan nao.
    pub settings: Option<SharedSettings>,
    /// Anh bi xoa hoac thay tu may khac: ben goi dua file vao Thung rac.
    pub removed: Vec<PathBuf>,
    /// Anh co ban moi tu may khac: anh goc cu tren may nay khong con khop.
    pub replaced: Vec<String>,
}

pub fn run(input: &SyncInput<'_>) -> Result<SyncOutcome> {
    let parent = input.remote.parent().context("thu muc dong bo khong hop le")?;
    if !parent.is_dir() {
        bail!("Không thấy thư mục Google Drive");
    }
    let mut outcome = SyncOutcome::default();
    for file in read_devices(input.remote, input.device)? {
        if input.settings.updated_at == 0 {
            let newest = outcome.settings.as_ref().map_or(0, |s| s.updated_at);
            if file.settings.updated_at > newest {
                outcome.settings = Some(file.settings.clone());
            }
        }
        for snippet in &file.snippets {
            pull_snippet(input.store, snippet, &mut outcome)?;
        }
        for shot in &file.shots {
            pull_shot(input, shot, &mut outcome)?;
        }
    }
    push_images(input)?;
    push_device(input)?;
    Ok(outcome)
}

/// File hong hoac dang tai do thi bo qua, lan sau doc lai.
fn read_devices(remote: &Path, own: &str) -> Result<Vec<DeviceFile>> {
    let dir = remote.join("thiet_bi");
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut files: Vec<DeviceFile> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json") && p.file_stem().is_some_and(|s| s != own))
        .filter_map(|p| serde_json::from_slice(&fs::read(p).ok()?).ok())
        .collect();
    files.sort_by(|a, b| a.device.cmp(&b.device));
    Ok(files)
}

fn pull_snippet(store: &Store, incoming: &Snippet, outcome: &mut SyncOutcome) -> Result<()> {
    let local = store.snippet(&incoming.id)?;
    let newer = match &local {
        None => incoming.deleted_at.is_none(),
        // Trung thoi diem thi so noi dung, de hai may cung chon mot ban.
        Some(l) => {
            (incoming.updated_at, &incoming.content, &incoming.title) > (l.updated_at, &l.content, &l.title)
        }
    };
    if newer {
        store.put_snippet(incoming)?;
        outcome.changed = true;
    }
    Ok(())
}

fn pull_shot(input: &SyncInput<'_>, incoming: &Shot, outcome: &mut SyncOutcome) -> Result<()> {
    let Some(relative) = safe_relative(&incoming.file) else { return Ok(()) };
    let local = input.store.shot(&incoming.id)?;
    if local.as_ref().is_some_and(|l| l.updated_at >= incoming.updated_at) || (input.editing)(&incoming.id) {
        return Ok(());
    }
    if incoming.deleted_at.is_some() {
        if let Some(l) = local {
            input.store.put_shot(incoming, incoming.updated_at)?;
            if let Some(path) = safe_relative(&l.file) {
                outcome.removed.push(input.image_dir.join(path));
            }
            outcome.changed = true;
        }
        return Ok(());
    }
    // Drive co the chua tai xong file anh; cho lan sau, khong ghi ban ghi tro vao anh chua co.
    let Ok(bytes) = fs::read(input.remote.join("anh").join(&relative)) else { return Ok(()) };
    if crate::picture::png_size(&bytes).ok() != Some((incoming.width, incoming.height)) {
        return Ok(());
    }
    write_atomic(&input.image_dir.join(&relative), &bytes)?;
    if local.is_some() {
        outcome.replaced.push(incoming.id.clone());
    }
    input.store.put_shot(incoming, incoming.updated_at)?;
    outcome.changed = true;
    Ok(())
}

fn push_images(input: &SyncInput<'_>) -> Result<()> {
    for shot in input.store.all_shots()? {
        let synced = input.store.shot_synced_at(&shot.id)?;
        if synced >= shot.updated_at || (input.editing)(&shot.id) {
            continue;
        }
        let Some(relative) = safe_relative(&shot.file) else { continue };
        let target = input.remote.join("anh").join(&relative);
        if shot.deleted_at.is_some() {
            // Drive tu giu ban nay trong thung rac cua no.
            match fs::remove_file(&target) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        } else {
            // Nguoi dung tu xoa file ngoai Explorer: khong co gi de dua len.
            let Ok(bytes) = fs::read(input.image_dir.join(&relative)) else { continue };
            write_atomic(&target, &bytes)?;
        }
        input.store.set_shot_synced(&shot.id, shot.updated_at)?;
    }
    Ok(())
}

fn push_device(input: &SyncInput<'_>) -> Result<()> {
    let mut shots = input.store.all_shots()?;
    // Chi khai bao anh da nam tren Drive dung ban do.
    shots.retain(|s| input.store.shot_synced_at(&s.id).is_ok_and(|at| at >= s.updated_at));
    let file = DeviceFile {
        version: 1,
        device: input.device.into(),
        name: input.device_name.into(),
        settings: input.settings.clone(),
        snippets: input.store.all_snippets()?,
        shots,
    };
    let path = input.remote.join("thiet_bi").join(format!("{}.json", input.device));
    let bytes = serde_json::to_vec_pretty(&file)?;
    // Khong doi thi khong ghi, de Drive khoi tai len lai lien tuc.
    if fs::read(&path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    write_atomic(&path, &bytes)
}

/// Ten file den tu Drive la du lieu ngoai: chi nhan duong dan tuong doi binh thuong toi file PNG.
pub fn safe_relative(file: &str) -> Option<PathBuf> {
    let path = PathBuf::from(file);
    let plain = !file.contains([':', '\\'])
        && path.components().next().is_some()
        && path.components().all(|c| matches!(c, Component::Normal(_)))
        && path.extension().is_some_and(|e| e == "png");
    plain.then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::{Small, write_small};
    use crate::settings::Settings;
    use tempfile::TempDir;

    struct Machine {
        store: Store,
        images: TempDir,
        name: &'static str,
        settings: Settings,
    }

    impl Machine {
        fn new(name: &'static str) -> Self {
            Self {
                store: Store::in_memory().unwrap(),
                images: TempDir::new().unwrap(),
                name,
                settings: Settings::default(),
            }
        }
        fn sync_editing(&self, remote: &Path, editing: &dyn Fn(&str) -> bool) -> SyncOutcome {
            run(&SyncInput {
                store: &self.store,
                remote,
                image_dir: self.images.path(),
                device: self.name,
                device_name: self.name,
                settings: self.settings.shared(),
                editing,
            })
            .unwrap()
        }
        fn sync(&self, remote: &Path) -> SyncOutcome {
            self.sync_editing(remote, &|_| false)
        }
        fn add_shot(&self, id: &str, shade: u8, at: i64) -> Shot {
            let shot = Shot {
                id: id.into(),
                file: format!("2026-12/{id}.png"),
                width: 2,
                height: 2,
                created_at: 1,
                updated_at: at,
                deleted_at: None,
            };
            write_atomic(&self.images.path().join(&shot.file), &png(shade)).unwrap();
            self.store.put_shot(&shot, 0).unwrap();
            shot
        }
        fn image(&self, id: &str) -> Option<Vec<u8>> {
            fs::read(self.images.path().join(format!("2026-12/{id}.png"))).ok()
        }
    }

    fn png(shade: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let pixel = u32::from_le_bytes([shade, shade, shade, 255]);
        write_small(&mut out, &Small { width: 2, height: 2, pixels: vec![pixel; 4] }).unwrap();
        out
    }

    fn snippet(content: &str, at: i64, deleted_at: Option<i64>) -> Snippet {
        Snippet {
            id: "s1".into(),
            title: "STK".into(),
            group: "".into(),
            content: content.into(),
            updated_at: at,
            deleted_at,
        }
    }

    fn drive() -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let remote = dir.path().join("SnapBoard");
        (dir, remote)
    }

    #[test]
    fn cum_ghim_ban_sua_sau_thang_o_ca_hai_may() {
        let (_keep, remote) = drive();
        let (pc, laptop) = (Machine::new("pc"), Machine::new("laptop"));
        pc.store.put_snippet(&snippet("cu", 1, None)).unwrap();
        pc.sync(&remote);
        assert!(laptop.sync(&remote).changed);
        laptop.store.put_snippet(&snippet("moi", 5, None)).unwrap();
        pc.store.put_snippet(&snippet("giua", 3, None)).unwrap();
        for m in [&laptop, &pc, &laptop] {
            m.sync(&remote);
        }
        for m in [&pc, &laptop] {
            assert_eq!(m.store.snippet("s1").unwrap().unwrap().content, "moi");
        }
        assert!(!pc.sync(&remote).changed, "da khop thi khong bao thay doi nua");
    }

    #[test]
    fn xoa_cum_ghim_khong_song_lai_tu_may_kia() {
        let (_keep, remote) = drive();
        let (pc, laptop) = (Machine::new("pc"), Machine::new("laptop"));
        pc.store.put_snippet(&snippet("a", 1, None)).unwrap();
        pc.sync(&remote);
        laptop.sync(&remote);
        pc.store.put_snippet(&snippet("a", 2, Some(2))).unwrap();
        for m in [&pc, &laptop, &pc] {
            m.sync(&remote);
        }
        assert!(pc.store.list_snippets("").unwrap().is_empty());
        assert!(laptop.store.list_snippets("").unwrap().is_empty());
    }

    #[test]
    fn anh_sang_may_kia_sua_va_xoa_theo() {
        let (_keep, remote) = drive();
        let (pc, laptop) = (Machine::new("pc"), Machine::new("laptop"));
        pc.add_shot("a", 10, 1);
        pc.sync(&remote);
        laptop.sync(&remote);
        assert_eq!(laptop.image("a"), Some(png(10)));

        laptop.add_shot("a", 90, 7);
        laptop.sync(&remote);
        let got = pc.sync(&remote);
        assert_eq!(got.replaced, ["a"]);
        assert_eq!(pc.image("a"), Some(png(90)));

        pc.store.delete_shot("a", 9).unwrap();
        pc.sync(&remote);
        assert!(!remote.join("anh/2026-12/a.png").exists());
        let got = laptop.sync(&remote);
        assert_eq!(got.removed, [laptop.images.path().join("2026-12/a.png")]);
        assert!(laptop.store.list_shots(9).unwrap().is_empty());
    }

    #[test]
    fn anh_dang_ghi_chu_chua_len_drive() {
        let (_keep, remote) = drive();
        let pc = Machine::new("pc");
        pc.add_shot("a", 10, 1);
        pc.sync_editing(&remote, &|id| id == "a");
        assert!(!remote.join("anh/2026-12/a.png").exists());
        let listed = fs::read_to_string(remote.join("thiet_bi/pc.json")).unwrap();
        assert!(!listed.contains("2026-12/a.png"));
        pc.sync(&remote);
        assert!(remote.join("anh/2026-12/a.png").exists());
    }

    #[test]
    fn anh_mo_ra_giua_luc_dong_bo_cung_chua_len_drive() {
        let (_keep, remote) = drive();
        let pc = Machine::new("pc");
        pc.add_shot("a", 10, 1);
        pc.add_shot("b", 20, 1);
        // Lan hoi dau chua sua gi; ngay sau do nguoi dung mo anh con lai.
        let asked = std::cell::Cell::new(0);
        pc.sync_editing(&remote, &|_| asked.replace(asked.get() + 1) > 0);
        let on_drive = |id: &str| remote.join(format!("anh/2026-12/{id}.png")).exists();
        assert!(on_drive("a") != on_drive("b"), "chi mot anh duoc len");
        let listed = fs::read_to_string(remote.join("thiet_bi/pc.json")).unwrap();
        assert_eq!(listed.matches(".png").count(), 1);
    }

    #[test]
    fn anh_chua_tai_xong_thi_cho_lan_sau() {
        let (_keep, remote) = drive();
        let (pc, laptop) = (Machine::new("pc"), Machine::new("laptop"));
        pc.add_shot("a", 10, 1);
        pc.sync(&remote);
        let file = remote.join("anh/2026-12/a.png");
        fs::write(&file, b"do dang").unwrap();
        laptop.sync(&remote);
        assert!(laptop.store.list_shots(9).unwrap().is_empty());
        fs::write(&file, png(10)).unwrap();
        laptop.sync(&remote);
        assert_eq!(laptop.store.list_shots(9).unwrap().len(), 1);
    }

    #[test]
    fn cai_dat_chi_khoi_phuc_cho_may_moi() {
        let (_keep, remote) = drive();
        let (mut pc, laptop) = (Machine::new("pc"), Machine::new("laptop"));
        pc.settings.hotkey_board = "Ctrl+Alt+V".into();
        pc.settings.updated_at = 5;
        pc.sync(&remote);
        assert_eq!(laptop.sync(&remote).settings.unwrap().hotkey_board, "Ctrl+Alt+V");
        assert_eq!(pc.sync(&remote).settings, None);
    }

    #[test]
    fn drive_tat_thi_bao_loi_khong_tao_thu_muc_gia() {
        let dir = TempDir::new().unwrap();
        let pc = Machine::new("pc");
        let remote = dir.path().join("khong_co/SnapBoard");
        let result = run(&SyncInput {
            store: &pc.store,
            remote: &remote,
            image_dir: pc.images.path(),
            device: "pc",
            device_name: "pc",
            settings: pc.settings.shared(),
            editing: &|_| false,
        });
        assert!(result.is_err());
        assert!(!remote.exists());
    }

    #[test]
    fn khong_nhan_duong_dan_thoat_ra_ngoai() {
        for bad in ["../a.png", "C:/a.png", "/a.png", "x/../../a.png", "a\\..\\b.png", "a.exe", "", "a.png:x.png"] {
            assert!(safe_relative(bad).is_none(), "{bad}");
        }
        assert!(safe_relative("2026-12/a.png").is_some());
    }
}
