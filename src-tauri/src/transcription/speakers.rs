//! Telling the voices in a recording apart. A long recording is transcribed in parts, so each later part is sent with a
//! short sample of every voice heard so far: "Speaker 2" stays the same person from the first minute to the last.

use super::types::FileTranscription;

/// Longest sample of one voice, and how many voices get one. Both keep a request below Gemini's 20 MB.
const SAMPLE_SECS: i64 = 4;
const MAX_SAMPLES: usize = 20;
/// Parts are 16 kHz, mono, 16 bit.
const BYTES_PER_MS: i64 = 32;

/// What one person said before somebody else spoke.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub speaker: String,
    pub text: String,
    /// Start in the part, as estimated by the model: only used to find a sample of the voice.
    pub at_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    pub name: String,
    /// PCM16 sound; empty when no clear moment was found.
    pub sample: Vec<u8>,
}

/// What is known from the parts before this one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    pub voices: Vec<Voice>,
    /// The last words of the part before.
    pub tail: String,
}

/// Reads "1:02" or "1:02:03" as milliseconds.
fn clock(s: &str) -> Option<i64> {
    let parts: Vec<i64> = s.split(':').map(|p| p.trim().split('.').next()?.parse().ok()).collect::<Option<_>>()?;
    match parts[..] {
        [m, s] => Some((m * 60 + s) * 1000),
        [h, m, s] => Some((h * 3600 + m * 60 + s) * 1000),
        _ => None,
    }
}

/// "[01:05] Speaker 2: text" as time, name and text. `None` when the line has no speaker.
fn labelled(line: &str) -> Option<(Option<i64>, String, &str)> {
    let mut rest = line.trim().trim_start_matches(['*', '-', ' ']);
    let mut at = None;
    if let Some(inner) = rest.strip_prefix(['[', '(']) {
        let end = inner.find([']', ')'])?;
        at = Some(clock(&inner[..end])?);
        rest = inner[end + 1..].trim_start_matches(['*', ':', '-', ' ']);
    }
    let (name, text) = rest.split_once(':')?;
    let number: u32 = name.trim_matches(['*', ' ']).strip_prefix("Speaker ")?.trim().parse().ok()?;
    Some((at, format!("Speaker {number}"), text.trim_start_matches('*').trim()))
}

/// Splits an answer into turns. Lines without a name go on with the turn before them.
pub fn parse(answer: &str) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    for line in answer.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("```")) {
        if let Some((at_ms, speaker, text)) = labelled(line) {
            if !text.is_empty() {
                turns.push(Turn { speaker, text: text.into(), at_ms });
            }
        } else if let Some(last) = turns.last_mut() {
            last.text.push(' ');
            last.text.push_str(line);
        } else {
            turns.push(Turn { speaker: "Speaker 1".into(), text: line.into(), at_ms: None });
        }
    }
    turns
}

/// Writes the turns as paragraphs. Names appear only when more than one person speaks.
pub fn write(turns: &[Turn]) -> String {
    let several = turns.iter().any(|t| t.speaker != turns[0].speaker);
    let mut out = String::new();
    let mut last = "";
    for t in turns {
        if t.speaker == last && several {
            out.push(' ');
        } else {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            if several {
                out.push_str(&t.speaker);
                out.push_str(": ");
            }
        }
        out.push_str(&t.text);
        last = &t.speaker;
    }
    out
}

impl Known {
    /// Keeps samples of the voices in a finished part. `pcm` is the sound of that part.
    pub fn learn(&mut self, turns: &[Turn], pcm: &[u8]) {
        let part_ms = pcm.len() as i64 / BYTES_PER_MS;
        for (i, t) in turns.iter().enumerate() {
            let slot = match self.voices.iter().position(|v| v.name == t.speaker) {
                Some(slot) => slot,
                None => {
                    self.voices.push(Voice { name: t.speaker.clone(), sample: Vec::new() });
                    self.voices.len() - 1
                }
            };
            let Some(start) = t.at_ms else { continue };
            let end = turns[i + 1..].iter().find_map(|n| n.at_ms).unwrap_or(part_ms).min(part_ms);
            // The times are whole seconds and not exact: stay away from the neighbours.
            let (from, to) = (start + 500, (end - 700).min(start + 500 + SAMPLE_SECS * 1000));
            let size = (to - from) * BYTES_PER_MS;
            if from >= 0 && to - from >= 1200 && size > self.voices[slot].sample.len() as i64 {
                self.voices[slot].sample = pcm[(from * BYTES_PER_MS) as usize..(to * BYTES_PER_MS) as usize].to_vec();
            }
        }
        if let Some(t) = turns.last() {
            let n = t.text.chars().count();
            let words: String = t.text.chars().skip(n.saturating_sub(200)).collect();
            self.tail = format!("{}: {}", t.speaker, words);
        }
    }

    pub fn samples(&self) -> impl Iterator<Item = &Voice> {
        self.voices.iter().filter(|v| !v.sample.is_empty()).take(MAX_SAMPLES)
    }

    pub(super) fn next_number(&self) -> u32 {
        let used = self.voices.iter().filter_map(|v| v.name.strip_prefix("Speaker ")?.parse::<u32>().ok());
        used.max().unwrap_or(0) + 1
    }

    /// The rules for an answer with speakers.
    pub fn instructions(&self) -> String {
        let mut s = String::from(
            "\nTell the people apart by their voices: pitch, timbre, accent and way of speaking, not by what they \
             say. There can be two people, as in a phone call, or twenty, as in a meeting. Write one line for every turn, \
             in this exact form and nothing else:\n[mm:ss] Speaker 1: what they say\n- mm:ss is when the turn begins in \
             the audio to transcribe.\n- The same voice keeps the same number all the time. Do not invent a new speaker for \
             somebody who only laughs, shouts, whispers or changes the language.\n- Start a new line whenever the voice \
             changes, also for a short \"yes\" or \"okay\". When people talk at the same time, give each a line.\n- If only \
             one person speaks, every line is Speaker 1; begin a new line for a new paragraph.\n- A laugh, sigh, crying or \
             applause that matters may be noted in square brackets inside the text, for example [laughs].\n",
        );
        if self.voices.is_empty() {
            s.push_str("- Number the speakers in the order in which they first speak.\n");
        } else {
            s.push_str(&format!(
                "- This is a later part of a longer recording. Before the audio to transcribe there are samples of voices \
                 from the earlier parts: use the same number for the same voice. A voice that is none of them gets the \
                 next free number, beginning with Speaker {}. Do not transcribe the samples.\n",
                self.next_number()
            ));
            if !self.tail.is_empty() {
                s.push_str(&format!(
                    "- The part before ended with: <before>{}</before>\n",
                    self.tail.replace('<', " ")
                ));
            }
        }
        s
    }
}

/// Turns from segments that name a speaker. Names of separately recognised parts do not belong together, so this is
/// only for a recording in one part.
pub fn from_segments(r: &FileTranscription) -> Vec<Turn> {
    if r.segments.iter().any(|s| s.speaker.is_none()) {
        return Vec::new();
    }
    let mut names: Vec<&str> = Vec::new();
    r.segments
        .iter()
        .filter_map(|s| {
            let name = s.speaker.as_deref()?;
            let at = names.iter().position(|n| *n == name).unwrap_or_else(|| {
                names.push(name);
                names.len() - 1
            });
            Some(Turn { speaker: format!("Speaker {}", at + 1), text: s.text.trim().into(), at_ms: Some(s.start_ms) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(speaker: &str, text: &str, at_ms: Option<i64>) -> Turn {
        Turn { speaker: speaker.into(), text: text.into(), at_ms }
    }

    #[test]
    fn reads_the_lines_of_an_answer() {
        let t = parse("```\n[00:00] Speaker 1: Hello: how are you?\n**[0:04] Speaker 2:** ठीक हूँ।\nऔर तुम?\n[1:02:03] Speaker 1: Good [laughs]\n");
        assert_eq!(
            t,
            [
                turn("Speaker 1", "Hello: how are you?", Some(0)),
                turn("Speaker 2", "ठीक हूँ। और तुम?", Some(4000)),
                turn("Speaker 1", "Good [laughs]", Some(3_723_000)),
            ]
        );
        // A colon in a sentence is not a name.
        assert_eq!(parse("Note: buy milk"), [turn("Speaker 1", "Note: buy milk", None)]);
        assert!(parse(" \n").is_empty());
    }

    #[test]
    fn names_are_written_only_for_several_people() {
        let mut t = vec![turn("Speaker 1", "Hi.", None), turn("Speaker 1", "So.", None)];
        assert_eq!(write(&t), "Hi.\n\nSo.");
        t.push(turn("Speaker 2", "Yes?", None));
        assert_eq!(write(&t), "Speaker 1: Hi. So.\n\nSpeaker 2: Yes?");
        assert_eq!(write(&[]), "");
    }

    #[test]
    fn keeps_a_sample_of_every_voice() {
        let pcm: Vec<u8> = (0..20_000 * BYTES_PER_MS).map(|i| (i / (1000 * BYTES_PER_MS)) as u8).collect();
        let mut k = Known::default();
        k.learn(
            &[
                turn("Speaker 1", "One.", Some(0)),
                turn("Speaker 2", "Two.", Some(2000)),
                turn("Speaker 1", "Three.", Some(3000)),
                turn("Speaker 3", "Beyond the end.", Some(60_000)),
            ],
            &pcm,
        );
        // The longer turn is the better sample: from second 3.5, four seconds long.
        assert_eq!(k.voices[0].sample.len() as i64, 4000 * BYTES_PER_MS);
        assert_eq!(k.voices[0].sample[0], 3);
        assert!(k.voices[1].sample.is_empty(), "too short to be sure");
        assert!(k.voices[2].sample.is_empty(), "a time outside of the part is ignored");
        assert_eq!(k.samples().count(), 1);
        let text = k.instructions();
        assert!(text.contains("beginning with Speaker 4") && text.contains("Speaker 3: Beyond the end."));
        assert!(Known::default().instructions().contains("in the order"));
    }
}
