//! Noise cancellation for voice typing: RNNoise (on this PC) removes noise, and optionally a gate turns down voices that
//! are much quieter at the microphone than the user's own. The user's mouth is closest to the microphone, so loudness is
//! what tells the voices apart; somebody as loud as the user gets through.

use std::collections::VecDeque;

use nnnoiseless::DenoiseState;

use super::resample::Resampler;

/// The sample rate RNNoise works at, and so the rate of the cleaned sound.
pub const CLEAN_RATE: u32 = 48_000;
const FRAME: usize = DenoiseState::FRAME_SIZE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noise {
    Off,
    /// Remove noise.
    Noise,
    /// Remove noise, and turn down quieter voices.
    Voice,
}

impl Noise {
    pub fn parse(setting: &str) -> Noise {
        match setting {
            "noise" => Noise::Noise,
            "voice" => Noise::Voice,
            _ => Noise::Off,
        }
    }
}

pub struct Cleaner {
    up: Resampler,
    rnnoise: Box<DenoiseState<'static>>,
    pending: Vec<f32>,
    /// The frame before as the microphone heard it: RNNoise answers one frame late.
    before: [f32; FRAME],
    frames_without_speech: usize,
    /// How much of the original is in the output now.
    keep: f32,
    gate: Option<NearVoice>,
}

/// While somebody speaks, this part of the original sound is kept. Speech that is scrubbed clean is recognised worse than
/// speech with a little noise left (measured with the offline model); between words the noise is removed fully.
const KEEP: f32 = 0.35;

impl Cleaner {
    /// `None` when noise cancellation is off: the sound then stays untouched.
    pub fn new(in_rate: u32, mode: Noise) -> Option<Cleaner> {
        (mode != Noise::Off).then(|| Cleaner {
            up: Resampler::new(in_rate, CLEAN_RATE),
            rnnoise: DenoiseState::new(),
            pending: Vec::with_capacity(FRAME * 8),
            before: [0.0; FRAME],
            frames_without_speech: HOLD,
            keep: 0.0,
            gate: (mode == Noise::Voice).then(NearVoice::new),
        })
    }

    /// Takes mono sound at the microphone's rate and appends cleaned sound at `CLEAN_RATE`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.up.process(input, &mut self.pending);
        self.frames(out);
    }

    /// Appends what is still held back.
    pub fn flush(&mut self, out: &mut Vec<f32>) {
        self.up.flush(&mut self.pending);
        if !self.pending.is_empty() {
            self.pending.resize(self.pending.len().next_multiple_of(FRAME), 0.0);
        }
        self.frames(out);
        if let Some(gate) = self.gate.as_mut() {
            gate.flush(out);
        }
    }

    fn frames(&mut self, out: &mut Vec<f32>) {
        let whole = self.pending.len() / FRAME * FRAME;
        let mut input = [0.0f32; FRAME];
        let mut cleaned = [0.0f32; FRAME];
        for frame in self.pending[..whole].chunks_exact(FRAME) {
            // RNNoise counts in the range of 16-bit sound.
            for (to, from) in input.iter_mut().zip(frame) {
                *to = from * 32_768.0;
            }
            let speech = self.rnnoise.process_frame(&mut cleaned, &input);
            self.frames_without_speech = if speech > 0.5 { 0 } else { self.frames_without_speech.saturating_add(1) };
            let target = if self.frames_without_speech < HOLD { KEEP } else { 0.0 };
            for (i, s) in cleaned.iter_mut().enumerate() {
                let keep = self.keep + (target - self.keep) * (i as f32 + 1.0) / FRAME as f32;
                *s = ((1.0 - keep) * (*s / 32_768.0) + keep * self.before[i]).clamp(-1.0, 1.0);
            }
            self.keep = target;
            self.before.copy_from_slice(frame);
            match self.gate.as_mut() {
                Some(gate) => gate.push(cleaned.to_vec(), speech, out),
                None => out.extend_from_slice(&cleaned),
            }
        }
        self.pending.drain(..whole);
    }
}

/// Frames are 10 ms. The sound is held back by `LOOKAHEAD` so that the soft start of a word is not lost.
const LOOKAHEAD: usize = 10;
/// How long the gate stays open after the user's voice, for soft word endings and short gaps.
const HOLD: usize = 35;
/// Voices quieter than this part of the user's level (13 dB) are turned down.
const NEAR: f32 = 0.22;
/// What is left of them (-30 dB).
const FAR_GAIN: f32 = 0.03;

struct NearVoice {
    held: VecDeque<Vec<f32>>,
    /// How loud the user is: rises fast with a louder voice, falls very slowly.
    level: f32,
    open_frames: usize,
    gain: f32,
}

impl NearVoice {
    fn new() -> Self {
        NearVoice { held: VecDeque::with_capacity(LOOKAHEAD + 1), level: 0.0, open_frames: 0, gain: 1.0 }
    }

    /// `speech` is how sure RNNoise is that the frame holds a voice (0 to 1).
    fn push(&mut self, frame: Vec<f32>, speech: f32, out: &mut Vec<f32>) {
        let rms = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len().max(1) as f32).sqrt();
        if speech > 0.6 && rms > self.level {
            self.level += 0.3 * (rms - self.level);
        } else {
            self.level *= 0.9997;
        }
        // Until a voice was heard everything passes.
        if rms >= self.level * NEAR {
            self.open_frames = LOOKAHEAD + 1 + HOLD;
        }
        self.held.push_back(frame);
        if self.held.len() > LOOKAHEAD {
            self.emit(out);
        }
    }

    fn emit(&mut self, out: &mut Vec<f32>) {
        let Some(frame) = self.held.pop_front() else { return };
        let target = if self.open_frames > 0 { 1.0 } else { FAR_GAIN };
        self.open_frames = self.open_frames.saturating_sub(1);
        // A ramp over the frame: a jump would click.
        let (from, n) = (self.gain, frame.len() as f32);
        out.extend(frame.iter().enumerate().map(|(i, s)| s * (from + (target - from) * (i as f32 + 1.0) / n)));
        self.gain = target;
    }

    fn flush(&mut self, out: &mut Vec<f32>) {
        while !self.held.is_empty() {
            self.emit(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|v| v * v).sum::<f32>() / s.len().max(1) as f32).sqrt()
    }

    /// A steady hiss, the same every run.
    fn hiss(len: usize, amp: f32) -> Vec<f32> {
        let mut x = 0x2545_f491u32;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
            })
            .collect()
    }

    fn run(gate: &mut NearVoice, frames: usize, amp: f32, speech: f32) -> Vec<f32> {
        let mut out = Vec::new();
        for _ in 0..frames {
            gate.push(vec![amp; FRAME], speech, &mut out);
        }
        out
    }

    #[test]
    fn off_means_the_sound_is_not_touched() {
        assert!(Cleaner::new(48_000, Noise::parse("off")).is_none());
        assert!(Cleaner::new(48_000, Noise::parse("something else")).is_none());
        assert_eq!(Noise::parse("noise"), Noise::Noise);
        assert_eq!(Noise::parse("voice"), Noise::Voice);
    }

    #[test]
    fn steady_noise_becomes_much_quieter_and_nothing_is_lost() {
        // A rumble like a fan's: most of its strength in the low sounds.
        let mut low = 0.0;
        let noise: Vec<f32> = hiss(48_000 * 6, 0.5)
            .iter()
            .map(|s| {
                low += 0.05 * (s - low);
                low
            })
            .collect();
        let mut c = Cleaner::new(48_000, Noise::Noise).unwrap();
        let mut out = Vec::new();
        for chunk in noise.chunks(441) {
            c.process(chunk, &mut out);
        }
        c.flush(&mut out);
        assert_eq!(out.len(), noise.len());
        // RNNoise needs a moment to learn the noise.
        let (before, after) = (rms(&noise[48_000 * 3..]), rms(&out[48_000 * 3..]));
        assert!(after < before / 4.0, "{before} -> {after}");
    }

    #[test]
    fn other_sample_rates_keep_their_length_in_time() {
        for rate in [16_000u32, 44_100] {
            let mut c = Cleaner::new(rate, Noise::Voice).unwrap();
            let mut out = Vec::new();
            c.process(&hiss(rate as usize, 0.05), &mut out);
            c.flush(&mut out);
            let secs = out.len() as f64 / CLEAN_RATE as f64;
            assert!((secs - 1.0).abs() < 0.02, "{rate}: {secs}");
        }
    }

    #[test]
    fn a_far_voice_is_turned_down_and_the_near_one_is_not() {
        let mut g = NearVoice::new();
        // Somebody else, before the user has said anything: it passes.
        assert!(rms(&run(&mut g, 50, 0.02, 0.9)[FRAME * 5..]) > 0.019);
        // The user, ten times as loud.
        let mine = run(&mut g, 100, 0.2, 0.9);
        assert!(rms(&mine[FRAME * 20..]) > 0.19);
        // The other again: turned down once the hold has passed.
        let other = run(&mut g, 200, 0.02, 0.9);
        assert!(rms(&other[FRAME * 100..]) < 0.001, "{}", rms(&other[FRAME * 100..]));
        // Soft speech of the user (10 dB below normal) still passes.
        let soft = run(&mut g, 100, 0.065, 0.9);
        assert!(rms(&soft[FRAME * 30..]) > 0.06);
    }

    #[test]
    fn the_start_of_a_word_is_not_cut() {
        let mut g = NearVoice::new();
        run(&mut g, 100, 0.2, 0.9);
        run(&mut g, 200, 0.005, 0.0);
        // Loud again: the soft 50 ms before it are already let through.
        let mut out = run(&mut g, 5, 0.01, 0.2);
        out.extend(run(&mut g, 20, 0.2, 0.9));
        g.flush(&mut out);
        let loud = out.iter().position(|s| *s > 0.19).unwrap();
        assert!(out[loud - FRAME * 3] > 0.009, "{}", out[loud - FRAME * 3]);
    }

    #[test]
    fn flush_gives_back_everything_held() {
        let mut g = NearVoice::new();
        let mut out = run(&mut g, 7, 0.1, 0.9);
        assert!(out.is_empty());
        g.flush(&mut out);
        assert_eq!(out.len(), 7 * FRAME);
    }

    /// Measurement by hand: cleans every WAV file of `VOISCRPTION_CLEAN_DIR` (16-bit mono) into `*.noise` and `*.voice` files.
    #[test]
    #[ignore = "needs sound files"]
    fn clean_files() {
        let dir = std::env::var("VOISCRPTION_CLEAN_DIR").expect("VOISCRPTION_CLEAN_DIR");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "wav") {
                continue;
            }
            let mut reader = hound::WavReader::open(&path).unwrap();
            let spec = reader.spec();
            let samples: Vec<f32> = reader.samples::<i16>().map(|s| f32::from(s.unwrap()) / 32_768.0).collect();
            for (name, mode) in [("noise", Noise::Noise), ("voice", Noise::Voice)] {
                let mut cleaner = Cleaner::new(spec.sample_rate, mode).unwrap();
                let mut out = Vec::new();
                let began = std::time::Instant::now();
                for chunk in samples.chunks(480) {
                    cleaner.process(chunk, &mut out);
                }
                cleaner.flush(&mut out);
                println!(
                    "{} {name}: {:?} for {} s",
                    path.display(),
                    began.elapsed(),
                    samples.len() / spec.sample_rate as usize
                );
                let spec = hound::WavSpec { sample_rate: CLEAN_RATE, ..spec };
                let mut writer = hound::WavWriter::create(path.with_extension(name), spec).unwrap();
                for s in out {
                    writer.write_sample((s * 32_767.0) as i16).unwrap();
                }
                writer.finalize().unwrap();
            }
        }
    }
}
