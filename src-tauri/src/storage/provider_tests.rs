//! Result of the last "Test connection" per provider, so the UI can tell "key saved" apart from
//! "connection tested" and "last test failed" across restarts. Non-secret: provider id, time,
//! a user-facing message and the model IDs the provider listed. Stored in `app_settings`.

use std::collections::BTreeMap;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::db::{now_iso, Db};
use crate::error::{AppError, AppResult};

const KEY: &str = "provider_tests.v1";
/// Upper bound on stored model IDs per provider (lists are short; this only guards the DB).
const MAX_MODELS: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StoredModel {
    pub id: String,
    pub uses: Vec<String>,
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
    let conn = db.conn()?;
    let json: Option<String> =
        conn.query_row("SELECT value_json FROM app_settings WHERE key = ?1", params![KEY], |r| r.get(0)).optional()?;
    // A damaged record only loses test history, never settings: fall back to empty.
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

fn save_all(db: &Db, all: &BTreeMap<String, ProviderTestRecord>) -> AppResult<()> {
    let json = serde_json::to_string(all).map_err(|e| AppError::Internal(e.to_string()))?;
    db.conn()?.execute(
        "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![KEY, json, now_iso()],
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_survive_reload_and_clear_is_per_provider() {
        let db = Db::open_in_memory().unwrap();
        assert!(load_all(&db).unwrap().is_empty());
        let m = StoredModel { id: "m1".into(), uses: vec!["text".into()] };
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
