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
    // v4: cloud sync (see cloud/local.rs). Every change is noted in `sync_queue` by triggers, so that nothing that
    // saves or deletes has to remember it. Nothing existing changes.
    r#"
    CREATE TABLE sync_queue (seq INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, id TEXT NOT NULL, at TEXT NOT NULL);
    CREATE INDEX idx_sync_queue ON sync_queue(kind, id);
    -- Set while changes that came from the cloud are written, so that they are not sent back.
    CREATE TABLE sync_flags (applying INTEGER NOT NULL);
    INSERT INTO sync_flags (applying) VALUES (0);
    -- Statistics of another PC: its device id and its row id there. NULL for rows of this PC.
    ALTER TABLE usage ADD COLUMN origin TEXT;
    ALTER TABLE usage ADD COLUMN origin_id INTEGER;
    CREATE UNIQUE INDEX idx_usage_origin ON usage(origin, origin_id) WHERE origin IS NOT NULL;

    CREATE TRIGGER sync_transcript_ins AFTER INSERT ON transcripts WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'transcript' AND id = NEW.id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('transcript', NEW.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_transcript_upd AFTER UPDATE ON transcripts WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'transcript' AND id = NEW.id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('transcript', NEW.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_transcript_del AFTER DELETE ON transcripts WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'transcript' AND id = OLD.id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('transcript', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_segment_ins AFTER INSERT ON transcript_segments WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'transcript' AND id = NEW.transcript_id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('transcript', NEW.transcript_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_segment_upd AFTER UPDATE ON transcript_segments WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'transcript' AND id = NEW.transcript_id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('transcript', NEW.transcript_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_translation_ins AFTER INSERT ON transcript_translations WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'transcript' AND id = NEW.transcript_id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('transcript', NEW.transcript_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_translation_upd AFTER UPDATE ON transcript_translations WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'transcript' AND id = NEW.transcript_id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('transcript', NEW.transcript_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_translation_del AFTER DELETE ON transcript_translations WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'transcript' AND id = OLD.transcript_id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('transcript', OLD.transcript_id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_recording_ins AFTER INSERT ON recordings WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'recording' AND id = NEW.id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('recording', NEW.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_recording_upd AFTER UPDATE ON recordings WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'recording' AND id = NEW.id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('recording', NEW.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_recording_del AFTER DELETE ON recordings WHEN (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'recording' AND id = OLD.id;
      INSERT INTO sync_queue (kind, id, at) VALUES ('recording', OLD.id, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_usage_ins AFTER INSERT ON usage WHEN NEW.origin IS NULL AND (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'usage' AND id = CAST(NEW.id AS TEXT);
      INSERT INTO sync_queue (kind, id, at) VALUES ('usage', CAST(NEW.id AS TEXT), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_usage_upd AFTER UPDATE ON usage WHEN NEW.origin IS NULL AND (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'usage' AND id = CAST(NEW.id AS TEXT);
      INSERT INTO sync_queue (kind, id, at) VALUES ('usage', CAST(NEW.id AS TEXT), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    CREATE TRIGGER sync_usage_del AFTER DELETE ON usage WHEN OLD.origin IS NULL AND (SELECT applying FROM sync_flags) = 0 BEGIN
      DELETE FROM sync_queue WHERE kind = 'usage' AND id = CAST(OLD.id AS TEXT);
      INSERT INTO sync_queue (kind, id, at) VALUES ('usage', CAST(OLD.id AS TEXT), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
    END;
    "#,
    // v5: where a transcript was made, "pc" or "mobile". NULL for transcripts made before this, all on a PC.
    r#"
    ALTER TABLE transcripts ADD COLUMN device TEXT;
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
