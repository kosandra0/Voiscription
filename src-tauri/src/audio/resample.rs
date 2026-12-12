//! Streaming windowed-sinc resampler for mono f32 audio. Low-pass filters when downsampling
//! (e.g. 48 kHz -> 16 kHz) so speech is not aliased. Runs on the worker thread, never in the
//! audio callback.

const HALF_TAPS: usize = 16;

pub struct Resampler {
    in_rate: u32,
    out_rate: u32,
    /// Input samples per output sample.
    step: f64,
    cutoff: f64,
    buf: Vec<f32>,
    /// Absolute input index of buf[0].
    buf_start: u64,
    /// Absolute fractional input position of the next output sample.
    pos: f64,
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32) -> Self {
        assert!(in_rate > 0 && out_rate > 0);
        let step = in_rate as f64 / out_rate as f64;
        let cutoff = if out_rate < in_rate { 0.94 * out_rate as f64 / in_rate as f64 } else { 0.98 };
        Resampler { in_rate, out_rate, step, cutoff, buf: Vec::with_capacity(8192), buf_start: 0, pos: 0.0 }
    }

    pub fn is_passthrough(&self) -> bool {
        self.in_rate == self.out_rate
    }

    /// Feeds input and appends every output sample that can be computed to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.is_passthrough() {
            out.extend_from_slice(input);
            return;
        }
        self.buf.extend_from_slice(input);
        let buf_end = self.buf_start + self.buf.len() as u64;
        loop {
            let center = self.pos.floor() as i64;
            if center + HALF_TAPS as i64 >= buf_end as i64 {
                break;
            }
            out.push(self.sample_at(self.pos));
            self.pos += self.step;
        }
        // Drop input no longer needed by any future output sample.
        let keep_from = (self.pos.floor() as i64 - HALF_TAPS as i64).max(self.buf_start as i64) as u64;
        let drop = (keep_from - self.buf_start) as usize;
        if drop > 0 {
            self.buf.drain(..drop.min(self.buf.len()));
            self.buf_start += drop as u64;
        }
    }

    /// Flushes the tail by padding with silence.
    pub fn flush(&mut self, out: &mut Vec<f32>) {
        if self.is_passthrough() {
            return;
        }
        let pad = vec![0.0f32; HALF_TAPS * 2 + 1];
        let target_end = self.buf_start + self.buf.len() as u64;
        self.buf.extend_from_slice(&pad);
        while (self.pos.floor() as u64) < target_end {
            out.push(self.sample_at(self.pos));
            self.pos += self.step;
        }
        self.buf.clear();
        self.buf_start = 0;
        self.pos = 0.0;
    }

    fn sample_at(&self, t: f64) -> f32 {
        let center = t.floor() as i64;
        let mut acc = 0.0f64;
        let mut norm = 0.0f64;
        let lo = center - HALF_TAPS as i64 + 1;
        let hi = center + HALF_TAPS as i64;
        for k in lo..=hi {
            let idx = k - self.buf_start as i64;
            let x = if idx >= 0 && (idx as usize) < self.buf.len() { self.buf[idx as usize] as f64 } else { 0.0 };
            let d = t - k as f64;
            let w = kernel(d, self.cutoff);
            acc += x * w;
            norm += w;
        }
        if norm.abs() > 1e-9 {
            (acc / norm) as f32
        } else {
            0.0
        }
    }
}

fn kernel(d: f64, cutoff: f64) -> f64 {
    let x = d * cutoff;
    let sinc = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
    // Blackman window over [-HALF_TAPS, HALF_TAPS].
    let n = (d / HALF_TAPS as f64).clamp(-1.0, 1.0);
    let w = 0.42 + 0.5 * (std::f64::consts::PI * n).cos() + 0.08 * (2.0 * std::f64::consts::PI * n).cos();
    sinc * w
}

/// Converts f32 [-1, 1] samples to little-endian PCM16 bytes.
pub fn f32_to_pcm16_le(samples: &[f32], out: &mut Vec<u8>) {
    out.reserve(samples.len() * 2);
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, secs: f32) -> Vec<f32> {
        (0..(rate as f32 * secs) as usize)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    fn resample_all(input: &[f32], from: u32, to: u32, chunk: usize) -> Vec<f32> {
        let mut r = Resampler::new(from, to);
        let mut out = Vec::new();
        for c in input.chunks(chunk) {
            r.process(c, &mut out);
        }
        r.flush(&mut out);
        out
    }

    #[test]
    fn downsample_length_and_tone_preserved() {
        let input = sine(440.0, 48_000, 1.0);
        let out = resample_all(&input, 48_000, 16_000, 480);
        assert!((out.len() as i64 - 16_000).abs() <= 2, "len {}", out.len());
        let mid = &out[2000..14000];
        let r = rms(mid);
        assert!((r - 0.3536).abs() < 0.02, "rms {r}");
        // Zero crossings ~ 2 * 440 per second.
        let zc = mid.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32 / 0.75;
        assert!((zc - 880.0).abs() < 20.0, "zc {zc}");
    }

    #[test]
    fn removes_content_above_new_nyquist() {
        // 12 kHz tone cannot be represented at 16 kHz: must be strongly attenuated.
        let input = sine(12_000.0, 48_000, 0.5);
        let out = resample_all(&input, 48_000, 16_000, 1024);
        assert!(rms(&out[500..7000]) < 0.02, "rms {}", rms(&out[500..7000]));
    }

    #[test]
    fn upsample_44k_to_48k() {
        let input = sine(1000.0, 44_100, 0.5);
        let out = resample_all(&input, 44_100, 48_000, 441);
        assert!((out.len() as i64 - 24_000).abs() <= 2, "len {}", out.len());
        assert!((rms(&out[1000..23000]) - 0.3536).abs() < 0.02);
    }

    #[test]
    fn passthrough_and_pcm() {
        let out = resample_all(&[0.1, -0.2], 16_000, 16_000, 2);
        assert_eq!(out, vec![0.1, -0.2]);
        let mut bytes = Vec::new();
        f32_to_pcm16_le(&[1.0, -1.0, 0.0, 2.0], &mut bytes);
        assert_eq!(bytes, vec![0xff, 0x7f, 0x01, 0x80, 0, 0, 0xff, 0x7f]);
    }
}
