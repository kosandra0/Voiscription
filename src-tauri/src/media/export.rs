//! Transcript export: TXT, Markdown, and SRT/VTT only when real provider timestamps exist.

use crate::error::{AppError, AppResult};
use crate::language::latin_share;
use crate::romanise::romanise;
use crate::storage::transcripts::{TranscriptDetail, LATIN};

/// The transcript as it reads in one of its translations, for TXT and Markdown. In English letters it keeps its times,
/// because the words are the same; that works for the scripts this PC can respell by itself.
pub fn translated(mut t: TranscriptDetail, language: &str) -> AppResult<TranscriptDetail> {
    let found = t.translations.iter().find(|x| x.language == language).map(|x| x.text.clone());
    t.enhanced_text = Some(found.ok_or_else(|| AppError::NotFound("Translation not found".into()))?);
    t.selected_text_version = format!("translation:{language}");
    if language == LATIN && t.has_timestamps {
        // A timed part may begin in the middle of a sentence, where a capital letter would be wrong.
        let (mut goes_on, mut speaker) = (false, None);
        for s in &mut t.segments {
            let mut text = romanise(&s.text);
            if goes_on && s.speaker == speaker && s.text.trim_start().chars().next().is_some_and(|c| !c.is_ascii()) {
                let at = text.len() - text.trim_start().len();
                if let Some(first) = text.get_mut(at..at + 1) {
                    first.make_ascii_lowercase();
                }
            }
            goes_on = !text.trim_end().ends_with(['.', '?', '!', '…', '"', ')']);
            speaker = s.speaker.clone();
            s.text = text;
        }
        let all: String = t.segments.iter().map(|s| s.text.as_str()).collect();
        t.has_timestamps = latin_share(&all) > 0.95;
    } else {
        t.has_timestamps = false;
    }
    Ok(t)
}

pub fn render(t: &TranscriptDetail, format: &str) -> AppResult<String> {
    match format {
        "txt" => Ok(format!("{}\n", t.selected_text().trim_end())),
        "md" => Ok(markdown(t)),
        "srt" | "vtt" => {
            if !t.has_timestamps {
                return Err(AppError::Validation(
                    "This transcript has no timestamps from the provider, so subtitles cannot be exported. Use TXT or Markdown."
                        .into(),
                ));
            }
            if t.selected_text_version == "enhanced" {
                return Err(AppError::Validation(
                    "Subtitles use the original timed segments. Switch to the original version to export SRT/VTT."
                        .into(),
                ));
            }
            Ok(if format == "srt" { srt(t) } else { vtt(t) })
        }
        _ => Err(AppError::Validation("Unsupported export format".into())),
    }
}

fn markdown(t: &TranscriptDetail) -> String {
    let mut s = format!("# {}\n\n", t.title.trim());
    s.push_str(&format!("- **Date:** {}\n", t.created_at));
    s.push_str(&format!("- **Source:** {}\n", t.source_type));
    if let Some(p) = &t.source_path {
        let name = std::path::Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or(p);
        s.push_str(&format!("- **File:** {name}\n"));
    }
    if let Some(d) = t.duration_ms {
        s.push_str(&format!("- **Duration:** {}\n", clock(d, false)));
    }
    if let Some((name, _)) = t.selected_text_version.strip_prefix("translation:").and_then(crate::language::target) {
        s.push_str(&format!("- **Translated into:** {name}\n"));
    }
    s.push_str(&format!("- **Provider / model:** {} / {}\n", t.provider, t.model));
    if let Some(l) = &t.detected_language {
        s.push_str(&format!("- **Language:** {l}\n"));
    }
    if t.selected_text_version == "enhanced" {
        s.push_str("- **Version:** AI-enhanced (original kept in Voiscription)\n");
    }
    s.push_str("\n---\n\n");
    s.push_str(t.selected_text().trim());
    s.push('\n');
    s
}

fn clock(ms: i64, millis: bool) -> String {
    let ms = ms.max(0);
    let h = ms / 3_600_000;
    let m = (ms / 60_000) % 60;
    let sec = (ms / 1000) % 60;
    if millis {
        format!("{h:02}:{m:02}:{sec:02}.{:03}", ms % 1000)
    } else if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// One subtitle on the screen.
struct Cue {
    start: i64,
    end: i64,
    text: String,
    speaker: Option<String>,
}

/// Letters in one line, and in both lines of a subtitle, as usual for subtitles.
const LINE: usize = 42;
/// Nobody can read a subtitle that is shown for a shorter time.
const READABLE_MS: i64 = 1_000;
/// A word this close to the subtitle before it belongs to it.
const NEAR_MS: i64 = 500;

/// Letters as the eye counts them: vowel signs of Indian scripts stand on the letter before them.
fn width(s: &str) -> usize {
    let sign = |c: char| {
        let n = c as u32;
        (0x0900..0x0D80).contains(&n) && matches!(n % 0x80, 0x00..=0x03 | 0x3C | 0x3E..=0x4D)
    };
    s.chars().filter(|c| !sign(*c)).count()
}

/// Cuts a text into `n` parts of about the same length, between words, after a comma or full stop if one is near.
fn cut(text: &str, n: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let aim = width(text) / n.max(1) + 1;
    for word in text.split_whitespace() {
        let last = out.last().map_or(0, |l| width(l));
        let pause = out.last().is_some_and(|l| l.ends_with([',', '.', '?', '!', '।', '…', ';']));
        if out.len() < n && last > 0 && (last + width(word) / 2 >= aim || (pause && last * 10 >= aim * 7)) {
            out.push(String::new());
        }
        if let Some(l) = out.last_mut() {
            if !l.is_empty() {
                l.push(' ');
            }
            l.push_str(word);
        }
    }
    out
}

/// The timed segments as subtitles that can be read: not too long, and not gone at once.
fn cues(t: &TranscriptDetail) -> Vec<Cue> {
    let mut out: Vec<Cue> = Vec::new();
    for seg in t.segments.iter().filter(|s| !s.text.trim().is_empty()) {
        let (start, end) = (seg.start_ms.unwrap_or(0), seg.end_ms.unwrap_or(0));
        let text = seg.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(last) = out.last_mut() {
            let short = end - start < READABLE_MS || last.end - last.start < READABLE_MS;
            let fits = width(&last.text) + width(&text) < LINE * 2;
            if short && fits && last.speaker == seg.speaker && (0..=NEAR_MS).contains(&(start - last.end)) {
                last.text = format!("{} {text}", last.text);
                last.end = end;
                continue;
            }
        }
        let parts = cut(&text, width(&text).div_ceil(LINE * 2).max(1));
        let all = parts.iter().map(|p| width(p)).sum::<usize>().max(1) as i64;
        let mut before = 0;
        for part in parts {
            let from = start + (end - start) * before / all;
            before += width(&part) as i64;
            let to = start + (end - start) * before / all;
            out.push(Cue { start: from, end: to, text: part, speaker: seg.speaker.clone() });
        }
    }
    for i in 0..out.len() {
        let room = out.get(i + 1).map_or(i64::MAX, |n| n.start);
        out[i].end = out[i].end.max((out[i].start + READABLE_MS).min(room));
    }
    for c in &mut out {
        if width(&c.text) > LINE {
            c.text = cut(&c.text, 2).join("\n");
        }
    }
    out
}

fn srt(t: &TranscriptDetail) -> String {
    let mut s = String::new();
    for (i, c) in cues(t).iter().enumerate() {
        let a = clock(c.start, true).replace('.', ",");
        let b = clock(c.end, true).replace('.', ",");
        s.push_str(&format!("{}\n{a} --> {b}\n{}\n\n", i + 1, c.text));
    }
    s
}

fn vtt(t: &TranscriptDetail) -> String {
    let mut s = String::from("WEBVTT\n\n");
    for c in cues(t) {
        let (a, b) = (clock(c.start, true), clock(c.end, true));
        let speaker = c.speaker.map(|sp| format!("<v {sp}>")).unwrap_or_default();
        s.push_str(&format!("{a} --> {b}\n{speaker}{}\n\n", c.text));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::transcripts::Segment;

    fn detail(segments: Vec<Segment>) -> TranscriptDetail {
        let has = !segments.is_empty();
        TranscriptDetail {
            id: "t".into(),
            title: "Talk".into(),
            source_type: "file".into(),
            source_id: None,
            source_path: Some("C:/x/talk.mp3".into()),
            original_text: "Hello there. General.".into(),
            enhanced_text: None,
            selected_text_version: "original".into(),
            detected_language: Some("en".into()),
            languages: vec!["en".into()],
            provider: "openai".into(),
            model: "whisper-1".into(),
            duration_ms: Some(3_723_000),
            status: "completed".into(),
            created_at: "2026-12-11T10:00:00Z".into(),
            updated_at: "2026-12-11T10:00:00Z".into(),
            is_favorite: false,
            folder: None,
            device: None,
            segments,
            translations: Vec::new(),
            has_timestamps: has,
        }
    }

    fn seg(i: i64, a: i64, b: i64, t: &str) -> Segment {
        Segment {
            id: i.to_string(),
            sequence: i,
            text: t.into(),
            start_ms: Some(a),
            end_ms: Some(b),
            speaker: None,
            is_final: true,
        }
    }

    #[test]
    fn srt_and_vtt_from_segments() {
        let t = detail(vec![seg(0, 0, 1500, " Hello there."), seg(1, 1500, 3_661_005, "General.")]);
        let srt = render(&t, "srt").unwrap();
        assert!(srt.starts_with("1\n00:00:00,000 --> 00:00:01,500\nHello there.\n\n2\n"));
        assert!(srt.contains("00:00:01,500 --> 01:01:01,005"));
        let vtt = render(&t, "vtt").unwrap();
        assert!(vtt.starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:01.500\nHello there."));
    }

    #[test]
    fn subtitles_can_be_read() {
        let long =
            "I attached a call recording here, and I transcribed and translated it, and after that I exported it \
                    as subtitles to see whether they are right.";
        let t = detail(vec![
            seg(0, 0, 2_000, "So, what did they say?"),
            seg(1, 2_100, 2_140, "Yes."),
            seg(2, 10_000, 10_030, "Okay."),
            seg(3, 10_500, 18_500, long),
        ]);
        let c = cues(&t);
        assert_eq!(c[0].text, "So, what did they say? Yes.", "a word shown for 40 ms joins its neighbour");
        assert_eq!((c[1].text.as_str(), c[1].start, c[1].end), ("Okay.", 10_000, 10_500), "shown until the next one");
        assert_eq!(c.len(), 4);
        assert!(c.iter().all(|c| c.text.lines().count() <= 2 && c.text.lines().all(|l| width(l) <= LINE + 8)));
        assert!(c.windows(2).all(|w| w[0].end <= w[1].start && w[0].start < w[0].end));
        assert_eq!((c[2].start, c[3].end), (10_500, 18_500));
        let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(words(&format!("{} {}", c[2].text, c[3].text)), words(long), "no word is lost");
        assert_eq!(width("हिंदी"), 2);
    }

    #[test]
    fn subtitles_in_english_letters_keep_their_times() {
        let mut t = detail(vec![
            seg(0, 0, 1_500, "मैं घर जा रहा हूँ।"),
            seg(1, 1_500, 5_000, "हाँ,"),
            seg(2, 5_000, 9_000, "मुझे जाना है।"),
        ]);
        let latin = crate::storage::transcripts::Translation {
            language: LATIN.into(),
            text: "Main ghar ja raha hun.".into(),
            outdated: false,
            created_at: String::new(),
        };
        t.translations.push(latin);
        let out = translated(t, LATIN).unwrap();
        assert_eq!(render(&out, "txt").unwrap(), "Main ghar ja raha hun.\n");
        assert!(render(&out, "srt").unwrap().contains("00:00:01,500\nMain ghar ja raha hun."));
        let parts: Vec<_> = out.segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(parts[1..], ["Haan,", "mujhe jana hai."], "no capital letter inside a sentence");
        let t = detail(vec![seg(0, 0, 1_500, "привет")]);
        assert!(translated(t, LATIN).is_err(), "there is no such version");
    }

    #[test]
    fn subtitles_refused_without_timestamps() {
        let t = detail(vec![]);
        assert!(render(&t, "srt").is_err());
        assert!(render(&t, "vtt").is_err());
        assert_eq!(render(&t, "txt").unwrap(), "Hello there. General.\n");
        let md = render(&t, "md").unwrap();
        assert!(md.starts_with("# Talk\n"));
        assert!(md.contains("**Duration:** 1:02:03"));
        assert!(md.contains("**File:** talk.mp3"));
    }

    #[test]
    fn export_uses_selected_version() {
        let mut t = detail(vec![]);
        t.enhanced_text = Some("Hello there, General.".into());
        t.selected_text_version = "enhanced".into();
        assert_eq!(render(&t, "txt").unwrap(), "Hello there, General.\n");
    }
}
