//! Kho du lieu tren may: lich su clipboard, cum ghim, anh da chup.
//! Thoi gian luu bang mili giay Unix.

use crate::text::fold;
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Xoa mem giu lai chung nay de con hoan tac duoc, sau do don han.
pub const UNDO_MS: i64 = 60_000;
const PREVIEW_CHARS: usize = 300;

pub struct Store {
    conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind {
    Text,
    Image,
    Files,
}

impl ClipKind {
    fn as_str(self) -> &'static str {
        match self {
            ClipKind::Text => "text",
            ClipKind::Image => "image",
            ClipKind::Files => "files",
        }
    }
    fn parse(value: &str) -> Self {
        match value {
            "image" => ClipKind::Image,
            "files" => ClipKind::Files,
            _ => ClipKind::Text,
        }
    }
}

/// Noi dung vua doc tu clipboard, chua vao kho.
#[derive(Debug, Clone)]
pub struct NewClip {
    pub kind: ClipKind,
    pub text: String,
    pub html: Option<Vec<u8>>,
    pub rtf: Option<Vec<u8>>,
    pub image_file: Option<String>,
    pub width: u32,
    pub height: u32,
    pub hash: String,
    pub source: String,
}

/// Mot dong trong danh sach: chi mang doan dau, noi dung day du doc rieng luc dan.
#[derive(Debug, Clone, Serialize)]
pub struct ClipRow {
    pub id: String,
    pub kind: ClipKind,
    pub preview: String,
    pub chars: i64,
    pub width: u32,
    pub height: u32,
    pub source: String,
    pub used_at: i64,
}

#[derive(Debug, Clone)]
pub struct ClipContent {
    pub kind: ClipKind,
    pub text: String,
    pub html: Option<Vec<u8>>,
    pub rtf: Option<Vec<u8>>,
    pub image_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: String,
    pub title: String,
    pub group: String,
    pub content: String,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub id: String,
    /// Duong dan tuong doi trong thu muc anh, dung dau `/`.
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub deleted_at: Option<i64>,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

const SCHEMA: &str = "
CREATE TABLE clips(
  id TEXT PRIMARY KEY, kind TEXT NOT NULL, text TEXT NOT NULL, html BLOB, rtf BLOB,
  image_file TEXT, width INTEGER NOT NULL, height INTEGER NOT NULL,
  hash TEXT NOT NULL UNIQUE, source TEXT NOT NULL, search TEXT NOT NULL,
  used_at INTEGER NOT NULL, deleted_at INTEGER);
CREATE INDEX clips_used ON clips(used_at DESC);
CREATE TABLE snippets(
  id TEXT PRIMARY KEY, title TEXT NOT NULL, group_name TEXT NOT NULL, content TEXT NOT NULL,
  search TEXT NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER);
CREATE TABLE shots(
  id TEXT PRIMARY KEY, file TEXT NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL,
  marks TEXT NOT NULL DEFAULT '[]', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  deleted_at INTEGER, synced_at INTEGER NOT NULL DEFAULT 0);
CREATE INDEX shots_created ON shots(created_at DESC);
";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(Connection::open(path).with_context(|| format!("mo {}", path.display()))?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // secure_delete: noi dung da xoa (co the la mat khau) bi ghi de, khong nam lai trong file.
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA secure_delete=ON; PRAGMA cache_size=-256;")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            conn.execute_batch(&format!("BEGIN; {SCHEMA} PRAGMA user_version=1; COMMIT;"))?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // ---- Lich su clipboard ----

    /// Trung noi dung thi day muc cu len dau thay vi them dong moi.
    pub fn add_clip(&self, clip: &NewClip, at: i64) -> Result<()> {
        self.db().execute(
            "INSERT INTO clips(id,kind,text,html,rtf,image_file,width,height,hash,source,search,used_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
             ON CONFLICT(hash) DO UPDATE SET used_at=excluded.used_at, source=excluded.source,
               html=excluded.html, rtf=excluded.rtf, deleted_at=NULL",
            params![
                new_id(), clip.kind.as_str(), clip.text, clip.html, clip.rtf, clip.image_file,
                clip.width, clip.height, clip.hash, clip.source,
                fold(&format!("{} {}", clip.text, clip.source)), at
            ],
        )?;
        Ok(())
    }

    pub fn list_clips(&self, query: &str, limit: u32) -> Result<Vec<ClipRow>> {
        let db = self.db();
        let mut stmt = db.prepare_cached(&format!(
            "SELECT id,kind,substr(text,1,{PREVIEW_CHARS}),length(text),width,height,source,used_at
             FROM clips WHERE deleted_at IS NULL AND instr(search,?1)>0 ORDER BY used_at DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![fold(query), limit], |r| {
            Ok(ClipRow {
                id: r.get(0)?,
                kind: ClipKind::parse(&r.get::<_, String>(1)?),
                preview: r.get(2)?,
                chars: r.get(3)?,
                width: r.get(4)?,
                height: r.get(5)?,
                source: r.get(6)?,
                used_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clip_content(&self, id: &str) -> Result<ClipContent> {
        Ok(self.db().query_row("SELECT kind,text,html,rtf,image_file FROM clips WHERE id=?1", [id], |r| {
            Ok(ClipContent {
                kind: ClipKind::parse(&r.get::<_, String>(0)?),
                text: r.get(1)?,
                html: r.get(2)?,
                rtf: r.get(3)?,
                image_file: r.get(4)?,
            })
        })?)
    }

    pub fn touch_clip(&self, id: &str, at: i64) -> Result<()> {
        self.db().execute("UPDATE clips SET used_at=?2 WHERE id=?1", params![id, at])?;
        Ok(())
    }

    pub fn set_clip_deleted(&self, id: &str, deleted_at: Option<i64>) -> Result<()> {
        self.db().execute("UPDATE clips SET deleted_at=?2 WHERE id=?1", params![id, deleted_at])?;
        Ok(())
    }

    /// Don muc qua gioi han va muc da xoa het han hoan tac. Tra ve cac file anh can xoa theo.
    pub fn trim_clips(&self, keep: u32, now: i64) -> Result<Vec<String>> {
        self.remove_clips(
            "deleted_at < ?1 OR id IN (SELECT id FROM clips WHERE deleted_at IS NULL ORDER BY used_at DESC LIMIT -1 OFFSET ?2)",
            params![now - UNDO_MS, keep],
        )
    }

    pub fn clear_clips(&self) -> Result<Vec<String>> {
        self.remove_clips("1", [])
    }

    fn remove_clips(&self, filter: &str, args: impl rusqlite::Params) -> Result<Vec<String>> {
        let db = self.db();
        let mut stmt = db.prepare(&format!("DELETE FROM clips WHERE {filter} RETURNING image_file"))?;
        let files = stmt.query_map(args, |r| r.get::<_, Option<String>>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(files.into_iter().flatten().collect())
    }

    // ---- Cum ghim ----

    pub fn list_snippets(&self, query: &str) -> Result<Vec<Snippet>> {
        let db = self.db();
        let mut stmt = db.prepare_cached(
            "SELECT id,title,group_name,content,updated_at,deleted_at FROM snippets
             WHERE deleted_at IS NULL AND instr(search,?1)>0",
        )?;
        let mut rows = stmt.query_map([fold(query)], snippet_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        // Sap theo tieng Viet khong dau; cum chua co nhom dung truoc.
        rows.sort_by_cached_key(|s| (fold(&s.group), fold(&s.title), s.id.clone()));
        Ok(rows)
    }

    /// Ca cum da xoa: dong bo can biet de may khac xoa theo.
    pub fn all_snippets(&self) -> Result<Vec<Snippet>> {
        let db = self.db();
        let mut stmt = db.prepare("SELECT id,title,group_name,content,updated_at,deleted_at FROM snippets ORDER BY id")?;
        Ok(stmt.query_map([], snippet_row)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn snippet(&self, id: &str) -> Result<Option<Snippet>> {
        Ok(self
            .db()
            .query_row(
                "SELECT id,title,group_name,content,updated_at,deleted_at FROM snippets WHERE id=?1",
                [id],
                snippet_row,
            )
            .optional()?)
    }

    pub fn put_snippet(&self, s: &Snippet) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO snippets(id,title,group_name,content,search,updated_at,deleted_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                s.id, s.title, s.group, s.content,
                fold(&format!("{} {} {}", s.title, s.group, s.content)), s.updated_at, s.deleted_at
            ],
        )?;
        Ok(())
    }

    // ---- Anh da chup ----

    pub fn list_shots(&self, limit: u32) -> Result<Vec<Shot>> {
        let db = self.db();
        let mut stmt = db.prepare_cached(
            "SELECT id,file,width,height,created_at,updated_at,deleted_at FROM shots
             WHERE deleted_at IS NULL ORDER BY created_at DESC LIMIT ?1",
        )?;
        Ok(stmt.query_map([limit], shot_row)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn all_shots(&self) -> Result<Vec<Shot>> {
        let db = self.db();
        let mut stmt =
            db.prepare("SELECT id,file,width,height,created_at,updated_at,deleted_at FROM shots ORDER BY id")?;
        Ok(stmt.query_map([], shot_row)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn shot(&self, id: &str) -> Result<Option<Shot>> {
        Ok(self
            .db()
            .query_row(
                "SELECT id,file,width,height,created_at,updated_at,deleted_at FROM shots WHERE id=?1",
                [id],
                shot_row,
            )
            .optional()?)
    }

    /// Ghi anh moi hoac ban moi hon tu may khac. Net ve khong dong bo, nen ban tu may khac ve voi net ve rong.
    pub fn put_shot(&self, s: &Shot, synced_at: i64) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO shots(id,file,width,height,marks,created_at,updated_at,deleted_at,synced_at)
             VALUES(?1,?2,?3,?4,'[]',?5,?6,?7,?8)",
            params![s.id, s.file, s.width, s.height, s.created_at, s.updated_at, s.deleted_at, synced_at],
        )?;
        Ok(())
    }

    pub fn shot_marks(&self, id: &str) -> Result<String> {
        Ok(self.db().query_row("SELECT marks FROM shots WHERE id=?1", [id], |r| r.get(0))?)
    }

    pub fn update_shot(&self, id: &str, width: u32, height: u32, marks: &str, at: i64) -> Result<()> {
        self.db().execute(
            "UPDATE shots SET width=?2,height=?3,marks=?4,updated_at=?5 WHERE id=?1",
            params![id, width, height, marks, at],
        )?;
        Ok(())
    }

    pub fn delete_shot(&self, id: &str, at: i64) -> Result<()> {
        self.db().execute(
            "UPDATE shots SET deleted_at=?2, updated_at=?2, marks='[]' WHERE id=?1",
            params![id, at],
        )?;
        Ok(())
    }

    pub fn shot_synced_at(&self, id: &str) -> Result<i64> {
        Ok(self.db().query_row("SELECT synced_at FROM shots WHERE id=?1", [id], |r| r.get(0))?)
    }

    pub fn set_shot_synced(&self, id: &str, at: i64) -> Result<()> {
        self.db().execute("UPDATE shots SET synced_at=?2 WHERE id=?1", params![id, at])?;
        Ok(())
    }
}

fn snippet_row(r: &Row<'_>) -> rusqlite::Result<Snippet> {
    Ok(Snippet {
        id: r.get(0)?,
        title: r.get(1)?,
        group: r.get(2)?,
        content: r.get(3)?,
        updated_at: r.get(4)?,
        deleted_at: r.get(5)?,
    })
}

fn shot_row(r: &Row<'_>) -> rusqlite::Result<Shot> {
    Ok(Shot {
        id: r.get(0)?,
        file: r.get(1)?,
        width: r.get(2)?,
        height: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
        deleted_at: r.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_clip(text: &str) -> NewClip {
        NewClip {
            kind: ClipKind::Text,
            text: text.into(),
            html: None,
            rtf: None,
            image_file: None,
            width: 0,
            height: 0,
            hash: crate::text::hash(text.as_bytes()),
            source: "Chrome".into(),
        }
    }

    #[test]
    fn copy_lai_noi_dung_cu_thi_len_dau_khong_nhan_doi() {
        let store = Store::in_memory().unwrap();
        for (i, t) in ["mot", "hai", "mot"].iter().enumerate() {
            store.add_clip(&text_clip(t), i as i64).unwrap();
        }
        let rows = store.list_clips("", 10).unwrap();
        assert_eq!(rows.iter().map(|r| r.preview.as_str()).collect::<Vec<_>>(), ["mot", "hai"]);
    }

    #[test]
    fn tim_khong_dau_ra_chu_co_dau() {
        let store = Store::in_memory().unwrap();
        store.add_clip(&text_clip("Số tài khoản Đặng Văn Ước"), 1).unwrap();
        for q in ["so tai khoan", "DANG VAN", "ước", "chrome"] {
            assert_eq!(store.list_clips(q, 10).unwrap().len(), 1, "tim {q}");
        }
        assert!(store.list_clips("khong co", 10).unwrap().is_empty());
        // Ky tu dac biet cua LIKE phai duoc hieu la chu thuong.
        assert!(store.list_clips("%", 10).unwrap().is_empty());
    }

    #[test]
    fn don_muc_cu_giu_dung_so_luong_va_tra_ve_file_anh() {
        let store = Store::in_memory().unwrap();
        for i in 0..5 {
            let mut c = text_clip(&format!("muc {i}"));
            c.image_file = Some(format!("{i}.png"));
            store.add_clip(&c, i).unwrap();
        }
        let mut files = store.trim_clips(3, 0).unwrap();
        files.sort();
        assert_eq!(files, ["0.png", "1.png"]);
        assert_eq!(store.list_clips("", 10).unwrap().len(), 3);
    }

    #[test]
    fn xoa_mem_hoan_tac_duoc_roi_moi_don_han() {
        let store = Store::in_memory().unwrap();
        store.add_clip(&text_clip("bi mat"), 1).unwrap();
        let id = store.list_clips("", 1).unwrap()[0].id.clone();
        store.set_clip_deleted(&id, Some(1_000)).unwrap();
        assert!(store.list_clips("", 1).unwrap().is_empty());
        store.trim_clips(100, 1_000 + UNDO_MS).unwrap();
        store.set_clip_deleted(&id, None).unwrap();
        assert_eq!(store.list_clips("", 1).unwrap().len(), 1);
        store.set_clip_deleted(&id, Some(1_000)).unwrap();
        store.trim_clips(100, 1_001 + UNDO_MS).unwrap();
        assert!(store.clip_content(&id).is_err());
    }

    #[test]
    fn cum_ghim_xep_theo_nhom_roi_ten_tieng_viet() {
        let store = Store::in_memory().unwrap();
        for (g, t) in [("Địa chỉ", "Xưởng"), ("", "Ghi chú"), ("Báo giá", "Ấn phẩm"), ("Báo giá", "Bạt")] {
            store
                .put_snippet(&Snippet {
                    id: new_id(),
                    title: t.into(),
                    group: g.into(),
                    content: "x".into(),
                    updated_at: 1,
                    deleted_at: None,
                })
                .unwrap();
        }
        let titles: Vec<_> = store.list_snippets("").unwrap().into_iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Ghi chú", "Ấn phẩm", "Bạt", "Xưởng"]);
    }
}
