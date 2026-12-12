//! WAV helpers for transcription jobs: native normalisation of PCM WAV files (no FFmpeg
//! needed for app recordings) and time-based chunking at quiet points.
//! Both stream through the file; they never load a whole long file into memory.

use std::path::{Path, PathBuf};

use super::resample::Resampler;
use crate::error::{AppError, AppResult};

pub const TARGET_RATE: u32 = 16_000;

#[derive(Debug, Clone)]
pub struct WavChunk {
    pub path: PathBuf,
    pub start_ms: i64,
    pub end_ms: i64,
}

/// A complete WAV file in memory from mono PCM16 samples in little-endian bytes.
pub fn wav_bytes(pcm: &[u8], rate: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + pcm.len());
    let n = pcm.len() as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + n).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for (value, size) in [(16, 4), (1, 2), (1, 2), (rate, 4), (rate * 2, 4), (2, 2), (16, 2)] {
        out.extend_from_slice(&u32::to_le_bytes(value)[..size]);
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

/// The samples in a WAV file that this app wrote (header of 44 bytes).
pub fn pcm_of(wav: &[u8]) -> &[u8] {
    wav.get(44..).unwrap_or_default()
}

/// Converts any PCM/float WAV readable by `hound` into mono 16 kHz PCM16.
/// Returns the duration in milliseconds.
pub fn normalize_wav(input: &Path, output: &Path, cancel: &dyn Fn() -> bool) -> AppResult<i64> {
    let mut reader =
        hound::WavReader::open(input).map_err(|e| AppError::Media(format!("Cannot read WAV file: {e}")))?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let out_spec = hound::WavSpec {
        channels: 1,
        sample_rate: TARGET_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(output, out_spec)?;
    let mut resampler = Resampler::new(spec.sample_rate, TARGET_RATE);
    let mut frame = Vec::with_capacity(channels);
    let mut mono = Vec::with_capacity(8192);
    let mut out = Vec::with_capacity(8192);
    let mut written: u64 = 0;

    let mut write_out = |out: &mut Vec<f32>, writer: &mut hound::WavWriter<_>| -> AppResult<()> {
        for &s in out.iter() {
            writer.write_sample((s.clamp(-1.0, 1.0) * 32767.0).round() as i16)?;
        }
        written += out.len() as u64;
        out.clear();
        Ok(())
    };

    macro_rules! pump {
        ($iter:expr, $conv:expr) => {{
            let mut flushes: u64 = 0;
            for s in $iter {
                let s = s.map_err(|e| AppError::Media(format!("Corrupt WAV data: {e}")))?;
                frame.push($conv(s));
                if frame.len() == channels {
                    mono.push(frame.iter().sum::<f32>() / channels as f32);
                    frame.clear();
                }
                if mono.len() >= 8192 {
                    if flushes % 8 == 0 && cancel() {
                        return Err(AppError::Cancelled);
                    }
                    flushes += 1;
                    resampler.process(&mono, &mut out);
                    mono.clear();
                    write_out(&mut out, &mut writer)?;
                }
            }
        }};
    }

    match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Float, 32) => pump!(reader.samples::<f32>(), |s: f32| s),
        (hound::SampleFormat::Int, 8) => pump!(reader.samples::<i8>(), |s: i8| s as f32 / 128.0),
        (hound::SampleFormat::Int, 16) => pump!(reader.samples::<i16>(), |s: i16| s as f32 / 32768.0),
        (hound::SampleFormat::Int, 24) => pump!(reader.samples::<i32>(), |s: i32| s as f32 / 8_388_608.0),
        (hound::SampleFormat::Int, 32) => pump!(reader.samples::<i32>(), |s: i32| s as f32 / 2_147_483_648.0),
        (f, b) => return Err(AppError::Media(format!("Unsupported WAV format ({f:?}, {b} bit)"))),
    }
    if !mono.is_empty() {
        resampler.process(&mono, &mut out);
    }
    resampler.flush(&mut out);
    write_out(&mut out, &mut writer)?;
    writer.finalize()?;
    Ok((written * 1000 / TARGET_RATE as u64) as i64)
}

/// Splits a mono 16 kHz PCM16 WAV into chunks no longer than `max_secs`, cutting at the
/// quietest 100 ms window inside the last `search_secs` of each chunk (avoids splitting words).
pub fn chunk_wav(input: &Path, out_dir: &Path, max_secs: u32, search_secs: u32) -> AppResult<Vec<WavChunk>> {
    let mut reader = hound::WavReader::open(input).map_err(|e| AppError::Media(format!("Cannot read audio: {e}")))?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.bits_per_sample != 16 || spec.sample_format != hound::SampleFormat::Int {
        return Err(AppError::Media("internal: chunking expects mono PCM16 audio".into()));
    }
    let rate = spec.sample_rate as usize;
    let max_len = rate * max_secs.max(10) as usize;
    let search_len = (rate * search_secs as usize).min(max_len / 2);
    let win = rate / 10;
    let mut chunks = Vec::new();
    let mut buf: Vec<i16> = Vec::with_capacity(max_len);
    let mut consumed: u64 = 0;
    let mut samples = reader.samples::<i16>();
    loop {
        let mut eof = false;
        while buf.len() < max_len {
            match samples.next() {
                Some(s) => buf.push(s.map_err(|e| AppError::Media(format!("Corrupt audio data: {e}")))?),
                None => {
                    eof = true;
                    break;
                }
            }
        }
        if buf.is_empty() {
            break;
        }
        let cut = if eof { buf.len() } else { quietest_cut(&buf, search_len, win) };
        let idx = chunks.len();
        let path = out_dir.join(format!("chunk_{idx:03}.wav"));
        let out_spec = hound::WavSpec {
            channels: 1,
            sample_rate: spec.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, out_spec)?;
        for &s in &buf[..cut] {
            w.write_sample(s)?;
        }
        w.finalize()?;
        let start_ms = (consumed * 1000 / rate as u64) as i64;
        consumed += cut as u64;
        let end_ms = (consumed * 1000 / rate as u64) as i64;
        chunks.push(WavChunk { path, start_ms, end_ms });
        buf.drain(..cut);
        if eof && buf.is_empty() {
            break;
        }
    }
    Ok(chunks)
}

fn quietest_cut(buf: &[i16], search_len: usize, win: usize) -> usize {
    if buf.len() <= search_len + win || win == 0 {
        return buf.len();
    }
    let start = buf.len() - search_len;
    let mut best = buf.len();
    let mut best_energy = u64::MAX;
    let mut pos = start;
    while pos + win <= buf.len() {
        let e: u64 = buf[pos..pos + win].iter().map(|&s| (s as i64 * s as i64) as u64).sum();
        if e < best_energy {
            best_energy = e;
            best = pos + win / 2;
        }
        pos += win / 2;
    }
    best
}

pub fn wav_duration_ms(path: &Path) -> Option<i64> {
    let r = hound::WavReader::open(path).ok()?;
    let spec = r.spec();
    Some((r.duration() as u64 * 1000 / spec.sample_rate.max(1) as u64) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_wav(path: &Path, rate: u32, channels: u16, secs: f32, silent_at: Option<(f32, f32)>) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        let n = (rate as f32 * secs) as usize;
        for i in 0..n {
            let t = i as f32 / rate as f32;
            let silent = silent_at.map(|(a, b)| t >= a && t < b).unwrap_or(false);
            let v = if silent { 0 } else { ((t * 440.0 * std::f32::consts::TAU).sin() * 8000.0) as i16 };
            for _ in 0..channels {
                w.write_sample(v).unwrap();
            }
        }
        w.finalize().unwrap();
    }

    #[test]
    fn normalizes_stereo_48k_to_mono_16k() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in.wav");
        let dst = dir.path().join("out.wav");
        write_wav(&src, 48_000, 2, 2.0, None);
        let ms = normalize_wav(&src, &dst, &|| false).unwrap();
        assert!((ms - 2000).abs() <= 2, "{ms}");
        let r = hound::WavReader::open(&dst).unwrap();
        assert_eq!(r.spec().channels, 1);
        assert_eq!(r.spec().sample_rate, 16_000);
    }

    #[test]
    fn normalize_can_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in.wav");
        write_wav(&src, 48_000, 1, 30.0, None);
        let r = normalize_wav(&src, &dir.path().join("o.wav"), &|| true);
        assert!(matches!(r, Err(AppError::Cancelled)));
    }

    #[test]
    fn chunks_cut_at_silence_and_cover_everything() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in.wav");
        // 25 s of tone with silence at 17.0-17.6 s; 20 s max chunks, 5 s search window.
        write_wav(&src, 16_000, 1, 25.0, Some((17.0, 17.6)));
        let chunks = chunk_wav(&src, dir.path(), 20, 5).unwrap();
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].start_ms, 0);
        assert!(chunks[0].end_ms > 17_000 && chunks[0].end_ms < 17_600, "cut at {}", chunks[0].end_ms);
        assert_eq!(chunks[1].start_ms, chunks[0].end_ms);
        assert!((chunks[1].end_ms - 25_000).abs() <= 1);
        let total: i64 = chunks.iter().map(|c| wav_duration_ms(&c.path).unwrap()).sum();
        assert!((total - 25_000).abs() <= 2);
    }
}
