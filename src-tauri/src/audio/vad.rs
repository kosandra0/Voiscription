//! Lightweight energy-based voice activity detector, used to decide when to commit an
//! utterance for providers that require client-side commits (OpenAI live transcription
//! documents that it does not accept server VAD).

pub struct Vad {
    frame_len: usize,
    acc: Vec<f32>,
    noise_floor: f32,
    speech_ms: u32,
    silence_ms: u32,
    since_commit_ms: u32,
    in_utterance: bool,
    frame_ms: u32,
    pub min_speech_ms: u32,
    pub end_silence_ms: u32,
    pub max_utterance_ms: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum VadEvent {
    /// The current utterance ended (pause detected or max length reached): commit it.
    Commit,
}

impl Vad {
    pub fn new(sample_rate: u32) -> Self {
        let frame_ms = 20;
        Vad {
            frame_len: (sample_rate as usize * frame_ms as usize) / 1000,
            acc: Vec::new(),
            noise_floor: 0.003,
            speech_ms: 0,
            silence_ms: 0,
            since_commit_ms: 0,
            in_utterance: false,
            frame_ms,
            min_speech_ms: 250,
            end_silence_ms: 700,
            max_utterance_ms: 20_000,
        }
    }

    pub fn has_pending_speech(&self) -> bool {
        self.in_utterance && self.speech_ms >= self.min_speech_ms
    }

    pub fn process(&mut self, samples: &[f32]) -> Vec<VadEvent> {
        let mut events = Vec::new();
        self.acc.extend_from_slice(samples);
        while self.acc.len() >= self.frame_len {
            let frame: Vec<f32> = self.acc.drain(..self.frame_len).collect();
            let rms = (frame.iter().map(|v| v * v).sum::<f32>() / frame.len() as f32).sqrt();
            let is_speech = rms > (self.noise_floor * 3.0).max(0.004);
            if !is_speech {
                // Track the noise floor only from non-speech frames.
                self.noise_floor = 0.95 * self.noise_floor + 0.05 * rms.max(0.0005);
            }
            self.since_commit_ms += self.frame_ms;
            if is_speech {
                self.speech_ms += self.frame_ms;
                self.silence_ms = 0;
                if self.speech_ms >= 60 {
                    self.in_utterance = true;
                }
            } else if self.in_utterance {
                self.silence_ms += self.frame_ms;
            } else {
                self.speech_ms = 0;
            }
            let pause_end =
                self.in_utterance && self.silence_ms >= self.end_silence_ms && self.speech_ms >= self.min_speech_ms;
            let too_long = self.in_utterance && self.since_commit_ms >= self.max_utterance_ms;
            if pause_end || too_long {
                events.push(VadEvent::Commit);
                self.reset_utterance();
            } else if self.in_utterance && self.silence_ms >= self.end_silence_ms {
                // Too short to be speech (a click): discard without committing.
                self.reset_utterance();
            }
        }
        events
    }

    pub fn reset_utterance(&mut self) {
        self.in_utterance = false;
        self.speech_ms = 0;
        self.silence_ms = 0;
        self.since_commit_ms = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: u32, amp: f32) -> Vec<f32> {
        (0..(16 * ms)).map(|i| (i as f32 * 0.3).sin() * amp).collect()
    }

    #[test]
    fn commits_after_speech_then_pause() {
        let mut v = Vad::new(16_000);
        assert!(v.process(&tone(500, 0.0005)).is_empty());
        assert!(v.process(&tone(800, 0.2)).is_empty());
        assert!(v.has_pending_speech());
        let ev = v.process(&tone(900, 0.0005));
        assert_eq!(ev, vec![VadEvent::Commit]);
        assert!(!v.has_pending_speech());
    }

    #[test]
    fn ignores_short_click() {
        let mut v = Vad::new(16_000);
        v.process(&tone(300, 0.0005));
        v.process(&tone(100, 0.3));
        assert!(v.process(&tone(1000, 0.0005)).is_empty());
    }

    #[test]
    fn forces_commit_on_long_utterance() {
        let mut v = Vad::new(16_000);
        v.max_utterance_ms = 2000;
        let ev = v.process(&tone(2500, 0.2));
        assert_eq!(ev, vec![VadEvent::Commit]);
    }
}
