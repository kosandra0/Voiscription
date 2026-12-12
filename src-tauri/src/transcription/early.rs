//! Words that were used before the provider confirmed them.
//!
//! A provider can be late with the final text of a phrase, or add the next words to it. The part that was already used is
//! then found again in the longer text, also when a few of its words were corrected, and only the rest is new.

/// One word, or one character of a script that is written without spaces. `end` is its end in the text (bytes).
struct Token {
    key: String,
    end: usize,
}

fn unspaced(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x9FFF | 0x0E01..=0x0E4F)
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut word = String::new();
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        if c.is_whitespace() {
            if !word.is_empty() {
                out.push(Token { key: std::mem::take(&mut word), end: i });
            }
        } else if unspaced(c) {
            if !word.is_empty() {
                out.push(Token { key: std::mem::take(&mut word), end: i });
            }
            out.push(Token { key: c.to_string(), end });
        } else if c.is_alphanumeric() || (!c.is_ascii() && !"“”‘’¿¡।…—–。，、！？".contains(c)) {
            word.extend(c.to_lowercase());
        } else if word.is_empty() {
            // Punctuation after a finished character belongs to it.
            if let Some(last) = out.last_mut().filter(|t| t.end == i) {
                last.end = end;
            }
        }
    }
    if !word.is_empty() {
        out.push(Token { key: word, end: text.len() });
    }
    out
}

/// The part of `text` after the words of `used`, which came first. Empty when there is nothing new.
pub fn rest(used: &str, text: &str) -> String {
    // Compared by letters, so that "can not" and "cannot" are the same.
    let a: Vec<char> = tokens(used).into_iter().flat_map(|t| t.key.chars().collect::<Vec<_>>()).collect();
    if a.is_empty() {
        return text.trim().to_string();
    }
    let words = tokens(text);
    // Edit distance between all of `used` and every beginning of `text`; the closest beginning is what was used.
    let mut column: Vec<usize> = (0..=a.len()).collect();
    let (mut best, mut from) = (a.len(), 0);
    for w in &words {
        for c in w.key.chars() {
            let mut diagonal = column[0];
            column[0] += 1;
            for (i, ca) in a.iter().enumerate() {
                let cost = diagonal + usize::from(*ca != c);
                diagonal = column[i + 1];
                column[i + 1] = cost.min(column[i] + 1).min(diagonal + 1);
            }
        }
        if column[a.len()] < best {
            (best, from) = (column[a.len()], w.end);
        }
    }
    // Hardly anything in common: the provider began a new text, so all of it is new.
    if best * 10 > a.len() * 6 {
        return text.trim().to_string();
    }
    text[from..]
        .trim_start_matches(|c: char| c.is_whitespace() || ".,!?;:।。，、！？\"”'’)".contains(c))
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::rest;

    #[test]
    fn only_the_new_words_are_left() {
        assert_eq!(rest("hello how are you", "Hello, how are you? I am fine."), "I am fine.");
        assert_eq!(rest("hello how are you", "Hello, how are you?"), "");
        // Corrected, split or joined words of the first part are not typed again.
        assert_eq!(rest("i am not speaking in english", "I am now speaking in English and you"), "and you");
        assert_eq!(rest("he can not go to morrow", "He cannot go tomorrow. Why not?"), "Why not?");
        assert_eq!(rest("मैं कल बाजार", "मैं कल बाज़ार गया था।"), "गया था।");
        assert_eq!(rest("你好吗", "你好吗？我很好。"), "我很好。");
        assert_eq!(rest("", "Everything is new."), "Everything is new.");
        assert_eq!(rest("hello how are you", "I am fine."), "I am fine.", "no common words: not a longer version");
        // A shorter final text than the unconfirmed one has nothing new either.
        assert_eq!(rest("so this is the end of it", "So this is the end."), "");
    }
}
