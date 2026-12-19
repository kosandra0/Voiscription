//! Protection against text that nobody said.
//!
//! A model that is given silence, or sound it cannot make sense of, can answer with its own notes ("*   *Self-Correction:* …",
//! "Step 3: …") instead of words. Another source of unwanted text is a provider that sends the last minutes of a talk again.
//! Nothing here sends or logs any text; the checks are pure and unit-tested.

/// Words that only appear in a model's working notes. They count only together with a markup mark such as `*` or a colon.
const NOTES: [&str; 9] = [
    "self-correction",
    "self correction",
    "identify the problem",
    "the prompt asks",
    "the user wants",
    "the user is asking",
    "previous response",
    "i need to condense",
    "check for \"",
];

/// Whether `text` is a model's own notes (markdown bullets, "Step 3:", maths markup) and not what somebody said.
pub fn leaks_reasoning(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    // No speech recogniser writes an asterisk or LaTeX; models writing their notes do.
    let marked = t.starts_with('*')
        || t.contains("**")
        || t.contains(":*")
        || t.contains("*   ")
        || t.contains("\\%")
        || t.contains("\\(")
        || (t.contains('$') && t.contains('\\'));
    if marked {
        return true;
    }
    let lower = t.to_lowercase();
    if lower.contains("self-correction:") || lower.contains("self correction:") {
        return true;
    }
    // "Step 1:", "Step 12:" at the start of a sentence.
    let bytes = lower.as_bytes();
    let mut from = 0;
    while let Some(at) = lower[from..].find("step ") {
        let i = from + at + 5;
        let digits = bytes[i.min(bytes.len())..].iter().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && bytes.get(i + digits) == Some(&b':') {
            return true;
        }
        from = i;
    }
    NOTES.iter().filter(|n| lower.contains(*n)).count() >= 2
}

/// Beginnings that only program code has.
const CODE: [&str; 20] = [
    "for (int ",
    "for(int ",
    "for (let ",
    "for (var ",
    "for (auto ",
    "for (size_t ",
    "#include",
    "int main(",
    "public static ",
    "console.log(",
    "system.out.",
    "printf(",
    "std::",
    "return 0;",
    "```",
    "\\frac",
    "</",
    "<?php",
    "__name__",
    "elif ",
];

/// Where program code begins in `text`. A speech model that is given silence can make code up ("for (int i = 0; i < n;
/// ++i) {"); no recogniser writes spoken words that way. One beginning from `CODE`, an open "if (" or two different signs
/// of code are needed, so a single bracket or equals sign in a sentence is left alone.
fn code_start(text: &str) -> Option<usize> {
    // ASCII only, so that the positions are the same in `text`.
    let low = text.to_ascii_lowercase();
    let in_word = |i: usize| low[..i].chars().last().is_some_and(char::is_alphanumeric);
    let begins = |c: &&str| low.find(*c).filter(|i| !c.starts_with(char::is_alphabetic) || !in_word(*i));
    let mut first = CODE.iter().filter_map(begins).min();
    for open in ["if (", "while ("] {
        let Some(i) = low.find(open).filter(|i| !in_word(*i)) else { continue };
        let inside = &low[i + open.len()..];
        let condition = inside.split(')').next().unwrap_or(inside);
        if inside.trim().is_empty() || ["==", "!=", "<", ">", "&&", "||"].iter().any(|s| condition.contains(s)) {
            first = Some(first.map_or(i, |f| f.min(i)));
        }
    }
    if first.is_some() {
        return first;
    }
    let signs = ["++", "{", "();", "==", "!=", "&&", "||", "+=", "=>", ";\n", "[i]", "\n    "];
    let found: Vec<usize> = signs.iter().filter_map(|s| low.find(s)).collect();
    if found.len() < 2 {
        return None;
    }
    // The whole sentence with the first sign is code.
    let at = *found.iter().min()?;
    let ends = [". ", "? ", "! ", "। "];
    Some(ends.iter().filter_map(|e| low[..at].rfind(e).map(|i| i + e.len())).max().unwrap_or(0))
}

/// `text` without program code that nobody said: the words before it, or nothing.
pub fn without_code(text: &str) -> &str {
    code_start(text).map_or(text, |i| text[..i].trim_end())
}

/// Whether `text` holds a model's notes or made-up program code.
pub fn unspoken(text: &str) -> bool {
    leaks_reasoning(text) || code_start(text).is_some()
}

/// Whether PCM16 little-endian `pcm` is too quiet to hold speech (room noise only). Such sound is never sent to a model.
pub fn too_quiet(pcm: &[u8]) -> bool {
    let mut sum = 0f64;
    let mut peak = 0i32;
    let mut n = 0u64;
    for s in pcm.chunks_exact(2) {
        let v = i16::from_le_bytes([s[0], s[1]]) as i32;
        sum += (v as f64) * (v as f64);
        peak = peak.max(v.abs());
        n += 1;
    }
    if n == 0 {
        return true;
    }
    let rms = (sum / n as f64).sqrt();
    rms < 60.0 && peak < 1200
}

/// Words after a time that show a four-digit number is a time of day.
const AFTER_TIME: [&str; 14] =
    ["ist", "utc", "gmt", "est", "pst", "cst", "hours", "hrs", "hr", "am", "pm", "a.m", "p.m", "o'clock"];

/// "0204 IST" -> "02:04 IST", "the time is 0930" -> "the time is 09:30". Only a four-digit number that is a possible time
/// (00:00 to 23:59) and has a sign that it is one: a time zone, "hours", am/pm after it, or the word "time" just before it.
/// Years (1930), codes and amounts are left alone.
pub fn colon_times(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let plain = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for (i, w) in words.iter().enumerate() {
        let core = w.trim_end_matches(['.', ',', ';', '!', '?']);
        let tail = &w[core.len()..];
        let digits: Vec<u32> = core.chars().filter_map(|c| c.to_digit(10)).collect();
        let is_time = core.len() == 4
            && digits.len() == 4
            && core.is_ascii()
            && digits[0] * 10 + digits[1] <= 23
            && digits[2] * 10 + digits[3] <= 59;
        let marked = is_time
            && (words.get(i + 1).is_some_and(|n| AFTER_TIME.contains(&plain(n).as_str()))
                || words[i.saturating_sub(3)..i].iter().any(|p| plain(p) == "time"));
        if marked {
            out.push(format!("{}:{}{}", &core[..2], &core[2..], tail));
        } else {
            out.push((*w).to_string());
        }
    }
    out.join(" ")
}

fn norm(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect()
}

/// How many words of `text` are a repetition of what was typed just before (`typed`, its last part). `text` is repeated when
/// it is contained in the recent words (four words or more), or begins with a stretch of them (eight words or more); a single
/// word is repeated only when it is the last word again.
///
/// Returns the number of leading words of `text` to leave out, in `text`'s own word count (`text.split_whitespace()`).
pub fn repeated_words(typed: &str, text: &str) -> usize {
    let new: Vec<&str> = text.split_whitespace().collect();
    let key = norm(text);
    if key.is_empty() || key.len() != new.len() {
        return 0;
    }
    let recent_all = norm(typed);
    // A short phrase is a repetition only when it came right after itself; a long text can come from far back.
    let reach = if key.len() < 8 { 40 } else { 600 };
    let recent = &recent_all[recent_all.len().saturating_sub(reach)..];
    if key.len() == 1 {
        let long = key[0].chars().count() >= 4;
        return usize::from(long && recent.last() == Some(&key[0]));
    }
    // The whole text again, anywhere in the recent words.
    if key.len() >= 4 && recent.windows(key.len()).any(|w| w == key.as_slice()) {
        return key.len();
    }
    // The beginning of the text again, and then new words.
    let mut best = 0;
    for k in (8..key.len()).rev() {
        if recent.windows(k).any(|w| w == &key[..k]) {
            best = k;
            break;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_models_notes_are_not_speech() {
        for notes in [
            "*   *Self-Correction:* The prompt asks for \"the number of ways to choose 3 distinct integers\".",
            "*   *Conclusion:* The *   * Yeh kya kar raha hai?",
            "*   *Step 1: Identify the problem:* The user wants to know the best way to get from the airport.",
            "*Step 3: Check for \"100%\":* *   $100\\% = 1.00",
            "Step 2: add the numbers",
            "Self-Correction: I need to condense it.",
        ] {
            assert!(leaks_reasoning(notes), "{notes}");
        }
        for speech in [
            "This is Musafir the developer. I'm testing Voiscription version 1.9.3.",
            "The user wants a faster app, so we made it faster.",
            "Step by step, we went home.",
            "मैं कल बाज़ार गया था।",
            "Yeh kya kar raha hai?",
            "",
        ] {
            assert!(!leaks_reasoning(speech), "{speech}");
        }
    }

    #[test]
    fn made_up_program_code_is_not_speech() {
        let code = "for (int i = 0; i < n; ++i) {\n            if (s == '1') {";
        assert_eq!(without_code(code), "");
        assert_eq!(without_code("For (int i"), "");
        assert_eq!(without_code("if ("), "");
        assert_eq!(without_code("32-bit and 64-bit. For (int i = 0; i < n; ++i) {"), "32-bit and 64-bit.");
        assert_eq!(without_code("It works. x += 1; y == 2"), "It works.");
        assert_eq!(without_code("मैं घर गया। x == y && z"), "मैं घर गया।");
        for speech in [
            "For integers we use a loop, if you want.",
            "If (and only if) it rains, we stay home.",
            "Use the {toggle} key.",
            "Is a == b here?",
            "The price is < 100 rupees (about 2 dollars).",
            "Press Ctrl+Shift+Space; then speak.",
            "मैं कल बाज़ार गया था।",
            "",
        ] {
            assert_eq!(without_code(speech), speech);
            assert!(!unspoken(speech), "{speech}");
        }
    }

    #[test]
    fn a_spoken_time_gets_its_colon() {
        assert_eq!(colon_times("The current time is 0204 IST."), "The current time is 02:04 IST.");
        assert_eq!(colon_times("It is 1730 hours, so go."), "It is 17:30 hours, so go.");
        assert_eq!(colon_times("The time is 0930."), "The time is 09:30.");
        assert_eq!(colon_times("Meet at 0815 am"), "Meet at 08:15 am");
        // Years, codes and times that already have a colon stay as they are.
        for same in [
            "In 1930 we moved.",
            "My code is 0204 today",
            "Pay 2000 rupees",
            "At 02:04 IST",
            "It was 2460 IST",
            "The time is 2574",
        ] {
            assert_eq!(colon_times(same), same);
        }
    }

    #[test]
    fn room_noise_is_not_sent_to_a_model() {
        let silence = vec![0u8; 32_000];
        assert!(too_quiet(&silence));
        let hiss: Vec<u8> = (0..16_000).flat_map(|i| (((i % 7) as i16 - 3) * 8).to_le_bytes()).collect();
        assert!(too_quiet(&hiss));
        let voice: Vec<u8> = (0..16_000).flat_map(|i| (((i % 40) as i16 - 20) * 150).to_le_bytes()).collect();
        assert!(!too_quiet(&voice));
        assert!(too_quiet(&[]));
    }

    #[test]
    fn words_that_were_typed_a_moment_ago_are_not_typed_again() {
        let typed = "so today we looked at the new design and then we talked about the plan for next week";
        // The same words again.
        assert_eq!(repeated_words(typed, "We talked about the plan for next week."), 8);
        // Not a repetition: new words, and a short phrase that was said again on purpose.
        assert_eq!(repeated_words(typed, "Next we will build it."), 0);
        assert_eq!(repeated_words(typed, "the plan"), 0);
        // The start of a long text is the old text, the end is new.
        let again = "so today we looked at the new design and then we talked about the plan for next week and more";
        assert_eq!(repeated_words(typed, again), 18);
        // One word twice at the end ("process. process.").
        assert_eq!(repeated_words("testing the transcription process.", "process."), 1);
        assert_eq!(repeated_words("testing the transcription process.", "done."), 0);
        assert_eq!(repeated_words("it is so so", "so"), 0, "short words are said twice on purpose");
        assert_eq!(repeated_words("", "Hello there everyone."), 0);
    }
}
