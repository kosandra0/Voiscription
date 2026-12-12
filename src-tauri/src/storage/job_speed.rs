//! How long each model took for a second of audio, so that a waiting user sees an estimate. Model names and numbers only.

use std::collections::BTreeMap;
use std::time::Duration;

use rusqlite::{params, OptionalExtension};

use super::db::{now_iso, Db};

const KEY: &str = "job_speed.v1";

/// Model -> ms of work per second of audio.
fn load(db: &Db) -> BTreeMap<String, f64> {
    let json: Option<String> = db.conn().ok().and_then(|c| {
        c.query_row("SELECT value_json FROM app_settings WHERE key = ?1", params![KEY], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    });
    json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// Expected ms for `audio_ms` of audio; `None` until the model has been used once.
pub fn expected_ms(db: &Db, model: &str, audio_ms: i64) -> Option<i64> {
    let speed = *load(db).get(model)?;
    // A request takes a few seconds however short the audio is.
    Some((speed * audio_ms as f64 / 1000.0) as i64 + 2000)
}

/// Remembers how long a part took. Recent parts count most. Very short parts say little about the speed.
pub fn record(db: &Db, model: &str, audio_ms: i64, took: Duration) {
    if audio_ms < 10_000 {
        return;
    }
    let now = took.as_millis().saturating_sub(2000) as f64 / (audio_ms as f64 / 1000.0);
    let mut all = load(db);
    let speed = all.get(model).map_or(now, |old| old * 0.5 + now * 0.5);
    all.insert(model.to_string(), speed);
    let saved = serde_json::to_string(&all).ok().zip(db.conn().ok()).map(|(json, c)| {
        c.execute(
            "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![KEY, json, now_iso()],
        )
    });
    if !matches!(saved, Some(Ok(_))) {
        tracing::warn!("could not store the transcription speed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_estimate_follows_the_measured_speed() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(expected_ms(&db, "gemini/x", 60_000), None);
        record(&db, "gemini/x", 2_000, Duration::from_secs(9));
        assert_eq!(expected_ms(&db, "gemini/x", 60_000), None, "too short to learn from");
        record(&db, "gemini/x", 100_000, Duration::from_secs(22));
        assert_eq!(expected_ms(&db, "gemini/x", 200_000), Some(42_000));
        record(&db, "gemini/x", 100_000, Duration::from_secs(12));
        assert_eq!(expected_ms(&db, "gemini/x", 100_000), Some(17_000));
        assert_eq!(expected_ms(&db, "local/y", 100_000), None);
    }
}
