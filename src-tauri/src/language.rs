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
         your hello don't doesn't didn't want now please where when there here been was were would could should",
    ),
    (
        "es",
        "el los las es está estoy yo tú y por qué cómo muy hola gracias una con pero mi se del quiero soy para hoy tengo \
         hablo habla hablas español buenos días noches puedo tienes ella nosotros usted también aquí",
    ),
    ("fr", "le les est je tu il et une des vous nous avec pas bonjour que"),
    ("de", "der die das ist ich du und nicht ein eine mit wir hallo zu"),
    ("pt", "os é eu você não uma com muito obrigado olá em para estou"),
    ("it", "il è io sono che non una con ciao grazie molto di per"),
    ("id", "saya kamu anda dan yang tidak adalah dengan untuk sudah akan bisa apa selamat terima kasih kami mereka"),
];

/// Indian languages written in English letters. Letter statistics know nothing of them and answer Indonesian, French
/// or Spanish instead. Only words that are not common in other languages are listed.
const ROMANISED: &[(&str, &str)] = &[
    (
        "hi",
        "hai hain hoon hun tha thi thay mera meri mere tera teri tere tumhara hamara aap aapka aapko kya kyu kyun kyon \
         kaise kaisa kaisi kahan kahaan nahi nahin nai haan bhai yaar accha acha achha theek thik karo karna karne karke \
         karta karti karte raha rahi rahe hua hui gaya gayi gaye abhi aur lekin phir bhi yeh woh isko usko iska uska \
         uske iske matlab kuch kuchh sab bolo bolna bola dekho dekh chalo chal mujhe tujhe tumhe hum humko apna apni \
         apne wala wali wale baat kaam ghar paisa paise kitna kitne kab kal aaj sirf bahut bohot jab tab agar magar \
         liye saath pata chahiye hoga hogi honge diya liya kiya jaana jao aao batao suno arre achcha zyada thoda khana \
         khaana mujhko tumko unko inko raho rahunga karunga karenge jaunga aaya aayi dena lena bana banao wahan \
         yahan yahaan wahaan kisko kiska kaun aise waise itna utna",
    ),
    (
        "bn",
        "ami tumi apni amar tomar apnar kemon achho acho achen bhalo korchi korchhi korbo korte kore hobe jabo jacchi \
         jachhi khabo bolchi bolchhi kothay keno ekhon ebong kintu amra tomra tara ache achhe nei bhalobashi dhonnobad",
    ),
    (
        "or",
        "mun mu tume apana mora tora kana kahinki kemiti karuchi karuchhi jauchi jauchhi khauchi kahuchi kahuchhi \
         heuchi heuchhi achhi bhala nuhen aame semane dhanyabad",
    ),
    ("mr", "aahe ahe aahet ahet nahi kay kasa kashi mala tula majha majhi tujha karto karte ani aani hoto ghari tumhi"),
    ("pa", "tusi tussi assi sada tuhada kiddan haiga haan vich nahi kivein sat sri akal"),
    ("gu", "tame kem chho nathi maru taru shu hato hati tamne mane saru"),
    ("ta", "naan neenga enna epdi eppadi irukku irukken illa vanakkam romba nalla seri unga enga"),
    ("te", "nenu meeru enti ela unnaru unnara undi ledu bagunnara cheppu namaskaram naaku"),
];

/// Words of the lists above that are English words or names too, so they prove nothing in an English sentence.
const ENGLISH_TOO: &str =
    "mere hum tab jab agar nai sab illa ache nei mora mala seri ela mu kal tha kana sat sri kay ani \
                           chal diya matlab dena lena bana main baat";

/// English words as recognisers write them in Devanagari by accident, in the middle of an English sentence.
const ENGLISH_IN_DEVANAGARI: &[(&str, &str)] = &[
    ("द", "the"),
    ("दी", "the"),
    ("दि", "the"),
    ("ए", "a"),
    ("अ", "a"),
    ("एन", "an"),
    ("एंड", "and"),
    ("ऐंड", "and"),
    ("एण्ड", "and"),
    ("ऑफ", "of"),
    ("ऑफ़", "of"),
    ("इज", "is"),
    ("इज़", "is"),
    ("इट", "it"),
    ("इन", "in"),
    ("ऑन", "on"),
    ("ऐट", "at"),
    ("एट", "at"),
    ("टू", "to"),
    ("फॉर", "for"),
    ("फ़ॉर", "for"),
    ("विद", "with"),
    ("फ्रॉम", "from"),
    ("नॉट", "not"),
    ("नो", "no"),
    ("यस", "yes"),
    ("येस", "yes"),
    ("दैट", "that"),
    ("दिस", "this"),
    ("देयर", "there"),
    ("यू", "you"),
    ("आई", "I"),
    ("माय", "my"),
    ("माई", "my"),
    ("वी", "we"),
    ("ही", "he"),
    ("शी", "she"),
    ("बट", "but"),
    ("सो", "so"),
    ("वॉट", "what"),
    ("व्हाट", "what"),
    ("वॉज", "was"),
    ("वाज", "was"),
    ("हैव", "have"),
    ("कैन", "can"),
    ("विल", "will"),
    ("डू", "do"),
    ("नाउ", "now"),
    ("नाऊ", "now"),
    ("ओके", "okay"),
    ("ऑर", "or"),
    ("हाउ", "how"),
    ("व्हेन", "when"),
    ("वेन", "when"),
    ("व्हेयर", "where"),
    ("प्लीज", "please"),
    ("प्लीज़", "please"),
];

/// Words in the wrong letters, in a text where every language should be in its own script.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slip {
    /// Hindi or another Indian language written in English letters.
    Romanised,
    /// One or two words in an Indian script inside an English sentence: mostly misheard English.
    Stray,
}

const SENTENCE_ENDS: [char; 6] = ['.', '?', '!', '।', '॥', '\n'];

struct Clause {
    latin: usize,
    indic: usize,
    /// Words of one Indian language in English letters.
    romanised: usize,
}

fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| c.is_ascii_punctuation() || "।॥“”‘’…—–".contains(c))
}

fn clause(sentence: &str) -> Clause {
    let mut latin: Vec<String> = Vec::new();
    let mut indic = 0;
    for word in sentence.split_whitespace().map(bare) {
        match word.chars().find_map(script) {
            Some(Script::Latin) => latin.push(word.to_lowercase()),
            Some(_) if crate::romanise::is_indic(word) => indic += 1,
            _ => {}
        }
    }
    let of = |list: &str| {
        let hit = |w: &&String| {
            list.split_whitespace().any(|x| x == w.as_str()) && !ENGLISH_TOO.split_whitespace().any(|x| x == w.as_str())
        };
        latin.iter().filter(hit).count()
    };
    Clause { latin: latin.len(), indic, romanised: ROMANISED.iter().map(|(_, list)| of(list)).max().unwrap_or(0) }
}

/// The first sentence with words in the wrong letters decides.
pub fn slip(text: &str) -> Option<Slip> {
    let mut stray = None;
    for sentence in text.split(SENTENCE_ENDS) {
        let c = clause(sentence);
        if c.romanised >= 2 || (c.romanised == 1 && c.latin <= 2 && c.indic == 0) {
            return Some(Slip::Romanised);
        }
        if (1..=2).contains(&c.indic) && c.latin >= 4 && c.romanised == 0 {
            stray = Some(Slip::Stray);
        }
    }
    stray
}

/// Puts the commonest English words back that a recogniser wrote in Devanagari inside an English sentence: "I went to द
/// market". Sentences in Hindi and real Hindi words stay as they are.
pub fn english_again(text: &str) -> String {
    if !crate::romanise::is_indic(text) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for sentence in text.split_inclusive(SENTENCE_ENDS) {
        let c = clause(sentence);
        if c.indic == 0 || c.latin < 3 || c.indic * 3 > c.latin || c.romanised > 0 {
            out.push_str(sentence);
            continue;
        }
        let mut first = true;
        for piece in sentence.split_inclusive(char::is_whitespace) {
            let word = bare(piece.trim_end());
            match ENGLISH_IN_DEVANAGARI.iter().find(|(wrong, _)| *wrong == word) {
                Some((_, right)) => {
                    let mut right = right.to_string();
                    if first {
                        right[..1].make_ascii_uppercase();
                    }
                    out.push_str(&piece.replacen(word, &right, 1));
                }
                None => out.push_str(piece),
            }
            first &= word.is_empty();
        }
    }
    out
}

/// Everyday words, which are no names although they were written with a capital.
pub fn is_everyday(word: &str) -> bool {
    let w = word.to_lowercase();
    COMMON.iter().chain(ROMANISED).any(|(_, list)| list.split_whitespace().any(|x| x == w))
}

/// Letters and signs that give a language away.
fn telltale(words: &[&str]) -> Option<&'static str> {
    let has = |set: &str| words.iter().any(|w| w.chars().any(|c| set.contains(c)));
    [("es", "ñ¿¡"), ("pt", "ãõ"), ("de", "ß"), ("pl", "łżś"), ("tr", "ğı"), ("vi", "đơưạ"), ("sv", "å")]
        .into_iter()
        .find(|(_, set)| has(set))
        .map(|(code, _)| code)
}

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

/// The language of a Latin-letter clause, and whether words prove it (letter statistics alone are a guess).
fn latin(words: &[&str]) -> Option<(&'static str, bool)> {
    let plain: Vec<String> =
        words.iter().map(|w| w.trim_matches(|c: char| !c.is_alphabetic()).to_lowercase()).collect();
    let count = |list: &str| {
        let common: Vec<&str> = list.split_whitespace().collect();
        let stem = |w: &String| w.split(['\'', '’']).next().unwrap_or("").to_string();
        plain.iter().filter(|w| common.contains(&w.as_str()) || common.contains(&stem(w).as_str())).count()
    };
    let best = |lists: &[(&'static str, &str)]| {
        let mut scores: Vec<(usize, &'static str)> = lists.iter().map(|(code, list)| (count(list), *code)).collect();
        scores.sort_by_key(|s| std::cmp::Reverse(s.0));
        (scores[0], scores[1].0)
    };
    let ((n, code), _) = best(ROMANISED);
    let (mut top, mut second) = best(COMMON);
    if let Some(t) = telltale(words) {
        if top.1 == t {
            top.0 += 2;
        } else if top.0 < 3 {
            second = 0;
            top = (2, t);
        }
    }
    // English words are common inside Hindi speech ("file download karo"), Hindi words are rare inside English.
    if n >= 1 && n * 6 >= words.len() && n * 3 >= top.0 {
        return Some((code, n >= 2 || words.len() <= 4));
    }
    // Clearly more common words of one language decide; otherwise letter statistics, which need a few words.
    if top.0 >= 1 && top.0 >= second * 2 && (words.len() < 12 || top.0 * 5 >= words.len()) {
        return Some((top.1, top.0 >= 2 || top.1 == "en"));
    }
    if words.len() >= 5 {
        return by_statistics(&words.join(" "), LATIN).map(|code| (code, false));
    }
    None
}

/// ISO 639-1 codes found in `text`, the most used first. `expected` (language codes) settles scripts shared by
/// several languages. Empty when the text is too short to tell.
pub fn detect(text: &str, expected: &[String]) -> Vec<String> {
    let expects = |code: &str| expected.iter().any(|e| short(e) == code);
    let mut found: Vec<(String, usize)> = Vec::new();
    let mut guesses: Vec<(&'static str, usize)> = Vec::new();
    let mut proven: Vec<&'static str> = Vec::new();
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
                    if let Some((code, sure)) = latin(&words) {
                        if sure {
                            proven.push(code);
                        }
                        guesses.push((code, n));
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
    // A guess from letter statistics counts when words of that language were seen too, or when it is the bulk of a text
    // without any Indian language: speech in Hindi written in English letters looks like many other languages.
    let indian = |code: &str| ROMANISED.iter().any(|(c, _)| *c == code);
    let all: usize = guesses.iter().map(|(_, n)| n).sum();
    let mixed_indian = proven.iter().any(|c| indian(c));
    for (code, n) in &guesses {
        let same: usize = guesses.iter().filter(|(c, _)| c == code).map(|(_, n)| n).sum();
        if proven.contains(code) || (!mixed_indian && same * 2 >= all) {
            add(code, *n);
        }
    }
    let total: usize = found.iter().map(|(_, n)| n).sum();
    found.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    // A stray word is not a language of the text. Words in another script are a clearer sign than foreign Latin words.
    // In a long text a few words are a quotation or a misheard phrase.
    let enough = |c: &str| if LATIN.iter().any(|(_, l)| *l == c) { 3.max(total / 50) } else { 2.max(total / 100) };
    found.into_iter().filter(|(c, n)| *n >= enough(c) || *n * 4 >= total).take(5).map(|(c, _)| c).collect()
}

/// Languages the translator offers: code, English name for the instruction, and whether it is written in Latin letters.
pub const TARGETS: &[(&str, &str, bool)] = &[
    ("ar", "Arabic", false),
    ("as", "Assamese", false),
    ("bn", "Bengali", false),
    ("bg", "Bulgarian", false),
    ("my", "Burmese", false),
    ("ca", "Catalan", true),
    ("zh-Hans", "Chinese (Simplified)", false),
    ("zh-Hant", "Chinese (Traditional)", false),
    ("hr", "Croatian", true),
    ("cs", "Czech", true),
    ("da", "Danish", true),
    ("nl", "Dutch", true),
    ("en", "English", true),
    ("et", "Estonian", true),
    ("fil", "Filipino", true),
    ("fi", "Finnish", true),
    ("fr", "French", true),
    ("de", "German", true),
    ("el", "Greek", false),
    ("gu", "Gujarati", false),
    ("he", "Hebrew", false),
    ("hi", "Hindi", false),
    ("hu", "Hungarian", true),
    ("id", "Indonesian", true),
    ("it", "Italian", true),
    ("ja", "Japanese", false),
    ("jv", "Javanese", true),
    ("kn", "Kannada", false),
    ("kk", "Kazakh", false),
    ("km", "Khmer", false),
    ("ko", "Korean", false),
    ("lo", "Lao", false),
    ("ms", "Malay", true),
    ("ml", "Malayalam", false),
    ("mr", "Marathi", false),
    ("ne", "Nepali", false),
    ("no", "Norwegian", true),
    ("or", "Odia", false),
    ("fa", "Persian", false),
    ("pl", "Polish", true),
    ("pt", "Portuguese", true),
    ("pa", "Punjabi", false),
    ("ro", "Romanian", true),
    ("ru", "Russian", false),
    ("sa", "Sanskrit", false),
    ("sr", "Serbian", false),
    ("si", "Sinhala", false),
    ("sk", "Slovak", true),
    ("es", "Spanish", true),
    ("sw", "Swahili", true),
    ("sv", "Swedish", true),
    ("ta", "Tamil", false),
    ("te", "Telugu", false),
    ("th", "Thai", false),
    ("tr", "Turkish", true),
    ("uk", "Ukrainian", false),
    ("ur", "Urdu", false),
    ("vi", "Vietnamese", true),
];

/// Name and "written in Latin letters" of a translation target.
pub fn target(code: &str) -> Option<(&'static str, bool)> {
    TARGETS.iter().find(|(c, _, _)| *c == code).map(|(_, name, latin)| (*name, *latin))
}

/// English name of a detected language, for instructions.
pub fn name(code: &str) -> Option<&'static str> {
    if code == "zh" {
        return Some("Chinese");
    }
    target(code).map(|(name, _)| name)
}

/// Share of the letters that are Latin, 0 to 1. Vowel signs of Indian scripts count as letters.
pub fn latin_share(text: &str) -> f64 {
    let (mut latin, mut all) = (0usize, 0usize);
    for s in text.chars().filter_map(script) {
        all += 1;
        latin += usize::from(s == Script::Latin);
    }
    if all == 0 {
        1.0
    } else {
        latin as f64 / all as f64
    }
}

/// Whether both texts are mainly in the same script.
pub fn same_script(a: &str, b: &str) -> bool {
    let main = |t: &str| {
        let mut counts: Vec<(Script, usize)> = Vec::new();
        for s in t.chars().filter_map(script) {
            match counts.iter_mut().find(|(x, _)| *x == s) {
                Some((_, n)) => *n += 1,
                None => counts.push((s, 1)),
            }
        }
        counts.into_iter().max_by_key(|(_, n)| *n).map(|(s, _)| s)
    };
    main(a) == main(b)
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

/// The languages of a stored transcript: what was saved with it, otherwise an estimate from its text. `estimated`: the
/// saved value was an estimate too, so it is worked out again with the current rules.
pub fn of_transcript(saved: Option<&str>, text: &str, estimated: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in saved.filter(|_| !estimated).unwrap_or("").split(',').map(short).filter(|c| !c.is_empty()) {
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

    #[test]
    fn words_in_the_wrong_letters_are_found() {
        for text in [
            "Mujhe chicken biryani khana hai, but I do not want to eat chicken biryani.",
            "I wanted mutton I want to eat plain dosa par mujhe plain dosa nahi khana.",
            "मैं कॉल बाद में करूँगा। Haan bhai.",
            "Ami bhalo achhi, tumi kemon acho?",
        ] {
            assert_eq!(slip(text), Some(Slip::Romanised), "{text}");
        }
        for text in ["I was looking at the दैट building", "We should go there बट not today"] {
            assert_eq!(slip(text), Some(Slip::Stray), "{text}");
        }
        for text in [
            "मुझे chicken biryani खाना है, but I do not want to eat chicken biryani.",
            "मैं कॉल बाद में करूँगा, रुक थोड़ा सा।",
            "Open a new tab when the main file is here. Mere words hum along.",
            "Yo quiero una mala noticia, para mi hermano.",
            "Saya akan pergi ke kantor besok, tapi kamu tidak.",
            "The meeting is on Monday.",
            "",
        ] {
            assert_eq!(slip(text), None, "{text}");
        }
    }

    #[test]
    fn single_english_words_come_back_from_devanagari() {
        assert_eq!(english_again("I went to द market, एंड bought bread."), "I went to the market, and bought bread.");
        assert_eq!(english_again("यस, I think so too."), "Yes, I think so too.");
        for same in ["मैं office जा रहा हूँ", "Tell my friend नमस्ते from me", "वी are", "plain English", "सो जाओ, I said so"]
        {
            assert_eq!(english_again(same), same);
        }
        assert!(is_everyday("And") && is_everyday("Mera") && !is_everyday("Voiscrption"));
    }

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
    fn hindi_in_english_letters_is_hindi() {
        let l = d("Haan bhai, kya kar raha hai? Main abhi ghar pe hun. Kal office jana hai na, to subah jaldi uthna \
                   padega. Usne bola ki paisa baad me dega. Theek hai, koi baat nahi. Okay see you tomorrow then.");
        assert_eq!(l[0], "hi", "{l:?}");
        assert!(l.iter().all(|c| c == "hi" || c == "en"), "{l:?}");
        assert_eq!(d("main abhi sora hu yaar"), ["hi"]);
        assert_eq!(d("file download karo phir mujhe bolo"), ["hi"]);
        assert_eq!(d("ami bhalo achi tumi kemon acho"), ["bn"]);
        assert_eq!(d("mun odia re kahuchi"), ["or"]);
        // English stays English.
        assert_eq!(d("Please download the file and tell me when it is ready"), ["en"]);
    }

    #[test]
    fn a_short_spanish_phrase_is_found() {
        let l = d("I am now speaking in English. मैं अब हिंदी में बोल रहा हूँ। You habla español. আমি বাংলায় কথা বলছি।");
        for code in ["en", "hi", "es", "bn"] {
            assert!(l.contains(&code.to_string()), "{code} in {l:?}");
        }
    }

    #[test]
    fn other_latin_languages_are_still_told_apart() {
        assert_eq!(d("Saya tidak bisa datang hari ini karena sedang sakit"), ["id"]);
        assert_eq!(d("Je suis très content de vous voir avec nous"), ["fr"]);
        assert_eq!(d("Bugün hava çok güzel ve dışarı çıkmak istiyorum"), ["tr"]);
    }

    #[test]
    fn saved_codes_win_and_names_are_understood() {
        assert_eq!(of_transcript(Some("en-IN, hi-IN, en-US"), "x", false), ["en", "hi"]);
        assert_eq!(of_transcript(Some("english"), "", false), ["en"]);
        assert_eq!(of_transcript(None, "This is the text", false), ["en"]);
        assert_eq!(detect("मी घरी जात आहे", &["mr-IN".into()]), ["mr"]);
    }
}
