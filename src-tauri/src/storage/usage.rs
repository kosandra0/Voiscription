//! Statistics: how much was dictated or transcribed, when, in which languages and into which apps. Numbers and names of
//! apps only, never a word of the text, a window title or a file name. They stay on this PC and outlive a deleted
//! transcript.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Local, NaiveDate, SecondsFormat, TimeZone, Timelike};
use rusqlite::{params, Connection, OptionalExtension};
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

fn insert(
    conn: &Connection,
    at: &str,
    e: &Entry,
    app: Option<&str>,
    words: i64,
    ms: i64,
    first: bool,
) -> AppResult<i64> {
    conn.execute(
        "INSERT INTO usage (at, source, app, provider, languages, words, duration_ms, translated, sessions)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![at, e.source, app, e.provider, e.languages.join(","), words, ms, e.translated, first as i64],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Saves one entry. `apps` has the words typed into each app; the time is divided in the same proportion.
pub fn record(db: &Db, e: &Entry, apps: &HashMap<String, i64>) -> AppResult<()> {
    if super::settings::load(db)?.general.statistics {
        let mut conn = db.conn()?;
        let tx = conn.transaction()?;
        write(&tx, e, apps, true)?;
        tx.commit()?;
    }
    Ok(())
}

/// Returns the rows that were written.
fn write(conn: &Connection, e: &Entry, apps: &HashMap<String, i64>, first: bool) -> AppResult<Vec<i64>> {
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
    let mut rows = Vec::new();
    for (i, (app, words)) in parts.into_iter().enumerate() {
        let ms = e.duration_ms * words.max(0) / total;
        rows.push(insert(conn, &now, e, app, words, ms, first && i == 0)?);
    }
    Ok(rows)
}

/// Words, time, and words by app.
type Totals = (i64, i64, HashMap<String, i64>);

/// The numbers of a dictation that is still running. They are written again after every phrase, so the Statistics page
/// can follow; every five minutes a new set of rows begins, so that each word counts for the time it was said.
#[derive(Default)]
pub struct Running {
    rows: Vec<i64>,
    slot: i64,
    /// What the rows have that are complete.
    before: Totals,
    last: Totals,
    begun: bool,
}

const SLOT_SECS: i64 = 300;

impl Running {
    /// `e` and `apps` have the totals of the session so far.
    pub fn update(&mut self, db: &Db, e: &Entry, apps: &HashMap<String, i64>) -> AppResult<()> {
        self.update_at(db, e, apps, chrono::Utc::now().timestamp() / SLOT_SECS)
    }

    fn update_at(&mut self, db: &Db, e: &Entry, apps: &HashMap<String, i64>, slot: i64) -> AppResult<()> {
        if !super::settings::load(db)?.general.statistics {
            return Ok(());
        }
        if slot != self.slot && !self.rows.is_empty() {
            self.rows.clear();
            self.before = self.last.clone();
            self.begun = true;
        }
        self.slot = slot;
        let (words, ms, by_app) = &self.before;
        let new = Entry { words: (e.words - words).max(0), duration_ms: (e.duration_ms - ms).max(0), ..*e };
        let apps_new = apps.iter().map(|(a, w)| (a.clone(), w - by_app.get(a).unwrap_or(&0)));
        let apps_new: HashMap<String, i64> = apps_new.filter(|(_, w)| *w > 0).collect();
        let mut conn = db.conn()?;
        let tx = conn.transaction()?;
        for row in &self.rows {
            tx.execute("DELETE FROM usage WHERE id = ?1", params![row])?;
        }
        let rows = write(&tx, &new, &apps_new, !self.begun)?;
        tx.commit()?;
        self.rows = rows;
        self.last = (e.words, e.duration_ms, apps.clone());
        Ok(())
    }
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
        let conn = db.conn()?;
        insert(&conn, at, &e, None, e.words, *ms, true)?;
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

/// A part of the last hour or of today.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    /// When it begins, with the local offset.
    pub at: String,
    pub minutes: i64,
    pub words: i64,
    pub ms: i64,
}

/// What a summary covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Period {
    /// The last 60 minutes, in parts of five.
    Hour,
    /// Since midnight, hour by hour.
    Today,
    /// The last days including today; 0 = everything.
    Days(u32),
}

impl Period {
    pub fn parse(s: &str) -> Period {
        match s {
            "hour" => Period::Hour,
            "today" => Period::Today,
            days => Period::Days(days.parse().unwrap_or(30).min(3660)),
        }
    }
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
    /// The parts of a short period, also the empty ones; none for periods of days.
    pub slots: Vec<Slot>,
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

pub fn summary(db: &Db, period: Period) -> AppResult<Summary> {
    summary_on(db, period, Local::now())
}

/// Empty parts of a short period, oldest first. The last one is running now.
fn slots(period: Period, now: DateTime<Local>) -> Vec<Slot> {
    let (minutes, count, into) = match period {
        Period::Hour => (5, 12, now.minute() % 5),
        Period::Today => (60, i64::from(now.hour()) + 1, now.minute()),
        Period::Days(_) => return Vec::new(),
    };
    let last = now.timestamp() / 60 * 60 - i64::from(into) * 60;
    let at = |back: i64| Local.timestamp_opt(last - back * minutes * 60, 0).single();
    let starts = (0..count).rev().filter_map(at);
    starts.map(|t| Slot { at: t.to_rfc3339_opts(SecondsFormat::Secs, false), minutes, words: 0, ms: 0 }).collect()
}

fn summary_on(db: &Db, period: Period, now: DateTime<Local>) -> AppResult<Summary> {
    let today = now.date_naive();
    let from = match period {
        Period::Days(0) | Period::Hour => None,
        Period::Days(n) => Some(today - chrono::Days::new(u64::from(n) - 1)),
        Period::Today => Some(today),
    };
    let mut slots = slots(period, now);
    let begins: Vec<i64> =
        slots.iter().filter_map(|s| DateTime::parse_from_rfc3339(&s.at).ok()).map(|t| t.timestamp()).collect();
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
        let slot = begins.iter().rposition(|b| at.timestamp() >= *b);
        if period == Period::Hour && slot.is_none() {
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
        if let Some(s) = slot.and_then(|i| slots.get_mut(i)) {
            s.words += words;
            s.ms += ms;
        }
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
    s.slots = slots;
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
        let s = summary(&db, Period::Days(7)).unwrap();
        assert_eq!((s.words, s.sessions, s.ms, s.streak), (110, 2, 120_000, 1));
        assert_eq!(s.apps[0], Part { name: "Google Chrome".into(), words: 75, ms: 45_000, sessions: 1 });
        assert_eq!(s.apps[2].name, "", "kept in Voiscrption only");
        assert_eq!(s.languages[0], Part { name: "hi".into(), words: 61, ms: 90_000, sessions: 2 });
        clear(&db).unwrap();
        assert_eq!(summary(&db, Period::Days(0)).unwrap().words, 0);
    }

    #[test]
    fn a_running_session_is_counted_as_it_grows() {
        let db = Db::open_in_memory().unwrap();
        let apps = |chrome: i64, word: i64| {
            let all = [("Chrome".to_string(), chrome), ("Word".to_string(), word)];
            all.into_iter().filter(|(_, w)| *w > 0).collect::<HashMap<_, _>>()
        };
        let e = |words, ms| Entry { duration_ms: ms, ..entry(words, &[]) };
        let mut r = Running::default();
        r.update_at(&db, &e(5, 3000), &apps(5, 0), 1).unwrap();
        r.update_at(&db, &e(12, 8000), &apps(12, 0), 1).unwrap();
        let s = summary(&db, Period::Days(0)).unwrap();
        assert_eq!((s.words, s.ms, s.sessions), (12, 8000, 1), "written again, not added");
        // Five minutes later the earlier words keep their own time.
        r.update_at(&db, &e(20, 20_000), &apps(12, 8), 2).unwrap();
        r.update_at(&db, &e(30, 30_000), &apps(12, 18), 2).unwrap();
        let s = summary(&db, Period::Days(0)).unwrap();
        assert_eq!((s.words, s.ms, s.sessions), (30, 30_000, 1), "still one session");
        assert_eq!((s.apps[0].name.as_str(), s.apps[0].words), ("Word", 18));
        assert_eq!((s.apps[1].name.as_str(), s.apps[1].words, s.apps[1].ms), ("Chrome", 12, 8000));
        assert_eq!(summary(&db, Period::Hour).unwrap().slots.iter().map(|x| x.words).sum::<i64>(), 30);
    }

    #[test]
    fn short_periods_are_divided_into_parts() {
        let db = Db::open_in_memory().unwrap();
        let now = Local.with_ymd_and_hms(2026, 12, 12, 9, 32, 40).unwrap();
        for (minutes, words) in [(0, 1), (3, 2), (45, 4), (70, 8), (10 * 60, 16)] {
            let at = (now - chrono::Duration::minutes(minutes)).to_rfc3339();
            insert(&db.conn().unwrap(), &at, &entry(words, &[]), None, words, 1000, true).unwrap();
        }
        let hour = summary_on(&db, Period::Hour, now).unwrap();
        assert_eq!((hour.words, hour.slots.len(), hour.slots[11].words, hour.slots[10].words), (7, 12, 1, 2));
        assert!(hour.slots[11].at.contains("T09:30:00") && hour.slots[0].at.contains("T08:35:00"));
        let today = summary_on(&db, Period::Today, now).unwrap();
        assert_eq!((today.words, today.slots.len(), today.slots[9].words, today.slots[8].words), (15, 10, 3, 12));
        assert!(summary_on(&db, Period::Days(7), now).unwrap().slots.is_empty());
        assert_eq!((Period::parse("hour"), Period::parse("365")), (Period::Hour, Period::Days(365)));
    }

    #[test]
    fn ranges_and_streaks_follow_the_calendar() {
        let db = Db::open_in_memory().unwrap();
        let now = Local::now();
        for ago in [1i64, 2, 3, 20] {
            let at = (chrono::Utc::now() - chrono::Duration::days(ago)).to_rfc3339();
            insert(&db.conn().unwrap(), &at, &entry(5, &[]), None, 5, 1000, true).unwrap();
        }
        let s = summary_on(&db, Period::Days(7), now).unwrap();
        assert_eq!((s.words, s.active_days, s.streak), (15, 3, 3), "a streak is not over before the day is");
        assert_eq!(summary_on(&db, Period::Days(0), now).unwrap().words, 20);
    }

    #[test]
    fn statistics_can_be_turned_off() {
        let db = Db::open_in_memory().unwrap();
        let mut s = crate::storage::settings::load(&db).unwrap();
        s.general.statistics = false;
        crate::storage::settings::save(&db, &s).unwrap();
        record(&db, &entry(5, &[]), &HashMap::new()).unwrap();
        Running::default().update(&db, &entry(5, &[]), &HashMap::new()).unwrap();
        assert_eq!(summary(&db, Period::Days(0)).unwrap().sessions, 0);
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
        let s = summary(&db, Period::Days(0)).unwrap();
        assert_eq!((s.words, s.ms, s.sessions), (5, 4000, 1));
        assert_eq!(s.languages[0].name, "en");
    }
}
