//! Recording metadata. Audio files live on disk; only paths and facts are stored here.

use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;

use super::db::{now_iso, Db};
use crate::error::{AppError, AppResult};

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub id: String,
    pub title: String,
    pub file_path: String,
    pub format: String,
    pub duration_ms: Option<i64>,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
    pub file_size_bytes: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
    pub is_favorite: bool,
    /// Whether the file still exists on disk (computed, not stored).
    pub file_exists: bool,
}

fn from_row(r: &Row) -> rusqlite::Result<Recording> {
    let file_path: String = r.get("file_path")?;
    let exists = std::path::Path::new(&file_path).exists();
    Ok(Recording {
        id: r.get("id")?,
        title: r.get("title")?,
        file_path,
        format: r.get("format")?,
        duration_ms: r.get("duration_ms")?,
        sample_rate: r.get("sample_rate")?,
        channels: r.get("channels")?,
        file_size_bytes: r.get("file_size_bytes")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        is_favorite: r.get::<_, i64>("is_favorite")? != 0,
        file_exists: exists,
    })
}

pub struct NewRecording<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub file_path: &'a str,
    pub duration_ms: i64,
    pub sample_rate: i64,
    pub channels: i64,
    pub file_size_bytes: i64,
}

pub fn insert(db: &Db, rec: &NewRecording) -> AppResult<()> {
    let now = now_iso();
    db.conn()?.execute(
        "INSERT INTO recordings (id, title, file_path, format, duration_ms, sample_rate, channels, file_size_bytes, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'wav', ?4, ?5, ?6, ?7, ?8, ?8)",
        params![rec.id, rec.title, rec.file_path, rec.duration_ms, rec.sample_rate, rec.channels, rec.file_size_bytes, now],
    )?;
    Ok(())
}

pub fn list(db: &Db, query: &str, favorites_only: bool, limit: i64, offset: i64) -> AppResult<Vec<Recording>> {
    let conn = db.conn()?;
    let pattern = format!("%{}%", escape_like(query.trim()));
    let mut stmt = conn.prepare(
        "SELECT * FROM recordings
         WHERE (?1 = '%%' OR title LIKE ?1 ESCAPE '\\') AND (?2 = 0 OR is_favorite = 1)
         ORDER BY created_at DESC LIMIT ?3 OFFSET ?4",
    )?;
    let rows = stmt.query_map(params![pattern, favorites_only as i64, limit.clamp(1, 500), offset.max(0)], from_row)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn get(db: &Db, id: &str) -> AppResult<Recording> {
    db.conn()?
        .query_row("SELECT * FROM recordings WHERE id = ?1", params![id], from_row)
        .optional()?
        .ok_or_else(|| AppError::NotFound("Recording not found".into()))
}

pub fn rename(db: &Db, id: &str, title: &str) -> AppResult<()> {
    let title = validate_title(title)?;
    let n = db
        .conn()?
        .execute("UPDATE recordings SET title = ?2, updated_at = ?3 WHERE id = ?1", params![id, title, now_iso()])?;
    if n == 0 {
        return Err(AppError::NotFound("Recording not found".into()));
    }
    Ok(())
}

pub fn set_favorite(db: &Db, id: &str, fav: bool) -> AppResult<()> {
    db.conn()?.execute(
        "UPDATE recordings SET is_favorite = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, fav as i64, now_iso()],
    )?;
    Ok(())
}

/// Deletes the metadata row and returns the file path so the caller can remove the file.
pub fn delete(db: &Db, id: &str) -> AppResult<String> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let path: Option<String> =
        tx.query_row("SELECT file_path FROM recordings WHERE id = ?1", params![id], |r| r.get(0)).optional()?;
    let path = path.ok_or_else(|| AppError::NotFound("Recording not found".into()))?;
    tx.execute("DELETE FROM recordings WHERE id = ?1", params![id])?;
    // Transcripts made from this recording stay, but lose the link to the deleted source.
    tx.execute(
        "UPDATE transcripts SET source_id = NULL WHERE source_type = 'recording' AND source_id = ?1",
        params![id],
    )?;
    tx.commit()?;
    Ok(path)
}

pub fn count(db: &Db) -> AppResult<i64> {
    Ok(db.conn()?.query_row("SELECT COUNT(*) FROM recordings", [], |r| r.get(0))?)
}

pub fn validate_title(title: &str) -> AppResult<String> {
    let t = title.trim();
    if t.is_empty() {
        return Err(AppError::Validation("Title cannot be empty".into()));
    }
    Ok(t.chars().take(200).collect())
}

pub fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_list_rename_delete() {
        let db = Db::open_in_memory().unwrap();
        insert(
            &db,
            &NewRecording {
                id: "r1",
                title: "Morning notes",
                file_path: "C:/nope/r1.wav",
                duration_ms: 1500,
                sample_rate: 48000,
                channels: 1,
                file_size_bytes: 1000,
            },
        )
        .unwrap();
        assert_eq!(list(&db, "", false, 50, 0).unwrap().len(), 1);
        assert_eq!(list(&db, "morning", false, 50, 0).unwrap().len(), 1);
        assert_eq!(list(&db, "evening", false, 50, 0).unwrap().len(), 0);
        assert_eq!(list(&db, "100%", false, 50, 0).unwrap().len(), 0);
        rename(&db, "r1", "  Renamed ").unwrap();
        assert_eq!(get(&db, "r1").unwrap().title, "Renamed");
        assert!(rename(&db, "r1", "   ").is_err());
        set_favorite(&db, "r1", true).unwrap();
        assert_eq!(list(&db, "", true, 50, 0).unwrap().len(), 1);
        assert_eq!(delete(&db, "r1").unwrap(), "C:/nope/r1.wav");
        assert!(get(&db, "r1").is_err());
    }
}
