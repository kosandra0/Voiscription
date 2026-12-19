//! Transcripts and their segments. The original text is always preserved; enhanced text is a
//! separate version the user explicitly selects or reverts.

use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::db::{new_id, now_iso, Db};
use super::recordings::{escape_like, validate_title};
use crate::error::{AppError, AppResult};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub id: String,
    pub sequence: i64,
    pub text: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub speaker: Option<String>,
    pub is_final: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSummary {
    pub id: String,
    pub title: String,
    pub source_type: String,
    pub preview: String,
    pub provider: String,
    pub model: String,
    pub duration_ms: Option<i64>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub is_favorite: bool,
    pub has_enhanced: bool,
    pub folder: Option<String>,
    /// ISO 639-1 codes: named by the provider, otherwise estimated from the text on this PC.
    pub languages: Vec<String>,
    /// "pc" or "mobile"; None when made before transcripts were tagged.
    pub device: Option<String>,
}

/// The transcript in another language, next to the original.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Translation {
    pub language: String,
    pub text: String,
    /// The transcript was edited after it was translated.
    pub outdated: bool,
    pub created_at: String,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptDetail {
    pub id: String,
    pub title: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub source_path: Option<String>,
    pub original_text: String,
    pub enhanced_text: Option<String>,
    pub selected_text_version: String,
    pub detected_language: Option<String>,
    pub languages: Vec<String>,
    pub provider: String,
    pub model: String,
    pub duration_ms: Option<i64>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub is_favorite: bool,
    pub folder: Option<String>,
    pub device: Option<String>,
    pub segments: Vec<Segment>,
    pub translations: Vec<Translation>,
    /// True when at least one segment carries real provider timestamps (enables SRT/VTT).
    pub has_timestamps: bool,
}

impl TranscriptDetail {
    pub fn selected_text(&self) -> &str {
        match (&*self.selected_text_version, &self.enhanced_text) {
            (version, Some(e)) if version != "original" => e,
            _ => &self.original_text,
        }
    }
}

pub struct NewTranscript {
    pub title: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub source_path: Option<String>,
    pub text: String,
    pub detected_language: Option<String>,
    pub provider: String,
    pub model: String,
    pub duration_ms: Option<i64>,
    pub segments: Vec<NewSegment>,
}

#[derive(Clone, Debug)]
pub struct NewSegment {
    pub text: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub speaker: Option<String>,
}

/// Inserts a completed transcript and its segments in one transaction.
pub fn insert_completed(db: &Db, t: &NewTranscript) -> AppResult<String> {
    let id = new_id();
    let now = now_iso();
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO transcripts (id, title, source_type, source_id, source_path, original_text, detected_language,
            provider, model, duration_ms, status, created_at, updated_at, device)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'completed', ?11, ?11, ?12)",
        params![
            id,
            t.title,
            t.source_type,
            t.source_id,
            t.source_path,
            t.text,
            t.detected_language,
            t.provider,
            t.model,
            t.duration_ms,
            now,
            crate::DEVICE
        ],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO transcript_segments (id, transcript_id, sequence, text, start_ms, end_ms, speaker_label, is_final)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)",
        )?;
        for (i, s) in t.segments.iter().enumerate() {
            stmt.execute(params![new_id(), id, i as i64, s.text, s.start_ms, s.end_ms, s.speaker])?;
        }
    }
    tx.commit()?;
    Ok(id)
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct ListFilter {
    pub query: String,
    /// "" | "dictation" | "recording" | "file"
    pub source_type: String,
    /// Empty = any
    pub provider: String,
    /// Only transcripts made at or after this time (UTC, as stored). Empty = any
    pub since: String,
    pub favorites_only: bool,
    pub folder: Option<String>,
    /// "newest" | "oldest" | "title"
    pub sort: String,
    pub limit: i64,
    pub offset: i64,
}

/// Gemini names no language for files, so what was saved with those transcripts was worked out from the text. Build 8
/// and 9 took Hindi in English letters for Spanish or Indonesian; working it out again corrects the label.
pub(super) fn language_is_estimate(provider: &str, source_type: &str) -> bool {
    provider == "gemini" && source_type != "dictation"
}

fn summary_from_row(r: &Row) -> rusqlite::Result<TranscriptSummary> {
    let selected: String = r.get("selected_text_version")?;
    let original: String = r.get("original_text")?;
    let enhanced: Option<String> = r.get("enhanced_text")?;
    let text = if selected == "enhanced" { enhanced.clone().unwrap_or(original) } else { original };
    let language: Option<String> = r.get("detected_language")?;
    let source_type: String = r.get("source_type")?;
    let provider: String = r.get("provider")?;
    let sample: Option<String> = r.get("language_sample")?;
    let languages = crate::language::of_transcript(
        language.as_deref(),
        sample.as_deref().unwrap_or(&text),
        language_is_estimate(&provider, &source_type),
    );
    let preview: String = text.chars().take(220).collect();
    Ok(TranscriptSummary {
        id: r.get("id")?,
        title: r.get("title")?,
        source_type,
        preview,
        provider,
        model: r.get("model")?,
        duration_ms: r.get("duration_ms")?,
        status: r.get("status")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        is_favorite: r.get::<_, i64>("is_favorite")? != 0,
        has_enhanced: enhanced.is_some(),
        folder: r.get("folder")?,
        languages,
        device: r.get("device")?,
    })
}

pub fn list(db: &Db, f: &ListFilter) -> AppResult<Vec<TranscriptSummary>> {
    let conn = db.conn()?;
    let order = match f.sort.as_str() {
        "oldest" => "created_at ASC",
        "title" => "title COLLATE NOCASE ASC",
        _ => "created_at DESC",
    };
    let q = f.query.trim();
    let pattern = if q.is_empty() { String::new() } else { format!("%{}%", escape_like(q)) };
    let sql = format!(
        "SELECT id, title, source_type, provider, model, duration_ms, status, created_at, updated_at, is_favorite,
                folder, device, selected_text_version, detected_language,
                substr(original_text, 1, 600) AS original_text,
                substr(enhanced_text, 1, 600) AS enhanced_text,
                CASE WHEN provider = 'gemini' AND source_type <> 'dictation' THEN substr(original_text, 1, 4000) END
                  AS language_sample
         FROM transcripts
         WHERE (?1 = '' OR title LIKE ?1 ESCAPE '\\' OR original_text LIKE ?1 ESCAPE '\\' OR enhanced_text LIKE ?1 ESCAPE '\\')
           AND (?2 = '' OR source_type = ?2)
           AND (?3 = '' OR provider = ?3)
           AND (?4 = 0 OR is_favorite = 1)
           AND (?5 IS NULL OR folder = ?5)
           AND (?8 = '' OR created_at >= ?8)
         ORDER BY {order} LIMIT ?6 OFFSET ?7"
    );
    let limit = if f.limit <= 0 { 50 } else { f.limit.min(200) };
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        params![
            pattern,
            f.source_type,
            f.provider,
            f.favorites_only as i64,
            f.folder,
            limit,
            f.offset.max(0),
            f.since.trim()
        ],
        summary_from_row,
    )?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Every provider that made a transcript.
pub fn providers(db: &Db) -> AppResult<Vec<String>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare("SELECT DISTINCT provider FROM transcripts ORDER BY provider")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(db: &Db, id: &str) -> AppResult<TranscriptDetail> {
    let conn = db.conn()?;
    let mut detail = conn
        .query_row("SELECT * FROM transcripts WHERE id = ?1", params![id], |r| {
            Ok(TranscriptDetail {
                id: r.get("id")?,
                title: r.get("title")?,
                source_type: r.get("source_type")?,
                source_id: r.get("source_id")?,
                source_path: r.get("source_path")?,
                original_text: r.get("original_text")?,
                enhanced_text: r.get("enhanced_text")?,
                selected_text_version: r.get("selected_text_version")?,
                detected_language: r.get("detected_language")?,
                languages: Vec::new(),
                provider: r.get("provider")?,
                model: r.get("model")?,
                duration_ms: r.get("duration_ms")?,
                status: r.get("status")?,
                created_at: r.get("created_at")?,
                updated_at: r.get("updated_at")?,
                is_favorite: r.get::<_, i64>("is_favorite")? != 0,
                folder: r.get("folder")?,
                device: r.get("device")?,
                segments: Vec::new(),
                translations: Vec::new(),
                has_timestamps: false,
            })
        })
        .optional()?
        .ok_or_else(|| AppError::NotFound("Transcript not found".into()))?;
    let mut stmt = conn.prepare(
        "SELECT id, sequence, text, start_ms, end_ms, speaker_label, is_final FROM transcript_segments
         WHERE transcript_id = ?1 ORDER BY sequence ASC",
    )?;
    let segs = stmt.query_map(params![id], |r| {
        Ok(Segment {
            id: r.get(0)?,
            sequence: r.get(1)?,
            text: r.get(2)?,
            start_ms: r.get(3)?,
            end_ms: r.get(4)?,
            speaker: r.get(5)?,
            is_final: r.get::<_, i64>(6)? != 0,
        })
    })?;
    detail.segments = segs.collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT language, text, source_text, created_at FROM transcript_translations
         WHERE transcript_id = ?1 ORDER BY created_at",
    )?;
    let translations = stmt.query_map(params![id], |r| {
        let of: String = r.get(2)?;
        Ok(Translation {
            language: r.get(0)?,
            text: r.get(1)?,
            outdated: of != detail.original_text && Some(&of) != detail.enhanced_text.as_ref(),
            created_at: r.get(3)?,
        })
    })?;
    let translations = translations.collect::<Result<Vec<_>, _>>()?;
    detail.translations = translations;
    detail.languages = crate::language::of_transcript(
        detail.detected_language.as_deref(),
        &detail.original_text,
        language_is_estimate(&detail.provider, &detail.source_type),
    );
    detail.has_timestamps =
        !detail.segments.is_empty() && detail.segments.iter().all(|s| s.start_ms.is_some() && s.end_ms.is_some());
    Ok(detail)
}

const MAX_TEXT_CHARS: usize = 5_000_000;

/// Stored like a translation: the original words in English letters.
pub const LATIN: &str = "latin";

/// Saves a translation of `source`; an earlier one in the same language is replaced.
pub fn save_translation(db: &Db, id: &str, language: &str, source: &str, text: &str) -> AppResult<()> {
    db.conn()?.execute(
        "INSERT INTO transcript_translations (transcript_id, language, text, source_text, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (transcript_id, language) DO UPDATE SET
           text = excluded.text, source_text = excluded.source_text, created_at = excluded.created_at",
        params![id, language, text, source, now_iso()],
    )?;
    Ok(())
}

/// Saves an edited translation.
pub fn update_translation(db: &Db, id: &str, language: &str, text: &str) -> AppResult<()> {
    if text.len() > MAX_TEXT_CHARS {
        return Err(AppError::Validation("Transcript is too large".into()));
    }
    let n = db.conn()?.execute(
        "UPDATE transcript_translations SET text = ?3 WHERE transcript_id = ?1 AND language = ?2",
        params![id, language, text],
    )?;
    if n == 0 {
        return Err(AppError::NotFound("Translation not found".into()));
    }
    Ok(())
}

/// The newest transcript made from each recording.
pub fn of_recordings(db: &Db) -> AppResult<std::collections::HashMap<String, String>> {
    let conn = db.conn()?;
    let mut stmt = conn.prepare(
        "SELECT source_id, id FROM transcripts WHERE source_type = 'recording' AND source_id IS NOT NULL
         ORDER BY created_at",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn delete_translation(db: &Db, id: &str, language: &str) -> AppResult<()> {
    db.conn()?.execute(
        "DELETE FROM transcript_translations WHERE transcript_id = ?1 AND language = ?2",
        params![id, language],
    )?;
    Ok(())
}

/// Autosave of the editor. `version` is "original" or "enhanced".
pub fn update_text(db: &Db, id: &str, version: &str, text: &str) -> AppResult<()> {
    if text.len() > MAX_TEXT_CHARS {
        return Err(AppError::Validation("Transcript is too large".into()));
    }
    let col = match version {
        "original" => "original_text",
        "enhanced" => "enhanced_text",
        _ => return Err(AppError::Validation("Unknown text version".into())),
    };
    let n = db.conn()?.execute(
        &format!("UPDATE transcripts SET {col} = ?2, updated_at = ?3 WHERE id = ?1"),
        params![id, text, now_iso()],
    )?;
    if n == 0 {
        return Err(AppError::NotFound("Transcript not found".into()));
    }
    Ok(())
}

/// Stores an accepted enhancement and selects it. The original text is untouched.
pub fn accept_enhanced(db: &Db, id: &str, text: &str) -> AppResult<()> {
    if text.len() > MAX_TEXT_CHARS {
        return Err(AppError::Validation("Text is too large".into()));
    }
    let n = db.conn()?.execute(
        "UPDATE transcripts SET enhanced_text = ?2, selected_text_version = 'enhanced', updated_at = ?3 WHERE id = ?1",
        params![id, text, now_iso()],
    )?;
    if n == 0 {
        return Err(AppError::NotFound("Transcript not found".into()));
    }
    Ok(())
}

pub fn select_version(db: &Db, id: &str, version: &str) -> AppResult<()> {
    if version != "original" && version != "enhanced" {
        return Err(AppError::Validation("Unknown text version".into()));
    }
    let conn = db.conn()?;
    if version == "enhanced" {
        let has: Option<Option<String>> = conn
            .query_row("SELECT enhanced_text FROM transcripts WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?;
        match has {
            None => return Err(AppError::NotFound("Transcript not found".into())),
            Some(None) => return Err(AppError::Validation("This transcript has no enhanced version".into())),
            _ => {}
        }
    }
    conn.execute(
        "UPDATE transcripts SET selected_text_version = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, version, now_iso()],
    )?;
    Ok(())
}

pub fn rename(db: &Db, id: &str, title: &str) -> AppResult<()> {
    let title = validate_title(title)?;
    let n = db
        .conn()?
        .execute("UPDATE transcripts SET title = ?2, updated_at = ?3 WHERE id = ?1", params![id, title, now_iso()])?;
    if n == 0 {
        return Err(AppError::NotFound("Transcript not found".into()));
    }
    Ok(())
}

pub fn set_favorite(db: &Db, id: &str, fav: bool) -> AppResult<()> {
    db.conn()?.execute("UPDATE transcripts SET is_favorite = ?2 WHERE id = ?1", params![id, fav as i64])?;
    Ok(())
}

pub fn set_folder(db: &Db, id: &str, folder: Option<&str>) -> AppResult<()> {
    let folder = folder.map(|f| f.trim()).filter(|f| !f.is_empty()).map(|f| f.chars().take(60).collect::<String>());
    db.conn()?
        .execute("UPDATE transcripts SET folder = ?2, updated_at = ?3 WHERE id = ?1", params![id, folder, now_iso()])?;
    Ok(())
}

pub fn folders(db: &Db) -> AppResult<Vec<String>> {
    let conn = db.conn()?;
    let mut stmt = conn
        .prepare("SELECT DISTINCT folder FROM transcripts WHERE folder IS NOT NULL ORDER BY folder COLLATE NOCASE")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn delete(db: &Db, id: &str) -> AppResult<()> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM transcript_segments WHERE transcript_id = ?1", params![id])?;
    tx.execute("DELETE FROM transcript_translations WHERE transcript_id = ?1", params![id])?;
    let n = tx.execute("DELETE FROM transcripts WHERE id = ?1", params![id])?;
    tx.commit()?;
    if n == 0 {
        return Err(AppError::NotFound("Transcript not found".into()));
    }
    Ok(())
}

/// "Clear history": removes all transcripts (recordings are managed separately).
pub fn delete_all(db: &Db) -> AppResult<usize> {
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM transcript_segments", [])?;
    tx.execute("DELETE FROM transcript_translations", [])?;
    let n = tx.execute("DELETE FROM transcripts", [])?;
    tx.commit()?;
    Ok(n)
}

/// Gives a speaker another name: at the start of every paragraph, in all versions, translations and segments.
pub fn rename_speaker(db: &Db, id: &str, from: &str, to: &str) -> AppResult<()> {
    let to = to.trim();
    if to.is_empty() || to.chars().count() > 40 || to.contains([':', '\n', '\r']) {
        return Err(AppError::Validation("Use a name of 1 to 40 characters without a colon.".into()));
    }
    let swap = |text: &str| {
        text.split('\n')
            .map(|line| match line.strip_prefix(from).filter(|rest| rest.starts_with(':')) {
                Some(rest) => format!("{to}{rest}"),
                None => line.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    let (original, enhanced): (String, Option<String>) = tx
        .query_row("SELECT original_text, enhanced_text FROM transcripts WHERE id = ?1", params![id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .ok_or_else(|| AppError::NotFound("Transcript not found".into()))?;
    tx.execute(
        "UPDATE transcripts SET original_text = ?2, enhanced_text = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, swap(&original), enhanced.as_deref().map(swap), now_iso()],
    )?;
    let translations: Vec<(String, String, String)> = {
        let mut stmt =
            tx.prepare("SELECT language, text, source_text FROM transcript_translations WHERE transcript_id = ?1")?;
        let rows = stmt.query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (language, text, source) in translations {
        tx.execute(
            "UPDATE transcript_translations SET text = ?3, source_text = ?4 WHERE transcript_id = ?1 AND language = ?2",
            params![id, language, swap(&text), swap(&source)],
        )?;
    }
    tx.execute(
        "UPDATE transcript_segments SET speaker_label = ?3 WHERE transcript_id = ?1 AND speaker_label = ?2",
        params![id, from, to],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_live_next_to_the_transcript() {
        let db = Db::open_in_memory().unwrap();
        let id = sample(&db, "Call", vec![]);
        update_text(&db, &id, "original", "Speaker 1: नमस्ते\n\nSpeaker 2: हाँ").unwrap();
        let original = get(&db, &id).unwrap().original_text;
        save_translation(&db, &id, "en", &original, "Speaker 1: Hello\n\nSpeaker 2: Yes").unwrap();
        save_translation(&db, &id, "or", &original, "x").unwrap();
        save_translation(&db, &id, "or", &original, "y").unwrap();
        let t = get(&db, &id).unwrap();
        assert_eq!(t.original_text, original, "the original is untouched");
        assert_eq!(t.translations.len(), 2);
        rename_speaker(&db, &id, "Speaker 1", "Asha").unwrap();
        let en = |db: &Db| get(db, &id).unwrap().translations.into_iter().find(|t| t.language == "en").unwrap();
        assert!(en(&db).text.starts_with("Asha: Hello") && !en(&db).outdated);
        update_text(&db, &id, "original", "something else").unwrap();
        update_translation(&db, &id, "en", "Edited").unwrap();
        assert!(en(&db).outdated && en(&db).text == "Edited");
        delete_translation(&db, &id, "or").unwrap();
        assert!(update_translation(&db, &id, "or", "z").is_err());
        delete(&db, &id).unwrap();
        let left = "SELECT COUNT(*) FROM transcript_translations";
        assert_eq!(db.conn().unwrap().query_row(left, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    fn sample(db: &Db, title: &str, segs: Vec<NewSegment>) -> String {
        insert_completed(
            db,
            &NewTranscript {
                title: title.into(),
                source_type: "file".into(),
                source_id: None,
                source_path: Some("C:/media/a.mp3".into()),
                text: "hello world. second line".into(),
                detected_language: Some("en".into()),
                provider: "openai".into(),
                model: "gpt-transcribe".into(),
                duration_ms: Some(4000),
                segments: segs,
            },
        )
        .unwrap()
    }

    #[test]
    fn insert_get_and_versions() {
        let db = Db::open_in_memory().unwrap();
        let id = sample(
            &db,
            "Interview",
            vec![
                NewSegment { text: "hello world.".into(), start_ms: Some(0), end_ms: Some(1500), speaker: None },
                NewSegment { text: "second line".into(), start_ms: Some(1500), end_ms: Some(4000), speaker: None },
            ],
        );
        let t = get(&db, &id).unwrap();
        assert_eq!(t.segments.len(), 2);
        assert!(t.has_timestamps);
        assert_eq!(t.selected_text(), "hello world. second line");

        assert!(select_version(&db, &id, "enhanced").is_err());
        accept_enhanced(&db, &id, "Hello, world. Second line.").unwrap();
        let t = get(&db, &id).unwrap();
        assert_eq!(t.selected_text(), "Hello, world. Second line.");
        assert_eq!(t.original_text, "hello world. second line");
        select_version(&db, &id, "original").unwrap();
        assert_eq!(get(&db, &id).unwrap().selected_text(), "hello world. second line");

        update_text(&db, &id, "original", "edited").unwrap();
        assert_eq!(get(&db, &id).unwrap().original_text, "edited");
        assert!(update_text(&db, &id, "bogus", "x").is_err());
    }

    /// Timing check for a large library, on an in-memory database (never the user's).
    /// Run with: `cargo test --lib large_library -- --ignored --nocapture`.
    #[test]
    #[ignore = "timing measurement; run explicitly"]
    fn large_library_timings() {
        use std::time::Instant;
        let db = Db::open_in_memory().unwrap();
        let words = "the quick brown fox jumps over the lazy dog while the meeting notes keep going ";
        let t0 = Instant::now();
        for i in 0..3000 {
            let text = format!("{} item{i} {}", words.repeat(25), if i % 100 == 0 { "zebracode" } else { "" });
            insert_completed(
                &db,
                &NewTranscript {
                    title: format!("Transcript {i}"),
                    source_type: "dictation".into(),
                    source_id: None,
                    source_path: None,
                    text,
                    detected_language: None,
                    provider: "openai".into(),
                    model: "m".into(),
                    duration_ms: Some(60_000),
                    segments: vec![],
                },
            )
            .unwrap();
        }
        // One two-hour file transcript with 2,400 timed segments (about 3 s each).
        let segs: Vec<NewSegment> = (0..2400)
            .map(|i| NewSegment {
                text: format!("segment {i} {}", &words[..60]),
                start_ms: Some(i * 3000),
                end_ms: Some(i * 3000 + 3000),
                speaker: None,
            })
            .collect();
        let big_text = segs.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        let big = insert_completed(
            &db,
            &NewTranscript {
                title: "Two hour lecture".into(),
                source_type: "file".into(),
                source_id: None,
                source_path: Some("C:/media/lecture.mp3".into()),
                text: big_text.clone(),
                detected_language: None,
                provider: "gemini".into(),
                model: "m".into(),
                duration_ms: Some(7_200_000),
                segments: segs,
            },
        )
        .unwrap();
        let seeded = t0.elapsed();

        let time = |label: &str, f: &dyn Fn() -> usize| {
            let t = Instant::now();
            let n = f();
            println!("{label}: {n} rows in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        };
        println!("seeded 3,001 transcripts ({} KB of text in the big one) in {seeded:?}", big_text.len() / 1024);
        time("list newest 200", &|| list(&db, &ListFilter { limit: 200, ..Default::default() }).unwrap().len());
        time("search rare word", &|| {
            list(&db, &ListFilter { query: "zebracode".into(), limit: 200, ..Default::default() }).unwrap().len()
        });
        time("search no match", &|| {
            list(&db, &ListFilter { query: "nothing-like-this".into(), limit: 200, ..Default::default() })
                .unwrap()
                .len()
        });
        time("sort by title", &|| {
            list(&db, &ListFilter { sort: "title".into(), limit: 200, ..Default::default() }).unwrap().len()
        });
        time("open big transcript", &|| get(&db, &big).unwrap().segments.len());
        assert_eq!(
            list(&db, &ListFilter { query: "zebracode".into(), limit: 200, ..Default::default() }).unwrap().len(),
            30
        );
        assert_eq!(get(&db, &big).unwrap().segments.len(), 2400);
    }

    #[test]
    fn a_speaker_gets_a_name_in_both_versions() {
        let db = Db::open_in_memory().unwrap();
        let id = sample(&db, "Call", vec![]);
        update_text(&db, &id, "original", "Speaker 1: Hi, Speaker 1: me.\n\nSpeaker 10: Yes.\n\nSpeaker 1: Bye.")
            .unwrap();
        accept_enhanced(&db, &id, "Speaker 1: Hello.").unwrap();
        rename_speaker(&db, &id, "Speaker 1", " Asha ").unwrap();
        let t = get(&db, &id).unwrap();
        assert_eq!(t.original_text, "Asha: Hi, Speaker 1: me.\n\nSpeaker 10: Yes.\n\nAsha: Bye.");
        assert_eq!(t.enhanced_text.as_deref(), Some("Asha: Hello."));
        assert!(rename_speaker(&db, &id, "Asha", "a: b").is_err());
        assert!(rename_speaker(&db, "none", "Asha", "B").is_err());
    }

    #[test]
    fn list_filters_and_delete() {
        let db = Db::open_in_memory().unwrap();
        let a = sample(&db, "Alpha meeting", vec![]);
        let _b = sample(&db, "Beta call", vec![]);
        assert!(!get(&db, &a).unwrap().has_timestamps);
        let all = list(&db, &ListFilter::default()).unwrap();
        assert_eq!(all.len(), 2);
        let f = ListFilter { query: "alpha".into(), ..Default::default() };
        assert_eq!(list(&db, &f).unwrap().len(), 1);
        set_favorite(&db, &a, true).unwrap();
        let f = ListFilter { favorites_only: true, ..Default::default() };
        assert_eq!(list(&db, &f).unwrap().len(), 1);
        let used = providers(&db).unwrap();
        assert_eq!(used.len(), 1);
        let found = |provider: &str, since: &str| {
            let f = ListFilter { provider: provider.into(), since: since.into(), ..Default::default() };
            list(&db, &f).unwrap().len()
        };
        assert_eq!((found(&used[0], ""), found("nobody", "")), (2, 0));
        assert_eq!((found("", "2020-01-01T00:00:00.000Z"), found("", "2999-01-01T00:00:00.000Z")), (2, 0));
        set_folder(&db, &a, Some("Work")).unwrap();
        assert_eq!(folders(&db).unwrap(), vec!["Work".to_string()]);
        delete(&db, &a).unwrap();
        assert!(get(&db, &a).is_err());
        assert_eq!(delete_all(&db).unwrap(), 1);
    }
}
