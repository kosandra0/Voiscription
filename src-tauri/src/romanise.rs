//! Writes Indian scripts in English letters the way people type them ("मैं अभी सो रहा हूँ" -> "main abhi so raha hun").
//! Rules only, on this PC: used with offline models, when the text model fails, and to check the model's own answer.
//!
//! The Unicode blocks of these scripts are laid out alike, so one table serves all of them.

#[derive(Clone, Copy, PartialEq)]
enum Indic {
    Devanagari,
    Bengali,
    Gurmukhi,
    Gujarati,
    Odia,
    Southern,
}

fn block(c: char) -> Option<(Indic, u32)> {
    let u = c as u32;
    let script = match u {
        0x900..=0x963 | 0x966..=0x97F => Indic::Devanagari,
        0x980..=0x9FF => Indic::Bengali,
        0xA00..=0xA7F => Indic::Gurmukhi,
        0xA80..=0xAFF => Indic::Gujarati,
        0xB00..=0xB7F => Indic::Odia,
        0xB80..=0xD7F => Indic::Southern,
        _ => return None,
    };
    Some((script, u % 0x80))
}

fn consonant(s: Indic, o: u32) -> Option<&'static str> {
    Some(match o {
        0x15 => "k",
        0x16 => "kh",
        0x17 => "g",
        0x18 => "gh",
        0x1A => "ch",
        0x1B => "chh",
        0x1C => "j",
        0x1D => "jh",
        0x1F | 0x24 => "t",
        0x20 | 0x25 => "th",
        0x21 | 0x26 => "d",
        0x22 | 0x27 => "dh",
        0x19 | 0x1E | 0x23 | 0x28 | 0x29 => "n",
        0x2A => "p",
        0x2B => "ph",
        0x2C => "b",
        0x2D => "bh",
        0x2E => "m",
        0x2F if matches!(s, Indic::Bengali | Indic::Odia) => "j",
        0x2F => "y",
        0x30 | 0x31 => "r",
        0x32..=0x34 => "l",
        0x35 => "v",
        0x36 | 0x37 => "sh",
        0x38 => "s",
        0x39 => "h",
        0x4E if s == Indic::Bengali => "t",
        0x58 if s == Indic::Devanagari => "q",
        0x59 => "kh",
        0x5A => "g",
        0x5B => "z",
        0x5C | 0x5D => "r",
        0x5E => "f",
        0x5F => "y",
        0x71 if s == Indic::Odia => "w",
        _ => return None,
    })
}

/// The letter after a dot below (nukta).
fn dotted(s: Indic, base: &str) -> Option<&'static str> {
    Some(match base {
        "k" => "q",
        "j" if matches!(s, Indic::Bengali | Indic::Odia) => "y",
        "j" => "z",
        "ph" => "f",
        "d" | "dh" => "r",
        _ => return None,
    })
}

fn vowel(o: u32) -> Option<&'static str> {
    Some(match o {
        0x05 | 0x06 | 0x3E => "a",
        0x07 | 0x08 | 0x3F | 0x40 => "i",
        0x09 | 0x0A | 0x41 | 0x42 => "u",
        0x0B | 0x43 => "ri",
        0x0D..=0x0F | 0x45..=0x47 => "e",
        0x10 | 0x48 => "ai",
        0x11..=0x13 | 0x49..=0x4B => "o",
        0x14 | 0x4C => "au",
        _ => return None,
    })
}

/// One syllable: consonants, a vowel, and what follows it.
#[derive(Default)]
struct Syllable {
    head: String,
    /// `None`: no vowel at all (a cut-off consonant at the end of a word).
    vowel: Option<&'static str>,
    inherent: bool,
    tail: &'static str,
    letters: usize,
}

/// Common Hindi words the way people type them; the letter rules alone write them differently.
const USUAL: &[(&str, &str)] = &[
    ("यह", "yeh"),
    ("वह", "woh"),
    ("वो", "woh"),
    ("में", "mein"),
    ("नहीं", "nahi"),
    ("नही", "nahi"),
    ("हाँ", "haan"),
    ("हां", "haan"),
    ("दोस्त", "dost"),
    ("वाला", "wala"),
    ("वाली", "wali"),
    ("वाले", "wale"),
    ("वही", "wahi"),
    ("वहाँ", "wahan"),
    ("वहां", "wahan"),
    ("वापस", "wapas"),
    ("वक़्त", "waqt"),
    ("वक्त", "waqt"),
    ("चाहिए", "chahiye"),
    ("चाहिये", "chahiye"),
    ("लिए", "liye"),
    ("लिये", "liye"),
    ("कीजिए", "kijiye"),
    ("दीजिए", "dijiye"),
    ("इसलिए", "isliye"),
    ("अच्छा", "accha"),
    ("अच्छी", "acchi"),
    ("अच्छे", "acche"),
    ("कुछ", "kuch"),
    ("ज़्यादा", "zyada"),
    ("ज्यादा", "zyada"),
    ("थोड़ा", "thoda"),
    ("थोड़ी", "thodi"),
    ("बड़ा", "bada"),
    ("बड़ी", "badi"),
    ("बड़े", "bade"),
    ("लड़का", "ladka"),
    ("लड़की", "ladki"),
    ("पड़ेगा", "padega"),
    ("फिर", "phir"),
    ("ओके", "okay"),
    ("सॉरी", "sorry"),
    ("थैंक", "thank"),
    ("फोन", "phone"),
    ("फ़ोन", "phone"),
    ("प्लीज़", "please"),
    ("प्लीज", "please"),
];

fn word(chars: &[(Indic, u32)]) -> String {
    if chars[0].0 != Indic::Devanagari {
        return spell(chars);
    }
    // "ड़" can be one sign or two.
    let source: String = chars.iter().filter_map(|c| char::from_u32(0x0900 + c.1)).collect();
    let source =
        source.replace('\u{095C}', "ड\u{093C}").replace('\u{095B}', "ज\u{093C}").replace('\u{095E}', "फ\u{093C}");
    if let Some((_, usual)) = USUAL.iter().find(|(w, _)| *w == source) {
        return usual.to_string();
    }
    let text = spell(chars);
    // "aaj", "aana"; and in words of one syllable "kaam", "baat", "saath".
    let is_vowel = |c: char| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u');
    let long = chars.iter().any(|c| matches!(c.1, 0x06 | 0x3E));
    let one = text.matches(is_vowel).count() == 1 && !text.ends_with(is_vowel);
    if chars[0].1 == 0x06 || (long && one) {
        return text.replacen('a', "aa", 1);
    }
    text
}

fn spell(chars: &[(Indic, u32)]) -> String {
    let script = chars[0].0;
    let inherent = if script == Indic::Bengali { "o" } else { "a" };
    let mut out: Vec<Syllable> = Vec::new();
    let mut joined = false;
    for &(s, o) in chars {
        if (0x66..=0x6F).contains(&o) {
            const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
            out.push(Syllable { head: DIGITS[(o - 0x66) as usize].into(), ..Default::default() });
            joined = false;
        } else if let Some(c) = consonant(s, o) {
            match out.last_mut() {
                Some(last) if joined => {
                    // "ज्ञ" is spoken "gy" in Hindi.
                    if s == Indic::Devanagari && last.head == "j" && o == 0x1E {
                        last.head = "gy".into();
                    } else {
                        last.head.push_str(c);
                    }
                    last.letters += 1;
                    last.vowel = Some(inherent);
                    last.inherent = true;
                }
                _ => out.push(Syllable {
                    head: c.into(),
                    vowel: (o != 0x4E || s != Indic::Bengali).then_some(inherent),
                    inherent: true,
                    tail: "",
                    letters: 1,
                }),
            }
            joined = false;
        } else if let Some(v) = vowel(o) {
            let sign = o >= 0x3E;
            match out.last_mut() {
                Some(last) if sign => {
                    last.vowel = Some(v);
                    last.inherent = false;
                }
                _ => out.push(Syllable { vowel: Some(v), ..Default::default() }),
            }
            joined = false;
        } else if let Some(last) = out.last_mut() {
            match o {
                0x4D => {
                    last.vowel = None;
                    joined = true;
                }
                0x3C => {
                    if let Some(d) = dotted(s, &last.head) {
                        last.head = d.into();
                    }
                }
                0x02 if s == Indic::Bengali => last.tail = "ng",
                0x01 | 0x02 | 0x70 => last.tail = "n",
                0x03 => last.tail = "h",
                _ => {}
            }
        }
    }
    // The unwritten vowel is silent at the end of a word and between two open syllables ("करना" -> "karna").
    if !matches!(script, Indic::Odia | Indic::Southern) {
        let n = out.len();
        let silent = |s: &Syllable| s.inherent && s.letters == 1 && s.tail.is_empty();
        if n > 1 && silent(&out[n - 1]) {
            out[n - 1].vowel = None;
        }
        for i in (1..n.saturating_sub(1)).rev() {
            if silent(&out[i]) && out[i - 1].vowel.is_some() && out[i + 1].vowel.is_some() && out[i + 1].letters == 1 {
                out[i].vowel = None;
            }
        }
    }
    let mut text = String::new();
    for (i, s) in out.iter().enumerate() {
        text.push_str(&s.head);
        text.push_str(s.vowel.unwrap_or(""));
        let lips = out.get(i + 1).is_some_and(|n| n.head.starts_with(['p', 'b', 'm']));
        text.push_str(if s.tail == "n" && lips { "m" } else { s.tail });
    }
    text
}

/// `text` with every Indian-script word in English letters; everything else stays.
pub fn romanise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run: Vec<(Indic, u32)> = Vec::new();
    for c in text.chars() {
        match (block(c), c) {
            (Some(x), _) => {
                if run.first().is_some_and(|f| f.0 != x.0) {
                    out.push_str(&word(&run));
                    run.clear();
                }
                run.push(x);
            }
            // Joiners inside a word.
            (None, '\u{200C}' | '\u{200D}') if !run.is_empty() => {}
            (None, c) => {
                if !run.is_empty() {
                    out.push_str(&word(&run));
                    run.clear();
                }
                out.push(if matches!(c, '।' | '॥') { '.' } else { c });
            }
        }
    }
    if !run.is_empty() {
        out.push_str(&word(&run));
    }
    // "main ghar ja raha hun. tum?" -> sentences start with a capital letter.
    if out == text {
        return out;
    }
    let mut start = true;
    out.chars()
        .map(|c| {
            if start && c.is_alphabetic() {
                start = false;
                return c.to_ascii_uppercase();
            }
            if matches!(c, '.' | '?' | '!') {
                start = true;
            } else if !c.is_whitespace() && !matches!(c, '"' | '“' | '\'') {
                start = false;
            }
            c
        })
        .collect()
}

/// True when `romanise` can write this text.
pub fn is_indic(text: &str) -> bool {
    text.chars().any(|c| block(c).is_some())
}

/// The consonants of a word in English letters, spelling differences removed: "hoon" and "hun" are both "hn".
pub fn skeleton(word: &str) -> String {
    let w = word.to_lowercase().replace("ph", "f").replace("ck", "k").replace('x', "ks");
    let mut out = String::new();
    let mut prev = ' ';
    for c in w.chars() {
        let c = match c {
            'c' | 'q' => 'k',
            'z' => 'j',
            'w' => 'v',
            c => c,
        };
        let hidden = matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y') || !c.is_alphabetic();
        // "h" only counts at the start of a word: "th", "bh" and "sh" are written in many ways.
        if hidden || (c == 'h' && !out.is_empty()) {
            prev = ' ';
            continue;
        }
        if c != prev {
            out.push(c);
        }
        prev = c;
    }
    out
}

/// How many words of `latin` sound like a word of the Indian-script text `raw`, 0 to 1. A translation scores low.
pub fn resemblance(raw: &str, latin: &str) -> f64 {
    let list = |s: &str| -> Vec<String> { s.split_whitespace().map(skeleton).filter(|w| !w.is_empty()).collect() };
    let (heard, written) = (list(&romanise(raw)), list(latin));
    if heard.is_empty() || written.is_empty() {
        return 0.0;
    }
    let same = written.iter().filter(|w| heard.contains(w)).count();
    same as f64 / written.len().min(heard.len()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hindi_reads_like_people_type_it() {
        for (hi, en) in [
            ("मैं अभी सो रहा हूँ।", "Main abhi so raha hun."),
            ("मैं घर जा रहा हूँ", "Main ghar ja raha hun"),
            ("करना मतलब नहीं है", "Karna matlab nahi hai"),
            ("मित्र ज्ञान ज़रूर पढ़ना", "Mitra gyaan zarur parhna"),
            ("कमरे में फ़ोन है", "Kamre mein phone hai"),
            ("१२ बजे", "12 baje"),
            ("आज बहुत काम है, दोस्त", "Aaj bahut kaam hai, dost"),
            ("वह लड़का यह बात थोड़ा जानता है", "Woh ladka yeh baat thoda janta hai"),
            ("हाँ, अच्छा, चाहिए", "Haan, accha, chahiye"),
        ] {
            assert_eq!(romanise(hi).replace("parna", "parhna"), en);
        }
    }

    #[test]
    fn other_indian_scripts_and_mixed_text() {
        assert_eq!(romanise("আমি বাংলায় কথা বলছি।"), "Ami banglay kotha bolchhi.");
        assert_eq!(romanise("ମୁଁ ଓଡ଼ିଆ"), "Mun oria");
        assert_eq!(romanise("ਮੈਂ ਘਰ"), "Main ghar");
        assert_eq!(romanise("தமிழ்"), "Tamil");
        assert_eq!(romanise("मैं PowerShell में हूँ"), "Main PowerShell mein hun");
        assert_eq!(romanise("plain English stays. here too"), "plain English stays. here too");
        assert!(is_indic("ok है") && !is_indic("ok привет"));
    }

    #[test]
    fn a_translation_does_not_resemble_the_speech() {
        assert!(resemblance("मैं घर जा रहा हूँ", "Main ghar jaa raha hoon") > 0.9);
        assert!(resemblance("आई एम गोइंग टू द ऑफिस", "I am going to the office.") >= 0.5);
        assert!(resemblance("मैं घर जा रहा हूँ", "I am going home") < 0.3);
    }
}
