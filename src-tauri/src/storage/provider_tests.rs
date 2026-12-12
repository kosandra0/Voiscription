//! Result of the last "Test connection" per provider, so the UI can tell "key saved" apart from
//! "connection tested" and "last test failed" across restarts. Non-secret: provider id, time,
//! a user-facing message and the model IDs the provider listed. Stored in `app_settings`.

use std::collections::BTreeMap;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::db::{now_iso, Db};
use crate::error::{AppError, AppResult};

const KEY: &str = "provider_tests.v1";
const LIVE_KEY: &str = "provider_live.v1";
/// Upper bound on stored model IDs per provider (lists are short; this only guards the DB).
const MAX_MODELS: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoredModel {
    pub id: String,
    pub uses: Vec<String>,
    #[serde(default)]
    pub free: bool,
}

/// What live sessions with the current key have proved, each with its own time. A failure does not erase the time of
/// an earlier success.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveRecord {
    pub model: String,
    /// The provider confirmed a live session (no audio needed).
    pub session_ok_at: Option<String>,
    /// A dictation returned recognised text.
    pub speech_ok_at: Option<String>,
    /// The latest attempt failed; cleared by the next success.
    pub error_at: Option<String>,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTestRecord {
    pub ok: bool,
    /// RFC 3339 UTC time of the test.
    pub at: String,
    /// Error shown to the user when the test failed (never contains the key).
    pub message: Option<String>,
    #[serde(default)]
    pub models: Vec<StoredModel>,
}

impl ProviderTestRecord {
    pub fn success(models: Vec<StoredModel>) -> Self {
        let mut models = models;
        models.truncate(MAX_MODELS);
        ProviderTestRecord { ok: true, at: now_iso(), message: None, models }
    }

    pub fn failure(message: String) -> Self {
        ProviderTestRecord { ok: false, at: now_iso(), message: Some(message), models: Vec::new() }
    }
}

pub fn load_all(db: &Db) -> AppResult<BTreeMap<String, ProviderTestRecord>> {
    let mut all: BTreeMap<String, ProviderTestRecord> = load_map(db, KEY)?;
    // Lists saved by earlier versions still contain models this app cannot use.
    if let Some(r) = all.get_mut("gemini") {
        for m in r.models.iter_mut().filter(|m| crate::transcription::gemini::unsuitable(&m.id)) {
            m.uses.clear();
        }
    }
    Ok(all)
}

pub fn load_live(db: &Db) -> AppResult<BTreeMap<String, LiveRecord>> {
    load_map(db, LIVE_KEY)
}

/// Updates the live record from a finished session or session test.
pub fn record_live(db: &Db, diag: &crate::transcription::session::LiveDiagnostics, got_text: bool) -> AppResult<()> {
    let mut all = load_live(db)?;
    let r = all.entry(diag.provider.clone()).or_default();
    if r.model != diag.model {
        // Success with another model says nothing about this one.
        *r = LiveRecord { model: diag.model.clone(), ..Default::default() };
    }
    let now = now_iso();
    if diag.setup_confirmed {
        r.session_ok_at = Some(now.clone());
    }
    if got_text {
        r.speech_ok_at = Some(now.clone());
    }
    r.error = diag.error.clone();
    r.error_at = r.error.is_some().then_some(now);
    save_map(db, LIVE_KEY, &all)
}

fn load_map<T: serde::de::DeserializeOwned>(db: &Db, key: &str) -> AppResult<BTreeMap<String, T>> {
    let conn = db.conn()?;
    let json: Option<String> =
        conn.query_row("SELECT value_json FROM app_settings WHERE key = ?1", params![key], |r| r.get(0)).optional()?;
    // A damaged record only loses test history, never settings: fall back to empty.
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

fn save_all(db: &Db, all: &BTreeMap<String, ProviderTestRecord>) -> AppResult<()> {
    save_map(db, KEY, all)
}

fn save_map<T: Serialize>(db: &Db, key: &str, all: &BTreeMap<String, T>) -> AppResult<()> {
    let json = serde_json::to_string(all).map_err(|e| AppError::Internal(e.to_string()))?;
    db.conn()?.execute(
        "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![key, json, now_iso()],
    )?;
    Ok(())
}

pub fn record(db: &Db, provider: &str, rec: ProviderTestRecord) -> AppResult<()> {
    let mut all = load_all(db)?;
    all.insert(provider.to_string(), rec);
    save_all(db, &all)
}

/// Forgets the test result, e.g. when the key is replaced or removed.
pub fn clear(db: &Db, provider: &str) -> AppResult<()> {
    let mut all = load_all(db)?;
    if all.remove(provider).is_some() {
        save_all(db, &all)?;
    }
    let mut live = load_live(db)?;
    if live.remove(provider).is_some() {
        save_map(db, LIVE_KEY, &live)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_survive_reload_and_clear_is_per_provider() {
        let db = Db::open_in_memory().unwrap();
        assert!(load_all(&db).unwrap().is_empty());
        let m = StoredModel { id: "m1".into(), uses: vec!["text".into()], free: false };
        record(&db, "openai", ProviderTestRecord::success(vec![m.clone()])).unwrap();
        record(&db, "gemini", ProviderTestRecord::failure("The API key was rejected.".into())).unwrap();
        let all = load_all(&db).unwrap();
        assert!(all["openai"].ok);
        assert_eq!(all["openai"].models, vec![m]);
        assert!(!all["gemini"].ok);
        assert_eq!(all["gemini"].message.as_deref(), Some("The API key was rejected."));
        clear(&db, "openai").unwrap();
        let all = load_all(&db).unwrap();
        assert!(!all.contains_key("openai"));
        assert!(all.contains_key("gemini"));
    }

    #[test]
    fn live_levels_are_recorded_separately_and_cleared_with_the_key() {
        use crate::transcription::session::LiveDiagnostics;
        let db = Db::open_in_memory().unwrap();
        let mut d = LiveDiagnostics::new("gemini", "m1", "session test (no audio)", 16_000);
        d.setup_confirmed = true;
        record_live(&db, &d, false).unwrap();
        let r = load_live(&db).unwrap()["gemini"].clone();
        assert!(r.session_ok_at.is_some() && r.speech_ok_at.is_none(), "a handshake does not prove speech");
        let mut bad = LiveDiagnostics::new("gemini", "m1", "dictation", 16_000);
        bad.fail("quota", "Quota reached");
        record_live(&db, &bad, false).unwrap();
        let r = load_live(&db).unwrap()["gemini"].clone();
        assert!(r.session_ok_at.is_some() && r.error.as_deref() == Some("Quota reached"));
        d.model = "m2".into();
        d.setup_confirmed = false;
        record_live(&db, &d, false).unwrap();
        assert!(load_live(&db).unwrap()["gemini"].session_ok_at.is_none(), "another model starts again");
        clear(&db, "gemini").unwrap();
        assert!(load_live(&db).unwrap().is_empty());
    }

    #[test]
    fn damaged_record_reads_as_empty() {
        let db = Db::open_in_memory().unwrap();
        db.conn()
            .unwrap()
            .execute(
                "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, 'not json', 'x')",
                params![KEY],
            )
            .unwrap();
        assert!(load_all(&db).unwrap().is_empty());
    }
}
