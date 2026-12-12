//! Which languages a text is written in, for the labels in the library. Works on this PC only.
//! The result is an estimate from the script and common words; a provider's own answer is preferred when it gives one.

use whatlang::{Detector, Lang};

/// Languages told apart by letter statistics, with their codes. Kept short: more candidates mean more wrong guesses.
const LATIN: &[(Lang, &str)] = &[
    (Lang::Eng, "en"),
    (Lang::Spa, "es"),
    (Lang::Fra, "fr"),
    (Lang::Deu, "de"),
    (Lang::Por, "pt"),
    (Lang::Ita, "it"),
    (Lang::Nld, "nl"),
    (Lang::Pol, "pl"),
    (Lang::Tur, "tr"),
    (Lang::Vie, "vi"),
    (Lang::Ind, "id"),
    (Lang::Swe, "sv"),
    (Lang::Ces, "cs"),
];
const CYRILLIC: &[(Lang, &str)] = &[(Lang::Rus, "ru"), (Lang::Ukr, "uk"), (Lang::Bul, "bg"), (Lang::Srp, "sr")];
const DEVANAGARI: &[(Lang, &str)] = &[(Lang::Hin, "hi"), (Lang::Mar, "mr"), (Lang::Nep, "ne")];

/// Very common short words, for phrases too short for statistics.
const COMMON: &[(&str, &str)] = &[
    (
        "en",
        "the is are am i you he she it we they and to of what this that was my have not with for how can will do be \
         your hello",
    ),
    (
        "es",
        "el los las es está estoy yo tú y por qué cómo muy hola gracias una con pero mi se del quiero soy para hoy tengo",
    ),
    ("fr", "le les est je tu il et une des vous nous avec pas bonjour que"),
    ("de", "der die das ist ich du und nicht ein eine mit wir hallo zu"),
    ("pt", "os é eu você não uma com muito obrigado olá em para estou"),
    ("it", "il è io sono che non una con ciao grazie molto di per"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Script {
    Latin,
    Cyrillic,
    Arabic,
    Devanagari,
    Han,
    /// Scripts used by one main language.
    Only(&'static str),
}

fn script(c: char) -> Option<Script> {
    use Script::*;
    Some(match c as u32 {
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => Latin,
        0x370..=0x3FF => Only("el"),
        0x400..=0x52F => Cyrillic,
        0x530..=0x58F => Only("hy"),
        0x590..=0x5FF => Only("he"),
        0x600..=0x6FF | 0x750..=0x77F => Arabic,
        // The danda (0x964, 0x965) is shared by Indian scripts.
        0x900..=0x963 | 0x966..=0x97F => Devanagari,
        0x980..=0x9FF => Only("bn"),
        0xA00..=0xA7F => Only("pa"),
        0xA80..=0xAFF => Only("gu"),
        0xB00..=0xB7F => Only("or"),
        0xB80..=0xBFF => Only("ta"),
        0xC00..=0xC7F => Only("te"),
        0xC80..=0xCFF => Only("kn"),
        0xD00..=0xD7F => Only("ml"),
        0xD80..=0xDFF => Only("si"),
        0xE00..=0xE7F => Only("th"),
        0x1000..=0x109F => Only("my"),
        0x10A0..=0x10FF => Only("ka"),
        0x1780..=0x17FF => Only("km"),
        0x3040..=0x30FF => Only("ja"),
        0x3400..=0x9FFF => Han,
        0xAC00..=0xD7AF | 0x1100..=0x11FF => Only("ko"),
        _ => return None,
    })
}

fn by_statistics(text: &str, among: &[(Lang, &'static str)]) -> Option<&'static str> {
    let info = Detector::with_allowlist(among.iter().map(|(l, _)| *l).collect()).detect(text)?;
    if !info.is_reliable() && info.confidence() < 0.7 {
        return None;
    }
    among.iter().find(|(l, _)| *l == info.lang()).map(|(_, code)| *code)
}

fn latin(words: &[&str]) -> Option<&'static str> {
    let plain: Vec<String> = words
        .iter()
        .map(|w| {
            let w = w.trim_matches(|c: char| !c.is_alphabetic()).to_lowercase();
            w.split(['\'', '’']).next().unwrap_or("").to_string()
        })
        .collect();
    let mut scores: Vec<(usize, &'static str)> = COMMON
        .iter()
        .map(|(code, list)| {
            let common: Vec<&str> = list.split_whitespace().collect();
            (plain.iter().filter(|w| common.contains(&w.as_str())).count(), *code)
        })
        .collect();
    scores.sort_by_key(|s| std::cmp::Reverse(s.0));
    // Clearly more common words of one language decide; otherwise letter statistics, which need a few words.
    if scores[0].0 >= 1 && scores[0].0 >= scores[1].0 * 2 && (words.len() < 12 || scores[0].0 * 5 >= words.len()) {
        return Some(scores[0].1);
    }
    if words.len() >= 5 {
        return by_statistics(&words.join(" "), LATIN);
    }
    None
}

/// ISO 639-1 codes found in `text`, the most used first. `expected` (language codes) settles scripts shared by
/// several languages. Empty when the text is too short to tell.
pub fn detect(text: &str, expected: &[String]) -> Vec<String> {
    let expects = |code: &str| expected.iter().any(|e| short(e) == code);
    let mut found: Vec<(String, usize)> = Vec::new();
    let mut add = |code: &str, words: usize| match found.iter_mut().find(|(c, _)| c == code) {
        Some((_, n)) => *n += words,
        None => found.push((code.to_string(), words)),
    };
    // Only the beginning: enough for a label, and cheap for hour-long transcripts.
    let text: String = text.chars().take(4000).collect();
    let kana = text.chars().any(|c| script(c) == Some(Script::Only("ja")));
    for sentence in text.split(['.', '?', '!', '।', '॥', '\n', '。', '？', '！']) {
        let mut groups: Vec<(Script, Vec<&str>)> = Vec::new();
        for word in sentence.split_whitespace() {
            let Some(s) = word.chars().find_map(script) else { continue };
            match groups.iter_mut().find(|(g, _)| *g == s) {
                Some((_, w)) => w.push(word),
                None => groups.push((s, vec![word])),
            }
        }
        let mixed = groups.len() > 1;
        for (s, words) in groups {
            let n = words.len();
            match s {
                // One or two English words inside another language are names or loanwords.
                Script::Latin if mixed && n < 3 => {}
                Script::Latin => {
                    if let Some(code) = latin(&words) {
                        add(code, n);
                    }
                }
                Script::Cyrillic => add(by_statistics(&words.join(" "), CYRILLIC).unwrap_or("ru"), n),
                Script::Devanagari => {
                    let code = match (expects("hi"), expects("mr"), expects("ne")) {
                        (false, true, false) => "mr",
                        (false, false, true) => "ne",
                        (true, false, false) => "hi",
                        _ if n < 8 => "hi",
                        _ => by_statistics(&words.join(" "), DEVANAGARI).unwrap_or("hi"),
                    };
                    add(code, n);
                }
                Script::Arabic => {
                    let t = words.concat();
                    let has = |set: &str| t.chars().any(|c| set.contains(c));
                    let code = if has("ٹڈڑںےہ") {
                        "ur"
                    } else if has("پچژگ") {
                        "fa"
                    } else {
                        "ar"
                    };
                    add(code, n);
                }
                Script::Han => {
                    let chars: usize = words.iter().map(|w| w.chars().count()).sum();
                    add(if kana { "ja" } else { "zh" }, chars / 2 + 1);
                }
                Script::Only(code) => add(code, n),
            }
        }
    }
    let total: usize = found.iter().map(|(_, n)| n).sum();
    found.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    // A stray word is not a language of the text. Words in another script are a clearer sign than foreign Latin words.
    let enough = |c: &str| if LATIN.iter().any(|(_, l)| *l == c) { 3 } else { 2 };
    found.into_iter().filter(|(c, n)| *n >= enough(c) || *n * 4 >= total).take(5).map(|(c, _)| c).collect()
}

/// "en-IN" → "en"; Whisper's English names ("hindi") → codes.
pub fn short(code: &str) -> String {
    let l = code.trim().to_lowercase();
    match l.as_str() {
        "english" => "en",
        "hindi" => "hi",
        "spanish" => "es",
        "bengali" => "bn",
        "urdu" => "ur",
        "french" => "fr",
        "german" => "de",
        "portuguese" => "pt",
        "italian" => "it",
        "russian" => "ru",
        "arabic" => "ar",
        "chinese" => "zh",
        "japanese" => "ja",
        "korean" => "ko",
        "marathi" => "mr",
        "tamil" => "ta",
        "telugu" => "te",
        "gujarati" => "gu",
        "punjabi" => "pa",
        other => other.split(['-', '_']).next().unwrap_or(""),
    }
    .to_string()
}

/// The languages of a stored transcript: what was saved with it, otherwise an estimate from its text.
pub fn of_transcript(saved: Option<&str>, text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in saved.unwrap_or("").split(',').map(short).filter(|c| !c.is_empty()) {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    if out.is_empty() {
        detect(text, &[])
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(t: &str) -> Vec<String> {
        detect(t, &[])
    }

    #[test]
    fn single_languages() {
        assert_eq!(d("देखा तो यह जाना सनम प्यार होता है यह दीवाना सनम"), ["hi"]);
        assert_eq!(d("He is going to swim"), ["en"]);
        assert_eq!(d("Hola, ¿cómo estás? Quiero ir a la playa hoy"), ["es"]);
        assert_eq!(d("আমি বাংলায় কথা বলছি"), ["bn"]);
        assert_eq!(d("میں اردو بول رہا ہوں"), ["ur"]);
        assert_eq!(d("今日はいい天気ですね"), ["ja"]);
        assert!(d("").is_empty());
        assert!(d("12 34").is_empty());
    }

    #[test]
    fn switching_languages_lists_each() {
        let l = d(
            "आज मैं बाज़ार जा रहा हूँ। And then I will go to the office. Hoy estoy muy cansado y quiero dormir. আমি ভাত খাই",
        );
        for code in ["hi", "en", "es", "bn"] {
            assert!(l.contains(&code.to_string()), "{code} in {l:?}");
        }
        assert_eq!(
            d("¿Qué pasa con tú dónde estás mi piedra? Mi madre. मेरा नाम আমি এখন মামার সাথে কথা বলছি।"),
            ["es", "bn", "hi"]
        );
        // A product name does not make a Hindi sentence English.
        assert_eq!(d("मैं PowerShell में काम कर रहा हूँ"), ["hi"]);
    }

    #[test]
    fn saved_codes_win_and_names_are_understood() {
        assert_eq!(of_transcript(Some("en-IN, hi-IN, en-US"), "x"), ["en", "hi"]);
        assert_eq!(of_transcript(Some("english"), ""), ["en"]);
        assert_eq!(of_transcript(None, "This is the text"), ["en"]);
        assert_eq!(detect("मी घरी जात आहे", &["mr-IN".into()]), ["mr"]);
    }
}
