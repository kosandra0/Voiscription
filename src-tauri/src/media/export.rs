//! Transcript export: TXT, Markdown, and SRT/VTT only when real provider timestamps exist.

use crate::error::{AppError, AppResult};
use crate::storage::transcripts::TranscriptDetail;

/// The transcript as it reads in one of its translations, for TXT and Markdown.
pub fn translated(mut t: TranscriptDetail, language: &str) -> AppResult<TranscriptDetail> {
    let found = t.translations.iter().find(|x| x.language == language).map(|x| x.text.clone());
    t.enhanced_text = Some(found.ok_or_else(|| AppError::NotFound("Translation not found".into()))?);
    t.selected_text_version = format!("translation:{language}");
    t.has_timestamps = false;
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
        s.push_str("- **Version:** AI-enhanced (original kept in Voiscrption)\n");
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

fn srt(t: &TranscriptDetail) -> String {
    let mut s = String::new();
    for (i, seg) in t.segments.iter().filter(|s| !s.text.trim().is_empty()).enumerate() {
        let a = clock(seg.start_ms.unwrap_or(0), true).replace('.', ",");
        let b = clock(seg.end_ms.unwrap_or(0), true).replace('.', ",");
        s.push_str(&format!("{}\n{a} --> {b}\n{}\n\n", i + 1, seg.text.trim()));
    }
    s
}

fn vtt(t: &TranscriptDetail) -> String {
    let mut s = String::from("WEBVTT\n\n");
    for seg in t.segments.iter().filter(|s| !s.text.trim().is_empty()) {
        let a = clock(seg.start_ms.unwrap_or(0), true);
        let b = clock(seg.end_ms.unwrap_or(0), true);
        let line = match &seg.speaker {
            Some(sp) => format!("<v {sp}>{}", seg.text.trim()),
            None => seg.text.trim().to_string(),
        };
        s.push_str(&format!("{a} --> {b}\n{line}\n\n"));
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
