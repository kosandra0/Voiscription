//! Statistics: how much was dictated or transcribed, when, in which languages and into which apps. Numbers and names of
//! apps only, never a word of the text, a window title or a file name. They stay on this PC and outlive a deleted
//! transcript.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Local, NaiveDate};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use super::db::{now_iso, Db};
use crate::error::AppResult;

/// Set once the transcripts from before version 1.3 were counted.
const COUNTED_KEY: &str = "usage.counted.v1";

/// One finished dictation or transcript.
pub struct Entry<'a> {
    /// "dictation" | "recording" | "file"
    pub source: &'a str,
    pub provider: &'a str,
    pub languages: &'a [String],
    pub words: i64,
    pub duration_ms: i64,
    pub translated: bool,
}

/// Words, also for scripts that are written without spaces: there, about one and a half characters make a word.
pub fn word_count(text: &str) -> i64 {
    let unspaced = |c: char| matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x9FFF | 0x0E01..=0x0E4F);
    let joined = text.chars().filter(|c| unspaced(*c)).count() as i64;
    let spaced = text.split_whitespace().filter(|w| w.chars().any(|c| c.is_alphanumeric() && !unspaced(c))).count();
    spaced as i64 + (joined * 2 + 2) / 3
}

fn insert(db: &Db, at: &str, e: &Entry, app: Option<&str>, words: i64, ms: i64, first: bool) -> AppResult<()> {
    db.conn()?.execute(
        "INSERT INTO usage (at, source, app, provider, languages, words, duration_ms, translated, sessions)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![at, e.source, app, e.provider, e.languages.join(","), words, ms, e.translated, first as i64],
    )?;
    Ok(())
}

/// Saves one entry. `apps` has the words typed into each app; the time is divided in the same proportion.
pub fn record(db: &Db, e: &Entry, apps: &HashMap<String, i64>) -> AppResult<()> {
    if !super::settings::load(db)?.general.statistics {
        return Ok(());
    }
    let typed: i64 = apps.values().sum();
    let mut parts: Vec<(Option<&str>, i64)> = apps.iter().map(|(a, w)| (Some(a.as_str()), *w)).collect();
    parts.sort_by_key(|(_, w)| -w);
    let rest = e.words - typed;
    if parts.is_empty() {
        parts.push((None, e.words));
    } else if rest > 0 && rest * 20 > e.words {
        parts.push((None, rest));
    }
    let total = parts.iter().map(|(_, w)| *w).sum::<i64>().max(1);
    let now = now_iso();
    for (i, (app, words)) in parts.into_iter().enumerate() {
        insert(db, &now, e, app, words, e.duration_ms * words.max(0) / total, i == 0)?;
    }
    Ok(())
}

/// Counts the transcripts that were saved before there were statistics. Runs once; the app they were typed into is not
/// known.
pub fn count_older(db: &Db) -> AppResult<()> {
    let done: Option<i64> = db
        .conn()?
        .query_row("SELECT 1 FROM app_settings WHERE key = ?1", params![COUNTED_KEY], |r| r.get(0))
        .optional()?;
    if done.is_some() {
        return Ok(());
    }
    type Old = (String, String, String, Option<String>, String, i64);
    let old: Vec<Old> = {
        let conn = db.conn()?;
        let mut stmt = conn.prepare(
            "SELECT created_at, source_type, original_text, detected_language, provider, COALESCE(duration_ms, 0)
             FROM transcripts ORDER BY created_at",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (at, source, text, language, provider, ms) in &old {
        let estimate = super::transcripts::language_is_estimate(provider, source);
        let sample: String = text.chars().take(4000).collect();
        let languages = crate::language::of_transcript(language.as_deref(), &sample, estimate);
        let e = Entry {
            source,
            provider,
            languages: &languages,
            words: word_count(text),
            duration_ms: *ms,
            translated: false,
        };
        insert(db, at, &e, None, e.words, *ms, true)?;
    }
    db.conn()?.execute(
        "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, 'true', ?2)",
        params![COUNTED_KEY, now_iso()],
    )?;
    Ok(())
}

pub fn clear(db: &Db) -> AppResult<()> {
    db.conn()?.execute("DELETE FROM usage", [])?;
    Ok(())
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// App name, language code, provider id or source; "" = not known.
    pub name: String,
    pub words: i64,
    pub ms: i64,
    pub sessions: i64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    /// Local date, YYYY-MM-DD.
    pub date: String,
    pub words: i64,
    pub ms: i64,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub words: i64,
    pub ms: i64,
    pub sessions: i64,
    pub translated: i64,
    pub active_days: i64,
    /// Days in a row with at least one entry, up to today or yesterday.
    pub streak: i64,
    /// Days that had entries, oldest first.
    pub days: Vec<Day>,
    pub apps: Vec<Part>,
    pub languages: Vec<Part>,
    pub sources: Vec<Part>,
    pub providers: Vec<Part>,
}

fn add(map: &mut HashMap<String, Part>, name: &str, words: i64, ms: i64, sessions: i64) {
    let p = map.entry(name.to_string()).or_insert_with(|| Part { name: name.into(), ..Default::default() });
    p.words += words;
    p.ms += ms;
    p.sessions += sessions;
}

fn ranked(map: HashMap<String, Part>) -> Vec<Part> {
    let mut v: Vec<Part> = map.into_values().collect();
    v.sort_by(|a, b| b.words.cmp(&a.words).then_with(|| a.name.cmp(&b.name)));
    v
}

/// The last `days` days including today; 0 = everything.
pub fn summary(db: &Db, days: u32) -> AppResult<Summary> {
    summary_on(db, days, Local::now().date_naive())
}

fn summary_on(db: &Db, days: u32, today: NaiveDate) -> AppResult<Summary> {
    let from = (days > 0).then(|| today - chrono::Days::new(u64::from(days) - 1));
    let (mut apps, mut langs, mut sources, mut providers) =
        (HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let mut by_day: BTreeMap<NaiveDate, (i64, i64)> = BTreeMap::new();
    let mut all_days: Vec<NaiveDate> = Vec::new();
    let mut s = Summary::default();
    let conn = db.conn()?;
    let mut stmt = conn.prepare(
        "SELECT at, source, COALESCE(app, ''), provider, languages, words, duration_ms, translated, sessions FROM usage",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let at: String = r.get(0)?;
        let Ok(at) = DateTime::parse_from_rfc3339(&at) else { continue };
        let day = at.with_timezone(&Local).date_naive();
        all_days.push(day);
        if from.is_some_and(|f| day < f) {
            continue;
        }
        let (source, app, provider, languages): (String, String, String, String) =
            (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
        let (words, ms, translated, sessions): (i64, i64, i64, i64) = (r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?);
        s.words += words;
        s.ms += ms;
        s.sessions += sessions;
        s.translated += translated * sessions;
        let d = by_day.entry(day).or_default();
        d.0 += words;
        d.1 += ms;
        if source == "dictation" {
            add(&mut apps, &app, words, ms, sessions);
        }
        add(&mut sources, &source, words, ms, sessions);
        add(&mut providers, &provider, words, ms, sessions);
        let codes: Vec<&str> = languages.split(',').filter(|l| !l.is_empty()).collect();
        // Nobody counted how much of a mixed session was in which language: equal shares.
        let n = codes.len() as i64;
        for (i, code) in codes.iter().enumerate() {
            let share = |total: i64| total / n + i64::from((i as i64) < total % n);
            add(&mut langs, code, share(words), share(ms), sessions);
        }
    }
    all_days.sort_unstable();
    all_days.dedup();
    let mut expect = today;
    for (i, d) in all_days.iter().rev().enumerate() {
        if i == 0 && *d == today - chrono::Days::new(1) {
            expect = *d;
        }
        if *d != expect {
            break;
        }
        s.streak += 1;
        expect = expect - chrono::Days::new(1);
    }
    s.active_days = by_day.len() as i64;
    s.days = by_day.into_iter().map(|(d, (words, ms))| Day { date: d.to_string(), words, ms }).collect();
    s.apps = ranked(apps);
    s.languages = ranked(langs);
    s.sources = ranked(sources);
    s.providers = ranked(providers);
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry<'a>(words: i64, languages: &'a [String]) -> Entry<'a> {
        Entry { source: "dictation", provider: "gemini", languages, words, duration_ms: 60_000, translated: false }
    }

    #[test]
    fn words_are_counted_in_every_script() {
        assert_eq!(word_count("Hello, how are you?"), 4);
        assert_eq!(word_count("मैं अभी सो रहा हूँ ।"), 5);
        assert_eq!(word_count("我明天早上要去办公室。"), 7);
        assert_eq!(word_count("Hi 你好吗"), 3);
        assert_eq!(word_count(" … "), 0);
    }

    #[test]
    fn a_session_is_divided_between_the_apps() {
        let db = Db::open_in_memory().unwrap();
        let langs = ["hi".to_string(), "en".to_string()];
        let apps = HashMap::from([("Google Chrome".to_string(), 75), ("Windows PowerShell".to_string(), 25)]);
        record(&db, &entry(100, &langs), &apps).unwrap();
        record(&db, &entry(10, &langs[..1]), &HashMap::new()).unwrap();
        let s = summary(&db, 7).unwrap();
        assert_eq!((s.words, s.sessions, s.ms, s.streak), (110, 2, 120_000, 1));
        assert_eq!(s.apps[0], Part { name: "Google Chrome".into(), words: 75, ms: 45_000, sessions: 1 });
        assert_eq!(s.apps[2].name, "", "kept in Voiscrption only");
        assert_eq!(s.languages[0], Part { name: "hi".into(), words: 61, ms: 90_000, sessions: 2 });
        clear(&db).unwrap();
        assert_eq!(summary(&db, 0).unwrap().words, 0);
    }

    #[test]
    fn ranges_and_streaks_follow_the_calendar() {
        let db = Db::open_in_memory().unwrap();
        let today = Local::now().date_naive();
        for ago in [1i64, 2, 3, 20] {
            let at = (chrono::Utc::now() - chrono::Duration::days(ago)).to_rfc3339();
            insert(&db, &at, &entry(5, &[]), None, 5, 1000, true).unwrap();
        }
        let s = summary_on(&db, 7, today).unwrap();
        assert_eq!((s.words, s.active_days, s.streak), (15, 3, 3), "a streak is not over before the day is");
        assert_eq!(summary_on(&db, 0, today).unwrap().words, 20);
    }

    #[test]
    fn statistics_can_be_turned_off() {
        let db = Db::open_in_memory().unwrap();
        let mut s = crate::storage::settings::load(&db).unwrap();
        s.general.statistics = false;
        crate::storage::settings::save(&db, &s).unwrap();
        record(&db, &entry(5, &[]), &HashMap::new()).unwrap();
        assert_eq!(summary(&db, 0).unwrap().sessions, 0);
    }

    #[test]
    fn older_transcripts_are_counted_once() {
        let db = Db::open_in_memory().unwrap();
        crate::storage::transcripts::insert_completed(
            &db,
            &crate::storage::transcripts::NewTranscript {
                title: "t".into(),
                source_type: "dictation".into(),
                source_id: None,
                source_path: None,
                text: "hello how are you today".into(),
                detected_language: Some("en".into()),
                provider: "gemini".into(),
                model: "m".into(),
                duration_ms: Some(4000),
                segments: vec![],
            },
        )
        .unwrap();
        count_older(&db).unwrap();
        count_older(&db).unwrap();
        let s = summary(&db, 0).unwrap();
        assert_eq!((s.words, s.ms, s.sessions), (5, 4000, 1));
        assert_eq!(s.languages[0].name, "en");
    }
}
