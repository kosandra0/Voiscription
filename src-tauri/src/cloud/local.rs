//! The local side of cloud sync: what changed (`sync_queue`), the rows that travel, writing what came from the cloud,
//! and safety copies. Audio and file paths never leave the PC.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{AppError, AppResult};
use crate::storage::db::now_iso;
use crate::storage::settings::AppSettings;
use crate::storage::Db;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Transcript {
    pub id: String,
    pub title: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub original_text: String,
    pub enhanced_text: Option<String>,
    pub selected_text_version: String,
    pub detected_language: Option<String>,
    pub provider: String,
    pub model: String,
    pub duration_ms: Option<i64>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub is_favorite: bool,
    pub folder: Option<String>,
    #[serde(default)]
    pub deleted_at: Option<String>,
    /// "pc" or "mobile"; None for transcripts made before this was recorded. Sent as a key in every row (null when
    /// unknown), because one upload must give all rows the same keys.
    #[serde(default)]
    pub device: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Segment {
    pub id: String,
    pub transcript_id: String,
    pub sequence: i64,
    pub text: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub speaker_label: Option<String>,
    pub is_final: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Translation {
    pub transcript_id: String,
    pub language: String,
    pub text: String,
    pub source_text: String,
    pub created_at: String,
}

/// A transcript with everything that travels with it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bundle {
    pub transcript: Transcript,
    pub segments: Vec<Segment>,
    pub translations: Vec<Translation>,
}

impl Bundle {
    /// Whether the cloud accepts it (the limits of `supabase/migrations`).
    pub fn fits(&self) -> bool {
        let t = &self.transcript;
        let long = |s: &str, max: usize| s.len() > max && s.chars().count() > max;
        !(long(&t.title, 1000)
            || long(&t.original_text, 1_000_000)
            || t.enhanced_text.as_deref().is_some_and(|e| long(e, 1_000_000))
            || self.segments.iter().any(|s| long(&s.text, 100_000))
            || self.translations.iter().any(|x| long(&x.text, 1_000_000) || long(&x.source_text, 1_000_000)))
    }

    /// The same content, whenever it was last written.
    fn same(&self, other: &Bundle) -> bool {
        let mut a = self.clone();
        a.transcript.updated_at.clone_from(&other.transcript.updated_at);
        a == *other
    }
}

/// An entry of the recording list. The audio and its path stay on the PC.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Recording {
    pub id: String,
    pub title: String,
    pub format: String,
    pub duration_ms: Option<i64>,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
    pub file_size_bytes: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
    pub is_favorite: bool,
}

/// One row of the statistics.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Usage {
    pub device_id: String,
    pub local_id: i64,
    pub at: String,
    pub source: String,
    pub app: Option<String>,
    pub provider: String,
    pub languages: String,
    pub words: i64,
    pub duration_ms: i64,
    pub translated: bool,
    pub sessions: i64,
}

/// One entry of the queue: something changed here and has not been sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub seq: i64,
    pub kind: String,
    pub id: String,
    pub at: String,
}

/// Times are compared as text in the library, so those from the cloud are written the way this app writes them.
pub fn normal_time(s: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|t| t.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_else(|_| s.to_string())
}

// ---------- small values of the app's settings table ----------

pub fn get_value<T: DeserializeOwned>(db: &Db, key: &str) -> AppResult<Option<T>> {
    let json: Option<String> = db
        .conn()?
        .query_row("SELECT value_json FROM app_settings WHERE key = ?1", params![key], |r| r.get(0))
        .optional()?;
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
}

pub fn set_value<T: Serialize>(db: &Db, key: &str, value: &T) -> AppResult<()> {
    let json = serde_json::to_string(value).map_err(|e| AppError::Internal(e.to_string()))?;
    db.conn()?.execute(
        "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![key, json, now_iso()],
    )?;
    Ok(())
}

pub fn remove_value(db: &Db, key: &str) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
    Ok(())
}

/// This PC, for the statistics rows it sends.
pub fn device_id(db: &Db) -> AppResult<String> {
    if let Some(id) = get_value::<String>(db, "cloud_device")? {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    set_value(db, "cloud_device", &id)?;
    Ok(id)
}

// ---------- the queue ----------

pub fn pending(db: &Db) -> AppResult<Vec<Change>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare("SELECT seq, kind, id, at FROM sync_queue ORDER BY seq")?;
    let rows = stmt.query_map([], |r| Ok(Change { seq: r.get(0)?, kind: r.get(1)?, id: r.get(2)?, at: r.get(3)? }))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn has_pending(db: &Db) -> AppResult<bool> {
    Ok(db.conn()?.query_row("SELECT EXISTS (SELECT 1 FROM sync_queue)", [], |r| r.get(0))?)
}

/// Takes sent changes out. A row changed again meanwhile has a new number and stays.
pub fn done(db: &Db, seqs: &[i64]) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    for seq in seqs {
        tx.execute("DELETE FROM sync_queue WHERE seq = ?1", params![seq])?;
    }
    tx.commit()?;
    Ok(())
}

/// Puts everything on this PC into the queue, for the first upload into an account.
pub fn queue_everything(db: &Db) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    tx.execute_batch(
        "DELETE FROM sync_queue;
         INSERT INTO sync_queue (kind, id, at) SELECT 'transcript', id, updated_at FROM transcripts;
         INSERT INTO sync_queue (kind, id, at) SELECT 'recording', id, updated_at FROM recordings;
         INSERT INTO sync_queue (kind, id, at) SELECT 'usage', CAST(id AS TEXT), at FROM usage WHERE origin IS NULL;",
    )?;
    tx.commit()?;
    Ok(())
}

/// Whether this PC holds anything that syncing would send.
pub fn has_data(db: &Db) -> AppResult<bool> {
    Ok(db.conn()?.query_row(
        "SELECT EXISTS (SELECT 1 FROM transcripts) OR EXISTS (SELECT 1 FROM usage WHERE origin IS NULL)",
        [],
        |r| r.get(0),
    )?)
}

// ---------- reading rows to send ----------

fn bundle_in(conn: &Connection, id: &str) -> AppResult<Option<Bundle>> {
    let transcript = conn
        .query_row(
            "SELECT id, title, source_type, source_id, original_text, enhanced_text, selected_text_version,
                    detected_language, provider, model, duration_ms, status, created_at, updated_at, is_favorite, folder,
                    device
             FROM transcripts WHERE id = ?1",
            params![id],
            |r| {
                Ok(Transcript {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    source_type: r.get(2)?,
                    source_id: r.get(3)?,
                    original_text: r.get(4)?,
                    enhanced_text: r.get(5)?,
                    selected_text_version: r.get(6)?,
                    detected_language: r.get(7)?,
                    provider: r.get(8)?,
                    model: r.get(9)?,
                    duration_ms: r.get(10)?,
                    status: r.get(11)?,
                    created_at: r.get(12)?,
                    updated_at: r.get(13)?,
                    is_favorite: r.get::<_, i64>(14)? != 0,
                    folder: r.get(15)?,
                    deleted_at: None,
                    device: r.get(16)?,
                })
            },
        )
        .optional()?;
    let Some(transcript) = transcript else { return Ok(None) };
    let segments = conn
        .prepare(
            "SELECT id, transcript_id, sequence, text, start_ms, end_ms, speaker_label, is_final
             FROM transcript_segments WHERE transcript_id = ?1 ORDER BY sequence, id",
        )?
        .query_map(params![id], |r| {
            Ok(Segment {
                id: r.get(0)?,
                transcript_id: r.get(1)?,
                sequence: r.get(2)?,
                text: r.get(3)?,
                start_ms: r.get(4)?,
                end_ms: r.get(5)?,
                speaker_label: r.get(6)?,
                is_final: r.get::<_, i64>(7)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let translations = conn
        .prepare(
            "SELECT transcript_id, language, text, source_text, created_at
             FROM transcript_translations WHERE transcript_id = ?1 ORDER BY language",
        )?
        .query_map(params![id], |r| {
            Ok(Translation {
                transcript_id: r.get(0)?,
                language: r.get(1)?,
                text: r.get(2)?,
                source_text: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Bundle { transcript, segments, translations }))
}

pub fn bundle(db: &Db, id: &str) -> AppResult<Option<Bundle>> {
    bundle_in(&*db.conn()?, id)
}

pub fn recording(db: &Db, id: &str) -> AppResult<Option<Recording>> {
    Ok(db
        .conn()?
        .query_row(
            "SELECT id, title, format, duration_ms, sample_rate, channels, file_size_bytes, created_at, updated_at,
                    is_favorite FROM recordings WHERE id = ?1",
            params![id],
            |r| {
                Ok(Recording {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    format: r.get(2)?,
                    duration_ms: r.get(3)?,
                    sample_rate: r.get(4)?,
                    channels: r.get(5)?,
                    file_size_bytes: r.get(6)?,
                    created_at: r.get(7)?,
                    updated_at: r.get(8)?,
                    is_favorite: r.get::<_, i64>(9)? != 0,
                })
            },
        )
        .optional()?)
}

pub fn usage_row(db: &Db, device: &str, id: i64) -> AppResult<Option<Usage>> {
    Ok(db
        .conn()?
        .query_row(
            "SELECT id, at, source, app, provider, languages, words, duration_ms, translated, sessions
             FROM usage WHERE id = ?1 AND origin IS NULL",
            params![id],
            |r| {
                Ok(Usage {
                    device_id: device.to_string(),
                    local_id: r.get(0)?,
                    at: r.get(1)?,
                    source: r.get(2)?,
                    app: r.get(3)?,
                    provider: r.get(4)?,
                    languages: r.get(5)?,
                    words: r.get(6)?,
                    duration_ms: r.get(7)?,
                    translated: r.get::<_, i64>(8)? != 0,
                    sessions: r.get(9)?,
                })
            },
        )
        .optional()?)
}

// ---------- writing what came from the cloud ----------

/// Runs `write` in one transaction in which the triggers note nothing.
fn quietly<T>(db: &Db, write: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    tx.execute("UPDATE sync_flags SET applying = 1", [])?;
    let out = write(&tx)?;
    tx.execute("UPDATE sync_flags SET applying = 0", [])?;
    tx.commit()?;
    Ok(out)
}

fn drop_transcript(conn: &Connection, id: &str) -> AppResult<usize> {
    conn.execute("DELETE FROM transcript_segments WHERE transcript_id = ?1", params![id])?;
    conn.execute("DELETE FROM transcript_translations WHERE transcript_id = ?1", params![id])?;
    Ok(conn.execute("DELETE FROM transcripts WHERE id = ?1", params![id])?)
}

fn write_bundle(conn: &Connection, b: &Bundle) -> AppResult<()> {
    let t = &b.transcript;
    // The source path is only known on the PC the file is on, so it is left as it is.
    conn.execute(
        "INSERT INTO transcripts (id, title, source_type, source_id, original_text, enhanced_text,
             selected_text_version, detected_language, provider, model, duration_ms, status, created_at, updated_at,
             is_favorite, folder, device)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
         ON CONFLICT(id) DO UPDATE SET title = ?2, source_type = ?3, source_id = ?4, original_text = ?5,
             enhanced_text = ?6, selected_text_version = ?7, detected_language = ?8, provider = ?9, model = ?10,
             duration_ms = ?11, status = ?12, created_at = ?13, updated_at = ?14, is_favorite = ?15, folder = ?16,
             device = COALESCE(?17, device)",
        params![
            t.id,
            t.title,
            t.source_type,
            t.source_id,
            t.original_text,
            t.enhanced_text,
            t.selected_text_version,
            t.detected_language,
            t.provider,
            t.model,
            t.duration_ms,
            t.status,
            t.created_at,
            t.updated_at,
            t.is_favorite,
            t.folder,
            t.device
        ],
    )?;
    conn.execute("DELETE FROM transcript_segments WHERE transcript_id = ?1", params![t.id])?;
    conn.execute("DELETE FROM transcript_translations WHERE transcript_id = ?1", params![t.id])?;
    for s in &b.segments {
        conn.execute(
            "INSERT OR REPLACE INTO transcript_segments
                 (id, transcript_id, sequence, text, start_ms, end_ms, speaker_label, is_final)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![s.id, t.id, s.sequence, s.text, s.start_ms, s.end_ms, s.speaker_label, s.is_final],
        )?;
    }
    for x in &b.translations {
        conn.execute(
            "INSERT OR REPLACE INTO transcript_translations (transcript_id, language, text, source_text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![t.id, x.language, x.text, x.source_text, x.created_at],
        )?;
    }
    Ok(())
}

/// Writes transcripts that came from the cloud, and removes those deleted elsewhere. A change made here after the
/// cloud's version stays and is sent next. Returns how many transcripts differ now.
pub fn apply(db: &Db, incoming: &[Bundle]) -> AppResult<usize> {
    quietly(db, |conn| {
        let mut changed = 0;
        for remote in incoming {
            let mut remote = remote.clone();
            let t = &mut remote.transcript;
            t.created_at = normal_time(&t.created_at);
            t.updated_at = normal_time(&t.updated_at);
            for x in &mut remote.translations {
                x.created_at = normal_time(&x.created_at);
            }
            remote.segments.sort_by(|a, b| (a.sequence, &a.id).cmp(&(b.sequence, &b.id)));
            remote.translations.sort_by(|a, b| a.language.cmp(&b.language));
            let id = remote.transcript.id.clone();
            let waiting: Option<String> = conn
                .query_row("SELECT at FROM sync_queue WHERE kind = 'transcript' AND id = ?1", params![id], |r| r.get(0))
                .optional()?;
            if waiting.is_some_and(|at| at > remote.transcript.updated_at) {
                continue;
            }
            conn.execute("DELETE FROM sync_queue WHERE kind = 'transcript' AND id = ?1", params![id])?;
            if remote.transcript.deleted_at.is_some() {
                changed += drop_transcript(conn, &id)?;
            } else if !bundle_in(conn, &id)?.is_some_and(|here| here.same(&remote)) {
                write_bundle(conn, &remote)?;
                changed += 1;
            }
        }
        Ok(changed)
    })
}

/// Adds the statistics of the user's other PCs.
pub fn apply_usage(db: &Db, rows: &[Usage]) -> AppResult<()> {
    quietly(db, |conn| {
        for u in rows {
            conn.execute(
                "INSERT INTO usage (at, source, app, provider, languages, words, duration_ms, translated, sessions,
                     origin, origin_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(origin, origin_id) WHERE origin IS NOT NULL DO UPDATE SET at = ?1, source = ?2, app = ?3,
                     provider = ?4, languages = ?5, words = ?6, duration_ms = ?7, translated = ?8, sessions = ?9",
                params![
                    normal_time(&u.at),
                    u.source,
                    u.app,
                    u.provider,
                    u.languages,
                    u.words,
                    u.duration_ms,
                    u.translated,
                    u.sessions,
                    u.device_id,
                    u.local_id
                ],
            )?;
        }
        Ok(())
    })
}

/// Removes the transcripts and statistics of this PC so that an account's data can take their place. Recordings and
/// their audio files are not touched. Take a safety copy first.
pub fn clear_synced(db: &Db) -> AppResult<()> {
    quietly(db, |conn| {
        conn.execute_batch(
            "DELETE FROM transcript_segments; DELETE FROM transcript_translations; DELETE FROM transcripts;
             DELETE FROM usage; DELETE FROM sync_queue;
             DELETE FROM app_settings WHERE key IN ('learned.v1', 'learned_agreed');",
        )?;
        Ok(())
    })
}

// ---------- safety copies ----------

/// A new file name in `dir` for a safety copy. Existing copies are never overwritten.
pub fn backup_path(dir: &Path, what: &str, extension: &str) -> AppResult<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let mut path = dir.join(format!("{what}_{stamp}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{what}_{stamp}_{n}.{extension}"));
        n += 1;
    }
    Ok(path)
}

/// A whole copy of the database.
pub fn backup_database(db: &Db, dir: &Path, what: &str) -> AppResult<PathBuf> {
    let path = backup_path(dir, what, "db")?;
    db.conn()?.execute("VACUUM INTO ?1", params![path.to_string_lossy()])?;
    Ok(path)
}

// ---------- settings that make sense on every PC ----------

/// Not synced: devices, folders, shortcuts, the choice of AI services (they need the keys on that PC) and speed.
const PORTABLE: &[(&str, &[&str])] = &[
    (
        "appearance",
        &[
            "theme",
            "accent",
            "cornerRadius",
            "windowRadius",
            "titleBar",
            "sidebarCollapsed",
            "density",
            "animations",
            "animationSpeed",
            "fontScale",
            "fontFamily",
            "translucent",
        ],
    ),
    (
        "voice",
        &[
            "insertionMode",
            "language",
            "vocabulary",
            "sounds",
            "saveHistory",
            "smartFormat",
            "correction",
            "translateTo",
            "script",
            "idleStopMinutes",
            "listenAgain",
            "careful",
            "learn",
            "cancelTypes",
        ],
    ),
    ("media", &["translateTo", "script", "correct", "speakers"]),
    // The name and picture follow the user to every PC. The picture is capped (storage/settings.rs) so the row stays
    // far below the 100,000 characters the account allows for settings.
    ("general", &["statistics", "profileName", "profilePicture"]),
];

pub fn portable(settings: &AppSettings) -> Value {
    let all = serde_json::to_value(settings).unwrap_or(Value::Null);
    let mut out = json!({});
    for (group, keys) in PORTABLE {
        for key in *keys {
            if !all[*group][*key].is_null() {
                out[*group][*key] = all[*group][*key].clone();
            }
        }
    }
    out
}

/// `settings` with the portable values of the account. Anything else in `from` is ignored.
pub fn with_portable(settings: &AppSettings, from: &Value) -> AppSettings {
    let mut all = serde_json::to_value(settings).unwrap_or(Value::Null);
    for (group, keys) in PORTABLE {
        for key in *keys {
            if !from[*group][*key].is_null() {
                all[*group][*key] = from[*group][*key].clone();
            }
        }
    }
    serde_json::from_value::<AppSettings>(all).map(AppSettings::sanitized).unwrap_or_else(|_| settings.clone())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::storage::transcripts::{self, NewSegment, NewTranscript};

    pub fn sample(db: &Db, title: &str) -> String {
        transcripts::insert_completed(
            db,
            &NewTranscript {
                title: title.into(),
                source_type: "file".into(),
                source_id: None,
                source_path: Some("C:/media/private.mp3".into()),
                text: "hello world".into(),
                detected_language: Some("en".into()),
                provider: "openai".into(),
                model: "m".into(),
                duration_ms: Some(4000),
                segments: vec![NewSegment {
                    text: "hello world".into(),
                    start_ms: Some(0),
                    end_ms: Some(1),
                    speaker: None,
                }],
            },
        )
        .unwrap()
    }

    fn queued(db: &Db) -> Vec<(String, String)> {
        pending(db).unwrap().into_iter().map(|c| (c.kind, c.id)).collect()
    }

    #[test]
    fn every_change_is_noted_once() {
        let db = Db::open_in_memory().unwrap();
        let id = sample(&db, "A");
        assert_eq!(queued(&db), [("transcript".to_string(), id.clone())]);
        done(&db, &[pending(&db).unwrap()[0].seq]).unwrap();
        assert!(!has_pending(&db).unwrap());
        transcripts::set_favorite(&db, &id, true).unwrap();
        let first = pending(&db).unwrap();
        transcripts::rename(&db, &id, "B").unwrap();
        // Changed again while being sent: the older number does not remove the newer change.
        done(&db, &[first[0].seq]).unwrap();
        assert_eq!(queued(&db).len(), 1);
        transcripts::delete(&db, &id).unwrap();
        assert_eq!(queued(&db), [("transcript".to_string(), id.clone())]);
        assert!(bundle(&db, &id).unwrap().is_none());
    }

    #[test]
    fn what_comes_from_the_cloud_is_written_without_being_sent_back() {
        let db = Db::open_in_memory().unwrap();
        let id = sample(&db, "A");
        let mut remote = bundle(&db, &id).unwrap().unwrap();
        assert!(!serde_json::to_string(&remote).unwrap().contains("private.mp3"), "paths never leave the PC");
        done(&db, &[pending(&db).unwrap()[0].seq]).unwrap();
        // The same content again changes nothing.
        assert_eq!(apply(&db, std::slice::from_ref(&remote)).unwrap(), 0);
        remote.transcript.title = "From another PC".into();
        remote.transcript.updated_at = "2999-01-01T00:00:00+00:00".into();
        assert_eq!(apply(&db, std::slice::from_ref(&remote)).unwrap(), 1);
        let here = transcripts::get(&db, &id).unwrap();
        assert_eq!(here.title, "From another PC");
        assert_eq!(here.updated_at, "2999-01-01T00:00:00.000Z");
        assert_eq!(here.source_path.as_deref(), Some("C:/media/private.mp3"));
        assert!(!has_pending(&db).unwrap());
        // A newer change made here wins over an older one from the cloud.
        transcripts::rename(&db, &id, "Mine").unwrap();
        remote.transcript.updated_at = "2000-01-01T00:00:00Z".into();
        assert_eq!(apply(&db, std::slice::from_ref(&remote)).unwrap(), 0);
        assert_eq!(transcripts::get(&db, &id).unwrap().title, "Mine");
        // Deleted elsewhere.
        remote.transcript.updated_at = "2999-01-01T00:00:00Z".into();
        remote.transcript.deleted_at = Some(remote.transcript.updated_at.clone());
        assert_eq!(apply(&db, std::slice::from_ref(&remote)).unwrap(), 1);
        assert!(bundle(&db, &id).unwrap().is_none());
        assert!(!has_pending(&db).unwrap());
    }

    #[test]
    fn statistics_of_another_pc_are_added_once_and_not_sent() {
        let db = Db::open_in_memory().unwrap();
        let row = Usage {
            device_id: "other".into(),
            local_id: 7,
            at: "2026-01-02T03:04:05+00:00".into(),
            source: "file".into(),
            app: None,
            provider: "openai".into(),
            languages: "en".into(),
            words: 10,
            duration_ms: 5,
            translated: false,
            sessions: 1,
        };
        apply_usage(&db, std::slice::from_ref(&row)).unwrap();
        apply_usage(&db, &[Usage { words: 12, ..row }]).unwrap();
        let (n, words): (i64, i64) = db
            .conn()
            .unwrap()
            .query_row("SELECT COUNT(*), SUM(words) FROM usage", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((n, words), (1, 12));
        assert!(!has_pending(&db).unwrap() && !has_data(&db).unwrap());
    }

    #[test]
    fn a_safety_copy_comes_before_replacing_and_the_first_upload_takes_everything() {
        let db = Db::open_in_memory().unwrap();
        let id = sample(&db, "A");
        done(&db, &[pending(&db).unwrap()[0].seq]).unwrap();
        queue_everything(&db).unwrap();
        assert_eq!(queued(&db), [("transcript".to_string(), id.clone())]);
        let dir = tempfile::tempdir().unwrap();
        let first = backup_database(&db, dir.path(), "before").unwrap();
        let second = backup_database(&db, dir.path(), "before").unwrap();
        assert_ne!(first, second);
        clear_synced(&db).unwrap();
        assert!(!has_data(&db).unwrap() && !has_pending(&db).unwrap());
        let copy = Db::open(&first).unwrap();
        assert_eq!(transcripts::get(&copy, &id).unwrap().title, "A");
    }

    #[test]
    fn only_settings_for_every_pc_travel() {
        let mut mine = AppSettings::default();
        mine.appearance.theme = "light".into();
        mine.voice.shortcuts.toggle = "Ctrl+Alt+Q".into();
        mine.audio.input_device_id = Some("my-mic".into());
        mine.media.ffmpeg_dir = Some("C:/tools".into());
        mine.general.profile_name = "Asha".into();
        mine.general.profile_picture = "data:image/jpeg;base64,/9j/4AAQSkZJRg==".into();
        let sent = portable(&mine);
        let text = sent.to_string();
        for private in ["my-mic", "C:/tools", "Ctrl+Alt+Q", "shortcuts", "runAsAdmin", "ai"] {
            assert!(!text.contains(&format!("\"{private}\"")), "{private}");
        }
        let other = with_portable(&AppSettings::default(), &sent);
        assert_eq!(other.appearance.theme, "light");
        assert_eq!(other.general.profile_name, "Asha", "the display name travels to the other PC");
        assert_eq!(other.general.profile_picture, "data:image/jpeg;base64,/9j/4AAQSkZJRg==", "so does the picture");
        assert_eq!(other.voice.shortcuts, AppSettings::default().voice.shortcuts);
        assert_eq!(portable(&other), sent);
    }
}
