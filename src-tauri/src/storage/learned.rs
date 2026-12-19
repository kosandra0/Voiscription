//! What the app learns from its user: words it misheard and the user corrected, names and terms the user keeps saying,
//! and the languages they speak. Kept only in the local database (`app_settings`), shown and editable in the app.
//! A short part of it goes along with a request to the provider the user chose; nothing is sent by itself.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::db::{now_iso, Db};
use crate::error::{AppError, AppResult};
use crate::romanise::{romanise, skeleton};

const KEY: &str = "learned.v1";
const AGREED_KEY: &str = "learned_agreed";
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
const MAX_CORRECTIONS: usize = 300;
const MAX_NAMES: usize = 500;
/// Longest text compared word by word after an edit.
const MAX_DIFF_WORDS: usize = 1500;
/// Sessions in which a name has to appear before it is used.
const NAME_SESSIONS: u32 = 3;
const LANGUAGE_SESSIONS: u32 = 3;
const HINT_CORRECTIONS: usize = 40;
const HINT_NAMES: usize = 40;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Correction {
    pub heard: String,
    pub meant: String,
    pub count: u32,
    /// Replace it every time, also without a text model. Otherwise the model decides from the sentence.
    #[serde(default)]
    pub always: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Counted {
    pub value: String,
    pub count: u32,
    /// The user removed it: never learn it again.
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Learned {
    pub corrections: Vec<Correction>,
    pub names: Vec<Counted>,
    pub languages: Vec<Counted>,
}

pub fn load(db: &Db) -> AppResult<Learned> {
    let conn = db.conn()?;
    let json: Option<String> =
        conn.query_row("SELECT value_json FROM app_settings WHERE key = ?1", params![KEY], |r| r.get(0)).optional()?;
    Ok(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
}

fn save(db: &Db, l: &Learned) -> AppResult<()> {
    let json = serde_json::to_string(l).map_err(|e| AppError::Internal(e.to_string()))?;
    db.conn()?.execute(
        "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![KEY, json, now_iso()],
    )?;
    Ok(())
}

/// Loads, changes and stores it. One caller at a time, so that nothing learned meanwhile is lost.
pub fn change(db: &Db, f: impl FnOnce(&mut Learned)) -> AppResult<Learned> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut l = load(db)?;
    let before = l.clone();
    f(&mut l);
    l.tidy();
    if l != before {
        save(db, &l)?;
    }
    Ok(l)
}

fn clean(s: &str) -> String {
    let s = s.replace(['<', '>', '\r', '\n'], " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect()
}

/// Punctuation around a word. Vowel signs of Indian scripts are not alphanumeric but belong to the word.
fn bare(w: &str) -> &str {
    w.trim_matches(|c: char| (c.is_ascii() && !c.is_ascii_alphanumeric()) || "“”‘’¿¡।॥…—–，。？！".contains(c))
}

fn same(a: &str, b: &str) -> bool {
    bare(a).to_lowercase() == bare(b).to_lowercase()
}

/// Letters that agree, 0 to 1.
fn likeness(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = cost.min(row[j] + 1).min(diagonal + 1);
        }
    }
    1.0 - row[b.len()] as f64 / a.len().max(b.len()) as f64
}

/// Whether one could be a mishearing of the other. A rewording is not.
fn sounds_alike(a: &str, b: &str) -> bool {
    let plain = |s: &str| romanise(s).to_lowercase().replace(' ', "");
    let (pa, pb) = (plain(a), plain(b));
    let (sa, sb) = (skeleton(&pa), skeleton(&pb));
    likeness(&pa, &pb) >= 0.5
        || (sa.len() >= 2 && sa == sb)
        || (sa.len() >= 4 && sb.len() >= 4 && likeness(&sa, &sb) >= 0.6)
}

/// Pairs of (heard, meant) in an edit: up to three words replaced by up to three that sound alike.
pub fn corrections_in(old: &str, new: &str) -> Vec<(String, String)> {
    let a: Vec<&str> = old.split_whitespace().collect();
    let b: Vec<&str> = new.split_whitespace().collect();
    let start = a.iter().zip(&b).take_while(|(x, y)| same(x, y)).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| same(x, y)).count();
    let (a, b) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    if a.is_empty() || b.is_empty() || a.len() > MAX_DIFF_WORDS || b.len() > MAX_DIFF_WORDS {
        return Vec::new();
    }
    // Longest common subsequence, counted from the end.
    let w = b.len() + 1;
    let mut lcs = vec![0u16; (a.len() + 1) * w];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i * w + j] = if same(a[i], b[j]) {
                lcs[(i + 1) * w + j + 1] + 1
            } else {
                lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let (i0, j0) = (i, j);
        while !(i < a.len() && j < b.len() && same(a[i], b[j])) {
            if i < a.len() && (j == b.len() || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1]) {
                i += 1;
            } else if j < b.len() {
                j += 1;
            } else {
                break;
            }
        }
        if (1..=3).contains(&(i - i0)) && (1..=3).contains(&(j - j0)) {
            let (heard, meant) = (a[i0..i].join(" "), b[j0..j].join(" "));
            let (heard, meant) = (clean(bare(&heard)), clean(bare(&meant)));
            if !heard.is_empty() && !meant.is_empty() && sounds_alike(&heard, &meant) {
                pairs.push((heard, meant));
            }
        }
        i += 1;
        j += 1;
    }
    pairs
}

/// Learns from text the user corrected by hand.
pub fn from_edit(db: &Db, old: &str, new: &str) -> AppResult<usize> {
    let pairs = corrections_in(old, new);
    if !pairs.is_empty() {
        change(db, |l| pairs.iter().for_each(|(heard, meant)| l.add_correction(heard, meant, 1, false)))?;
    }
    Ok(pairs.len())
}

/// Not a name, although it was written with a capital: after a quotation mark, as a label, or by mistake. As a hint such a
/// word would make the recogniser hear it more often.
fn everyday(word: &str) -> bool {
    const EVERYDAY: &str = "i i'm i'll i've i'd english hindi spanish bengali odia monday tuesday wednesday thursday \
         friday saturday sunday january february march april may june july august september october november december \
         ok okay mr mrs sir then that last done yes click main display theme connect laughing speaker open close file \
         home page button menu settings start stop save text word words hello thank thanks good great well just also \
         because after before maybe every some any all more most very only even still again here there let see say said";
    let w = word.to_lowercase();
    EVERYDAY.split_whitespace().any(|e| e == w) || crate::language::is_everyday(&w)
}

/// Words that start with a capital inside a sentence, or have one in the middle: names, products, places.
fn names_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut start = true;
    for raw in text.split_whitespace() {
        let w = bare(raw);
        let ends = raw.ends_with(['.', '?', '!', ':', '।', '…']) || raw.contains(['"', '“']);
        let capitals = w.chars().filter(|c| c.is_uppercase()).count();
        let inner = w.chars().skip(1).any(|c| c.is_uppercase()) && w.chars().any(|c| c.is_lowercase());
        let named = capitals > 0 && (inner || (!start && w.chars().next().is_some_and(char::is_uppercase)));
        let word = w.strip_suffix("'s").or_else(|| w.strip_suffix("’s")).unwrap_or(w);
        if named
            && word.chars().count() >= 3
            && word.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '\''))
            && !everyday(word)
            && !out.iter().any(|o| o == word)
        {
            out.push(word.to_string());
        }
        start = ends;
    }
    out
}

/// Learns from a finished dictation: names and the languages spoken, each counted once per session.
pub fn from_session(db: &Db, text: &str, languages: &[String]) -> AppResult<()> {
    let names = names_in(text);
    if names.is_empty() && languages.is_empty() {
        return Ok(());
    }
    change(db, |l| {
        for (list, found) in [(&mut l.names, &names[..]), (&mut l.languages, languages)] {
            for value in found {
                match list.iter_mut().find(|n| n.value == *value) {
                    Some(n) => n.count = n.count.saturating_add(1),
                    None => list.push(Counted { value: clean(value), count: 1, hidden: false }),
                }
            }
        }
    })?;
    Ok(())
}

// ---------- the same words on every device of the account ----------

/// What this device and the account agreed on last, and the account's version of it.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Agreed {
    pub version: i64,
    pub value: Learned,
}

pub fn agreed(db: &Db) -> AppResult<Option<Agreed>> {
    crate::cloud::local::get_value(db, AGREED_KEY)
}

pub fn set_agreed(db: &Db, version: i64, value: &Learned) -> AppResult<()> {
    crate::cloud::local::set_value(db, AGREED_KEY, &Agreed { version, value: value.clone() })
}

pub fn forget_agreed(db: &Db) -> AppResult<()> {
    crate::cloud::local::remove_value(db, AGREED_KEY)
}

/// Brings the account's words here. What was learned or removed here since the last time stays so. Returns what this
/// device holds now and whether it changed. Both values are written together, so nothing is ever counted twice.
pub fn take_remote(db: &Db, version: i64, remote: &Learned) -> AppResult<(Learned, bool)> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let base = agreed(db)?.map(|a| a.value).unwrap_or_default();
    let mine = load(db)?;
    let all = Learned::merged(&base, &mine, remote);
    let words = serde_json::to_string(&all)?;
    let now = serde_json::to_string(&Agreed { version, value: remote.clone() })?;
    let mut conn = db.conn()?;
    let tx = conn.transaction()?;
    for (key, json) in [(KEY, words), (AGREED_KEY, now)] {
        tx.execute(
            "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![key, json, now_iso()],
        )?;
    }
    tx.commit()?;
    let changed = !all.same_as(&mine);
    Ok((all, changed))
}

/// One entry seen from three sides: agreed before, here, in the account. None = it was removed.
fn together<T: Clone + PartialEq>(
    base: Option<&T>,
    mine: Option<&T>,
    remote: Option<&T>,
    join: impl Fn(Option<&T>, &T, &T) -> T,
) -> Option<T> {
    match (base, mine, remote) {
        (b, Some(m), Some(r)) => Some(join(b, m, r)),
        // Removed in the account: stays away unless it was learned again here meanwhile.
        (b, Some(m), None) => (b != Some(m)).then(|| m.clone()),
        (b, None, Some(r)) => b.is_none().then(|| r.clone()),
        (_, None, None) => None,
    }
}

/// The account's count and what was added here since.
fn total(base: Option<u32>, mine: u32, remote: u32) -> u32 {
    remote.saturating_add(mine.saturating_sub(base.unwrap_or(0)))
}

fn merged_counts(base: &[Counted], mine: &[Counted], remote: &[Counted]) -> Vec<Counted> {
    let new = remote.iter().filter(|r| !mine.iter().any(|m| m.value == r.value));
    mine.iter()
        .chain(new)
        .filter_map(|n| {
            let of = |list: &[Counted]| list.iter().find(|x| x.value == n.value).cloned();
            together(of(base).as_ref(), of(mine).as_ref(), of(remote).as_ref(), |b, m, r| Counted {
                value: m.value.clone(),
                count: total(b.map(|b| b.count), m.count, r.count),
                hidden: if m.hidden != b.is_some_and(|b| b.hidden) { m.hidden } else { r.hidden },
            })
        })
        .collect()
}

impl Learned {
    fn tidy(&mut self) {
        self.corrections.sort_by_key(|c| std::cmp::Reverse((c.always, c.count)));
        self.corrections.truncate(MAX_CORRECTIONS);
        self.names.sort_by_key(|n| std::cmp::Reverse((n.hidden, n.count)));
        self.names.truncate(MAX_NAMES);
        self.languages.sort_by_key(|n| std::cmp::Reverse(n.count));
    }

    /// The same entries, in whatever order.
    pub fn same_as(&self, other: &Learned) -> bool {
        let sorted = |l: &Learned| {
            let mut l = l.clone();
            l.corrections.sort_by(|a, b| (&a.heard, &a.meant).cmp(&(&b.heard, &b.meant)));
            l.names.sort_by(|a, b| a.value.cmp(&b.value));
            l.languages.sort_by(|a, b| a.value.cmp(&b.value));
            l
        };
        sorted(self) == sorted(other)
    }

    /// What two devices learned, joined: counts add up, and a word removed on one is removed on the other.
    pub fn merged(base: &Learned, mine: &Learned, remote: &Learned) -> Learned {
        let pair = |a: &Correction, b: &Correction| a.heard == b.heard && a.meant == b.meant;
        let new = remote.corrections.iter().filter(|r| !mine.corrections.iter().any(|m| pair(m, r)));
        let corrections: Vec<Correction> = mine
            .corrections
            .iter()
            .chain(new)
            .filter_map(|c| {
                let of = |l: &Learned| l.corrections.iter().find(|x| pair(x, c)).cloned();
                together(of(base).as_ref(), of(mine).as_ref(), of(remote).as_ref(), |b, m, r| Correction {
                    count: total(b.map(|b| b.count), m.count, r.count),
                    always: if m.always != b.is_some_and(|b| b.always) { m.always } else { r.always },
                    ..m.clone()
                })
            })
            .collect();
        let mut out = Learned {
            corrections,
            names: merged_counts(&base.names, &mine.names, &remote.names),
            languages: merged_counts(&base.languages, &mine.languages, &remote.languages),
        };
        out.tidy();
        // Two devices may have learned a word in opposite directions: the one used more stays.
        let mut kept: Vec<Correction> = Vec::with_capacity(out.corrections.len());
        for c in out.corrections {
            if !kept.iter().any(|k| same(&k.heard, &c.meant) && same(&k.meant, &c.heard)) {
                kept.push(c);
            }
        }
        out.corrections = kept;
        out
    }

    /// `by`: how many times it was seen. The user's own entries are always applied.
    pub fn add_correction(&mut self, heard: &str, meant: &str, by: u32, always: bool) {
        let (heard, meant) = (clean(heard), clean(meant));
        if heard.is_empty() || meant.is_empty() || heard == meant {
            return;
        }
        // Corrected back the other way: the earlier lesson was wrong.
        self.corrections.retain(|c| !(same(&c.heard, &meant) && same(&c.meant, &heard)));
        match self.corrections.iter_mut().find(|c| same(&c.heard, &heard) && c.meant == meant) {
            Some(c) => {
                c.count = c.count.saturating_add(by);
                c.always |= always;
            }
            None => self.corrections.push(Correction { heard, meant, count: by.max(1), always }),
        }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        let known = |n: &&Counted| !n.hidden && n.count >= NAME_SESSIONS && !everyday(&n.value);
        self.names.iter().filter(known).map(|n| n.value.as_str())
    }

    /// Codes of the languages spoken regularly, the most used first.
    pub fn usual_languages(&self) -> Vec<String> {
        let total: u32 = self.languages.iter().map(|l| l.count).sum();
        let usual = |l: &&Counted| !l.hidden && l.count >= LANGUAGE_SESSIONS && l.count * 10 >= total;
        self.languages.iter().filter(usual).take(4).map(|l| l.value.clone()).collect()
    }

    /// Words for the speech recogniser: the user's list first, then what was learned.
    pub fn vocabulary(&self, own: &[String]) -> Vec<String> {
        let mut out = own.to_vec();
        let meant = self.corrections.iter().take(HINT_CORRECTIONS).map(|c| c.meant.as_str());
        for w in meant.chain(self.names().take(HINT_NAMES)) {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(w)) {
                out.push(w.to_string());
            }
        }
        out.truncate(200);
        out
    }

    /// What a text model is told about the speaker; empty when nothing is known.
    pub fn hints(&self, own: &[String]) -> String {
        let mut out = String::new();
        let names: Vec<&str> = own.iter().map(String::as_str).chain(self.names()).take(HINT_NAMES).collect();
        if !names.is_empty() {
            out.push_str(&format!("\nNames and terms this speaker uses: {}.", names.join(", ")));
        }
        let fixes: Vec<String> = self
            .corrections
            .iter()
            .take(HINT_CORRECTIONS)
            .map(|c| format!("\"{}\" was meant as \"{}\"", c.heard.replace('"', " "), c.meant.replace('"', " ")))
            .collect();
        if !fixes.is_empty() {
            out.push_str(&format!(
                "\nEarlier mishearings of this speaker; apply one only where the sentence makes sense with it: {}.",
                fixes.join("; ")
            ));
        }
        out
    }

    /// Makes the replacements the user wants every time.
    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_string();
        for c in self.corrections.iter().filter(|c| c.always) {
            out = replace_words(&out, &c.heard, &c.meant);
        }
        out
    }
}

/// Replaces `heard` as whole words, whatever the capital letters, and keeps the punctuation around it.
fn replace_words(text: &str, heard: &str, meant: &str) -> String {
    let find: Vec<&str> = heard.split_whitespace().collect();
    let pieces: Vec<&str> = text.split_inclusive(char::is_whitespace).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < pieces.len() {
        let hit = !find.is_empty()
            && i + find.len() <= pieces.len()
            && find.iter().enumerate().all(|(k, f)| same(pieces[i + k].trim_end(), f));
        if !hit {
            out.push_str(pieces[i]);
            i += 1;
            continue;
        }
        let (first, last) = (pieces[i], pieces[i + find.len() - 1]);
        let word = bare(first.trim_end());
        out.push_str(&first[..first.find(word).unwrap_or(0)]);
        out.push_str(meant);
        let word = bare(last.trim_end());
        out.push_str(&last[last.find(word).unwrap_or(0) + word.len()..]);
        i += find.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn learned(corrections: &[(&str, &str, u32)], names: &[(&str, u32, bool)]) -> Learned {
        let correction = |(h, m, n): &(&str, &str, u32)| Correction {
            heard: (*h).into(),
            meant: (*m).into(),
            count: *n,
            always: false,
        };
        let name = |(v, n, hidden): &(&str, u32, bool)| Counted { value: (*v).into(), count: *n, hidden: *hidden };
        Learned {
            corrections: corrections.iter().map(correction).collect(),
            names: names.iter().map(name).collect(),
            languages: Vec::new(),
        }
    }

    #[test]
    fn two_devices_learn_together() {
        let pc = learned(&[("claud", "Claude", 4)], &[("Asha", 5, false)]);
        let phone = learned(&[("boiler", "Boyler", 1)], &[("Asha", 2, false)]);
        // The first time, nothing was agreed before: everything from both, counts added.
        let both = Learned::merged(&Learned::default(), &phone, &pc);
        let wanted = learned(&[("claud", "Claude", 4), ("boiler", "Boyler", 1)], &[("Asha", 7, false)]);
        assert!(both.same_as(&wanted));
        // Nothing new anywhere: nothing is counted again.
        assert!(Learned::merged(&both, &both, &both).same_as(&both));
        // One more and a hidden name here; two more and a removed word in the account.
        let here = learned(&[("claud", "Claude", 5), ("boiler", "Boyler", 1)], &[("Asha", 7, true)]);
        let there = learned(&[("claud", "Claude", 6)], &[("Asha", 8, false)]);
        let now = Learned::merged(&both, &here, &there);
        assert!(now.same_as(&learned(&[("claud", "Claude", 7)], &[("Asha", 8, true)])), "{now:?}");
        // "Forget everything" here empties the account too.
        assert!(Learned::merged(&both, &Learned::default(), &both).same_as(&Learned::default()));
    }

    #[test]
    fn opposite_corrections_do_not_both_stay() {
        let a = learned(&[("Bob", "Rob", 5)], &[]);
        let b = learned(&[("Rob", "Bob", 2)], &[]);
        assert!(Learned::merged(&Learned::default(), &b, &a).same_as(&a));
    }

    #[test]
    fn the_accounts_words_are_taken_once() {
        let db = Db::open_in_memory().unwrap();
        change(&db, |l| l.add_correction("claud", "Claude", 1, false)).unwrap();
        let remote = learned(&[("claud", "Claude", 3), ("vois", "Voiscription", 2)], &[]);
        let (now, changed) = take_remote(&db, 4, &remote).unwrap();
        assert!(changed && now.same_as(&learned(&[("claud", "Claude", 4), ("vois", "Voiscription", 2)], &[])));
        assert_eq!(agreed(&db).unwrap().unwrap().version, 4);
        set_agreed(&db, 5, &now).unwrap();
        let (again, changed) = take_remote(&db, 5, &now).unwrap();
        assert!(!changed && again.same_as(&now));
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn an_edit_teaches_misheard_words_only() {
        assert_eq!(
            corrections_in("I am not speaking in English.", "I am now speaking in English."),
            [pair("not", "now")]
        );
        assert_eq!(
            corrections_in("open voice crypt in the morning, please", "open Voiscrption in the morning, please"),
            [pair("voice crypt", "Voiscrption")]
        );
        // Two places, punctuation and capitals ignored.
        assert_eq!(
            corrections_in(
                "hello sourov how are you. see you at habra",
                "Hello, Sourav, how are you? See you at Howrah."
            ),
            [pair("sourov", "Sourav"), pair("habra", "Howrah")]
        );
        assert_eq!(corrections_in("मैं घर जा रही हूं", "मैं घर जा रहा हूं"), [pair("रही", "रहा")]);
        // A rewording, an addition, a deletion and no change teach nothing.
        assert!(corrections_in("that was bad", "that was wonderful").is_empty());
        assert!(corrections_in("one two", "one two three").is_empty());
        assert!(corrections_in("one two three", "one three").is_empty());
        assert!(corrections_in("same text", "same text").is_empty());
        assert!(corrections_in("", "new").is_empty());
    }

    #[test]
    fn lessons_add_up_and_can_be_unlearned() {
        let db = Db::open_in_memory().unwrap();
        from_edit(&db, "call sourov now", "call Sourav now").unwrap();
        from_edit(&db, "where is sourov today", "where is Sourav today").unwrap();
        let l = load(&db).unwrap();
        assert_eq!(
            l.corrections,
            [Correction { heard: "sourov".into(), meant: "Sourav".into(), count: 2, always: false }]
        );
        assert_eq!(l.apply("ask sourov"), "ask sourov", "the sentence decides unless the user wants it every time");
        assert!(l.hints(&[]).contains("\"sourov\" was meant as \"Sourav\""));
        assert_eq!(l.vocabulary(&["Tauri".into()]), ["Tauri", "Sourav"]);
        // Changed back: the lesson is dropped instead of two lessons that fight.
        from_edit(&db, "call Sourav now", "call sourov now").unwrap();
        assert_eq!(load(&db).unwrap().corrections.len(), 1);
        assert_eq!(load(&db).unwrap().corrections[0].meant, "sourov");
    }

    #[test]
    fn fixed_replacements_keep_the_punctuation() {
        let mut l = Learned::default();
        l.add_correction("voice crypt", "Voiscrption", 1, true);
        assert_eq!(l.apply("Open \"Voice crypt\", then voice crypt."), "Open \"Voiscrption\", then Voiscrption.");
        assert_eq!(l.apply("voice crypts"), "voice crypts");
        l.add_correction("<b>x", "y\nz", 1, true);
        assert!(l.corrections.iter().all(|c| !c.heard.contains('<') && !c.meant.contains('\n')));
    }

    #[test]
    fn names_count_after_three_sessions_and_stay_forgotten() {
        let db = Db::open_in_memory().unwrap();
        let text = "Yesterday I met Priyanka in Howrah. Then PowerShell opened. The English class is on Monday.";
        assert_eq!(names_in(text), ["Priyanka", "Howrah", "PowerShell"]);
        for _ in 0..2 {
            from_session(&db, text, &["en".into(), "hi".into()]).unwrap();
        }
        assert_eq!(load(&db).unwrap().names().count(), 0);
        assert!(load(&db).unwrap().usual_languages().is_empty());
        from_session(&db, text, &["en".into()]).unwrap();
        let l = load(&db).unwrap();
        assert_eq!(l.names().count(), 3);
        assert_eq!(l.usual_languages(), ["en"]);
        change(&db, |l| l.names.iter_mut().filter(|n| n.value == "Howrah").for_each(|n| n.hidden = true)).unwrap();
        from_session(&db, text, &[]).unwrap();
        assert!(!load(&db).unwrap().names().any(|n| n == "Howrah"));
    }
}
