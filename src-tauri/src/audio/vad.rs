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
    /// After this long a shorter pause is enough. 0 = off.
    pub patience_ms: u32,
    /// Ends an utterance in the middle of speech.
    pub max_utterance_ms: u32,
    /// The background is the quietest recent sound, so that steady noise (a fan, music) is not taken for speech.
    follow_quietest: bool,
}

/// A breath, used once an utterance is longer than `patience_ms`. Shorter pauses cut sentences into pieces, and a piece
/// without its sentence is misheard more often.
const BREATH_MS: u32 = 500;
/// The gap between two words is enough once an utterance is twice as long as that.
const GAP_MS: u32 = 240;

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
            patience_ms: 0,
            max_utterance_ms: 20_000,
            follow_quietest: false,
        }
    }

    /// For a provider that is told where phrases end but keeps listening all the time. A phrase is cut in the middle of
    /// speech only if there is no gap between words for a very long time.
    pub fn pauses(sample_rate: u32) -> Self {
        Vad {
            min_speech_ms: 160,
            end_silence_ms: 800,
            patience_ms: 9_000,
            max_utterance_ms: 28_000,
            follow_quietest: true,
            ..Vad::new(sample_rate)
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
            // Soft speech on a distant microphone is only two or three times as loud as the room.
            let is_speech = if self.follow_quietest {
                rms > (self.noise_floor * 2.2).max(0.0012)
            } else {
                rms > (self.noise_floor * 3.0).max(0.004)
            };
            if self.follow_quietest {
                self.noise_floor = if rms < self.noise_floor {
                    (0.7 * self.noise_floor + 0.3 * rms).max(0.0005)
                } else {
                    (self.noise_floor * 1.003).min(0.05)
                };
            } else if !is_speech {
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
            let enough = match self.speech_ms {
                ms if self.patience_ms > 0 && ms >= self.patience_ms * 2 => GAP_MS,
                ms if self.patience_ms > 0 && ms >= self.patience_ms => BREATH_MS,
                _ => self.end_silence_ms,
            };
            let pause_end = self.in_utterance && self.silence_ms >= enough && self.speech_ms >= self.min_speech_ms;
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

    #[test]
    fn pauses_are_found_without_cutting_into_speech() {
        // Like speech, with a short dip every 300 ms.
        let tone = |ms: usize| -> Vec<f32> {
            let loud = |i: usize| if (i / 16) % 300 < 260 { 0.2 } else { 0.0005 };
            (0..16 * ms).map(|i| if i % 40 < 20 { loud(i) } else { -loud(i) }).collect()
        };
        let silence = |ms: usize| vec![0.0f32; 16 * ms];
        let mut v = Vad::pauses(16_000);
        assert!(v.process(&silence(500)).is_empty());
        assert!(v.process(&tone(8_000)).is_empty());
        assert!(v.process(&silence(700)).is_empty(), "a moment to think is not the end of a phrase");
        assert!(v.process(&tone(3_000)).is_empty());
        assert!(v.process(&silence(300)).is_empty(), "nor is a comma");
        assert_eq!(v.process(&silence(250)).len(), 1, "after a long stretch a breath is enough");
        assert!(v.process(&silence(5_000)).is_empty(), "asked once per phrase");
        assert!(v.process(&tone(20_000)).is_empty(), "never in the middle of a word");
        assert_eq!(v.process(&silence(300)).len(), 1, "after a very long one the gap between two words");
        v.process(&tone(1_000));
        assert_eq!(v.process(&silence(900)).len(), 1);
        assert_eq!(v.process(&tone(31_000)).len(), 1, "somebody who never stops");
    }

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
    fn steady_noise_is_not_speech_for_ever() {
        let hum = |ms: usize, amp: f32| -> Vec<f32> { (0..16 * ms).map(|i| (i as f32 * 0.3).sin() * amp).collect() };
        let mut v = Vad::pauses(16_000);
        v.process(&hum(20_000, 0.03));
        // Speech over the noise, then only the noise again.
        v.process(&hum(2_000, 0.3));
        assert_eq!(v.process(&hum(1_000, 0.03)).len(), 1, "the pause is found although it is not silent");
    }

    #[test]
    fn very_soft_speech_is_heard() {
        let mut v = Vad::pauses(16_000);
        v.process(&tone(2_000, 0.0003));
        v.process(&tone(1_000, 0.0025));
        assert!(v.has_pending_speech(), "somebody far from the microphone");
        assert_eq!(v.process(&tone(900, 0.0003)).len(), 1);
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
