//! SQLite connection and schema migrations (tracked with `PRAGMA user_version`).
//! Secrets are never stored here; raw audio is never stored here (files on disk only).

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

const MIGRATIONS: &[&str] = &[
    // v1: initial schema (spec section 13) plus a simple folder column for library organisation.
    r#"
    CREATE TABLE IF NOT EXISTS recordings (
      id TEXT PRIMARY KEY,
      title TEXT NOT NULL,
      file_path TEXT NOT NULL,
      format TEXT NOT NULL,
      duration_ms INTEGER,
      sample_rate INTEGER,
      channels INTEGER,
      file_size_bytes INTEGER,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL,
      is_favorite INTEGER NOT NULL DEFAULT 0
    );

    CREATE TABLE IF NOT EXISTS transcripts (
      id TEXT PRIMARY KEY,
      title TEXT NOT NULL,
      source_type TEXT NOT NULL,
      source_id TEXT,
      source_path TEXT,
      original_text TEXT NOT NULL DEFAULT '',
      enhanced_text TEXT,
      selected_text_version TEXT NOT NULL DEFAULT 'original',
      detected_language TEXT,
      provider TEXT NOT NULL,
      model TEXT NOT NULL,
      duration_ms INTEGER,
      status TEXT NOT NULL,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL,
      is_favorite INTEGER NOT NULL DEFAULT 0,
      folder TEXT
    );

    CREATE TABLE IF NOT EXISTS transcript_segments (
      id TEXT PRIMARY KEY,
      transcript_id TEXT NOT NULL,
      sequence INTEGER NOT NULL,
      text TEXT NOT NULL,
      start_ms INTEGER,
      end_ms INTEGER,
      speaker_label TEXT,
      is_final INTEGER NOT NULL DEFAULT 1,
      FOREIGN KEY(transcript_id) REFERENCES transcripts(id) ON DELETE CASCADE
    );

    CREATE TABLE IF NOT EXISTS app_settings (
      key TEXT PRIMARY KEY,
      value_json TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_transcripts_created_at ON transcripts(created_at DESC);
    CREATE INDEX IF NOT EXISTS idx_segments_transcript_id ON transcript_segments(transcript_id, sequence);
    CREATE INDEX IF NOT EXISTS idx_recordings_created_at ON recordings(created_at DESC);
    "#,
    // v2: statistics (see usage.rs). Adds a table; nothing existing changes.
    r#"
    CREATE TABLE IF NOT EXISTS usage (
      id INTEGER PRIMARY KEY,
      at TEXT NOT NULL,
      source TEXT NOT NULL,
      app TEXT,
      provider TEXT NOT NULL,
      languages TEXT NOT NULL DEFAULT '',
      words INTEGER NOT NULL,
      duration_ms INTEGER NOT NULL,
      translated INTEGER NOT NULL DEFAULT 0,
      sessions INTEGER NOT NULL DEFAULT 1
    );
    "#,
    // v3: translations of transcripts. Adds a table; nothing existing changes.
    r#"
    CREATE TABLE IF NOT EXISTS transcript_translations (
      transcript_id TEXT NOT NULL REFERENCES transcripts(id) ON DELETE CASCADE,
      language TEXT NOT NULL,
      text TEXT NOT NULL,
      source_text TEXT NOT NULL,
      created_at TEXT NOT NULL,
      PRIMARY KEY (transcript_id, language)
    );
    "#,
];

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> AppResult<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> AppResult<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        migrate(&mut conn)?;
        Ok(Db { conn: Mutex::new(conn) })
    }

    pub fn conn(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| AppError::Database("database lock poisoned".into()))
    }
}

fn migrate(conn: &mut Connection) -> AppResult<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate() {
        let version = (i + 1) as i64;
        if version > current {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
            tx.commit()?;
        }
    }
    Ok(())
}

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        {
            let db = Db::open(&path).unwrap();
            let v: i64 = db.conn().unwrap().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!(v, MIGRATIONS.len() as i64);
        }
        let db = Db::open(&path).unwrap();
        let count: i64 = db
            .conn()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='transcripts'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}
