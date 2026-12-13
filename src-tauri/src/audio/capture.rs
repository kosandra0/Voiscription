//! Microphone capture pipeline.
//!
//! * A dedicated thread owns the CPAL stream (streams are not `Send`).
//! * The real-time callback only downmixes to mono f32 and does a non-blocking `try_send`
//!   into a bounded channel. No disk, network, locks, events or resampling happen there.
//!   If the channel is full the chunk is counted as dropped and a warning is raised.
//! * A worker thread consumes chunks: level metering, WAV writing, resampling + PCM16
//!   framing for live transcription, and VAD commit detection.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat};

use super::denoise::{Cleaner, Noise, CLEAN_RATE};
use super::devices::resolve_device;
use super::resample::{f32_to_pcm16_le, Resampler};
use super::vad::{Vad, VadEvent};
use crate::error::{AppError, AppResult};

/// Messages from the capture worker to a live transcription session.
#[derive(Debug)]
pub enum AudioMsg {
    /// Little-endian PCM16 mono at the requested rate, `frame_ms` long (last one may be shorter).
    Pcm(Vec<u8>),
    /// End of an utterance detected by the VAD.
    Commit,
    /// Capture stopped. `pending_speech` = speech since the last commit.
    End { pending_speech: bool },
}

pub struct StreamTarget {
    pub rate: u32,
    pub frame_ms: u32,
    pub tx: tokio::sync::mpsc::Sender<AudioMsg>,
    /// Finds the pauses between phrases; `AudioMsg::Commit` is sent at each.
    pub vad: Option<Vad>,
    /// Noise cancellation, for what is sent only: a WAV file keeps the sound of the microphone.
    pub noise: Noise,
}

pub type LevelFn = Box<dyn Fn(f32, f32) + Send + 'static>;
pub type ErrorFn = Arc<dyn Fn(String) + Send + Sync + 'static>;

pub struct CaptureConfig {
    pub device_id: Option<String>,
    pub auto_fallback: bool,
    /// Use only this channel of the microphone; none = all of them mixed.
    pub side: Option<usize>,
    pub wav_path: Option<PathBuf>,
    pub stream: Option<StreamTarget>,
    pub level_interval_ms: u32,
    pub on_level: Option<LevelFn>,
    pub on_error: Option<ErrorFn>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureInfo {
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub fell_back_to_default: bool,
}

#[derive(Debug)]
pub struct CaptureOutcome {
    pub sample_rate: u32,
    pub frames_written: u64,
    pub duration_ms: u64,
    pub dropped_chunks: u64,
    pub wav_path: Option<PathBuf>,
    pub error: Option<String>,
}

pub struct CaptureHandle {
    stop_tx: std::sync::mpsc::Sender<()>,
    stream_thread: Option<JoinHandle<()>>,
    worker: Option<JoinHandle<CaptureOutcome>>,
    paused: Arc<AtomicBool>,
    active_frames: Arc<AtomicU64>,
    dropped: Arc<AtomicU64>,
    pub info: CaptureInfo,
}

/// Bounded queue between the callback and the worker: about 30 s at 10 ms per callback, for a disk or a PC that stalls.
const CALLBACK_QUEUE: usize = 3000;

pub fn start(cfg: CaptureConfig) -> AppResult<CaptureHandle> {
    let (data_tx, data_rx) = sync_channel::<Vec<f32>>(CALLBACK_QUEUE);
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<AppResult<CaptureInfo>>();
    let dropped = Arc::new(AtomicU64::new(0));
    let lost = Arc::new(AtomicU64::new(0));
    let stream_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let device_id = cfg.device_id.clone();
    let (auto_fallback, side) = (cfg.auto_fallback, cfg.side);
    let dropped_cb = dropped.clone();
    let lost_cb = lost.clone();
    let stream_error_cb = stream_error.clone();
    let on_error = cfg.on_error.clone();
    let stream_thread = std::thread::Builder::new()
        .name("audio-stream".into())
        .spawn(move || {
            let built = build_stream(
                device_id.as_deref(),
                (auto_fallback, side),
                data_tx,
                (dropped_cb, lost_cb),
                stream_error_cb,
                on_error,
            );
            match built {
                Ok((stream, info)) => {
                    if let Err(e) = stream.play() {
                        let _ = ready_tx.send(Err(AppError::Audio(format!("could not start the microphone: {e}"))));
                        return;
                    }
                    let _ = ready_tx.send(Ok(info));
                    // Park until asked to stop; dropping the stream releases the device and the
                    // data sender, which ends the worker loop.
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        })
        .map_err(|e| AppError::Audio(format!("could not start audio thread: {e}")))?;

    let info = match ready_rx.recv_timeout(std::time::Duration::from_secs(8)) {
        Ok(Ok(info)) => info,
        Ok(Err(e)) => {
            let _ = stream_thread.join();
            return Err(e);
        }
        Err(_) => {
            let _ = stop_tx.send(());
            return Err(AppError::Audio("The microphone did not respond. Try another device.".into()));
        }
    };

    let paused = Arc::new(AtomicBool::new(false));
    let active_frames = Arc::new(AtomicU64::new(0));
    let worker = {
        let paused = paused.clone();
        let active_frames = active_frames.clone();
        let dropped = dropped.clone();
        let rate = info.sample_rate;
        std::thread::Builder::new()
            .name("audio-worker".into())
            .spawn(move || run_worker(cfg, rate, data_rx, paused, active_frames, (dropped, lost), stream_error))
            .map_err(|e| AppError::Audio(format!("could not start audio worker: {e}")))?
    };

    Ok(CaptureHandle {
        stop_tx,
        stream_thread: Some(stream_thread),
        worker: Some(worker),
        paused,
        active_frames,
        dropped,
        info,
    })
}

impl CaptureHandle {
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
    /// Captured (non-paused) duration, derived from sample count: monotonic and exact.
    pub fn duration_ms(&self) -> u64 {
        self.active_frames.load(Ordering::Relaxed) * 1000 / self.info.sample_rate.max(1) as u64
    }
    pub fn dropped_chunks(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Stops capture, waits for the worker to finalize files/streams, returns the outcome.
    pub fn stop(mut self) -> CaptureOutcome {
        let _ = self.stop_tx.send(());
        if let Some(t) = self.stream_thread.take() {
            let _ = t.join();
        }
        match self.worker.take().map(|w| w.join()) {
            Some(Ok(outcome)) => outcome,
            _ => CaptureOutcome {
                sample_rate: self.info.sample_rate,
                frames_written: 0,
                duration_ms: 0,
                dropped_chunks: self.dropped_chunks(),
                wav_path: None,
                error: Some("audio worker crashed".into()),
            },
        }
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(());
    }
}

fn build_stream(
    device_id: Option<&str>,
    (auto_fallback, side): (bool, Option<usize>),
    data_tx: SyncSender<Vec<f32>>,
    // Gaps, and microseconds of sound lost in them.
    (dropped, lost): (Arc<AtomicU64>, Arc<AtomicU64>),
    stream_error: Arc<Mutex<Option<String>>>,
    on_error: Option<ErrorFn>,
) -> AppResult<(cpal::Stream, CaptureInfo)> {
    let (device, fell_back) = resolve_device(device_id, auto_fallback)?;
    let device_name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Microphone".into());
    let supported = device
        .default_input_config()
        .map_err(|e| AppError::Audio(format!("the microphone has no usable input format: {e}")))?;
    let channels = supported.channels();
    let sample_rate = supported.sample_rate();
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    // Windows keeps this much sound for us if the PC is busy. Its default is about 20 ms, which slow PCs overrun.
    // Sound still arrives every 10 ms or so; the size adds no delay.
    let roomy = cpal::StreamConfig { buffer_size: cpal::BufferSize::Fixed(sample_rate / 2), ..config };

    let glitches = dropped.clone();
    let err_fn = move |err: cpal::Error| {
        // Xruns (buffer under/overruns) are transient glitches, common on slow or busy PCs:
        // count them and keep capturing. DeviceChanged means the stream already rerouted itself.
        if is_transient(err.kind()) {
            glitches.fetch_add(1, Ordering::Relaxed);
            tracing::debug!("transient audio stream event: {err}");
            return;
        }
        let msg = format!("{err}");
        let first = match stream_error.lock() {
            Ok(mut g) if g.is_none() => {
                *g = Some(msg.clone());
                true
            }
            _ => false,
        };
        // Report a fatal error once, not once per callback.
        if first {
            if let Some(cb) = &on_error {
                cb(msg);
            }
        }
    };

    macro_rules! build {
        ($t:ty) => {{
            let open = |config: &cpal::StreamConfig| {
                let tx = data_tx.clone();
                let dropped = dropped.clone();
                let lost = lost.clone();
                let mut clock = Clock::default();
                let mut first = true;
                device.build_input_stream(
                    config.clone(),
                    move |data: &[$t], info: &cpal::InputCallbackInfo| {
                        if std::mem::take(&mut first) {
                            prefer_this_thread();
                        }
                        let frames = (data.len() / usize::from(channels.max(1))) as u64;
                        let at = info.timestamp().capture;
                        let hole = clock.hole_us(at, frames, sample_rate);
                        if hole > 0 {
                            lost.fetch_add(hole, Ordering::Relaxed);
                        }
                        push_mono::<$t>(data, (channels, side), &tx, &dropped)
                    },
                    err_fn.clone(),
                    None,
                )
            };
            open(&roomy).or_else(|e| {
                tracing::info!("the microphone refused a larger buffer ({e}); using the default");
                open(&config)
            })
        }};
    }

    let stream = match format {
        SampleFormat::F32 => build!(f32),
        SampleFormat::I16 => build!(i16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::U16 => build!(u16),
        SampleFormat::U8 => build!(u8),
        SampleFormat::I8 => build!(i8),
        SampleFormat::F64 => build!(f64),
        other => return Err(AppError::Audio(format!("unsupported microphone sample format {other:?}"))),
    }
    .map_err(|e| AppError::Audio(format!("could not open the microphone: {e}")))?;

    Ok((stream, CaptureInfo { device_name, sample_rate, channels, fell_back_to_default: fell_back }))
}

/// Finds holes in the sound: every block should begin where the one before it ended.
#[derive(Default)]
struct Clock {
    /// Where the last block began, and its length in microseconds.
    last: Option<(cpal::StreamInstant, u64)>,
}

impl Clock {
    /// Microseconds missing before the block of `frames` that begins at `at`.
    fn hole_us(&mut self, at: cpal::StreamInstant, frames: u64, rate: u32) -> u64 {
        // Clocks of microphones and PCs differ a little; only a real hole counts.
        const NOTHING_US: u64 = 3_000;
        let length = frames * 1_000_000 / u64::from(rate.max(1));
        let hole = self
            .last
            .replace((at, length))
            .map_or(0, |(from, length)| (at.duration_since(from).as_micros() as u64).saturating_sub(length));
        if hole >= NOTHING_US {
            hole
        } else {
            0
        }
    }
}

/// Asks Windows to run the calling thread like those of audio programs, so that a busy PC does not make holes in the sound.
fn prefer_this_thread() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            AvSetMmThreadCharacteristicsW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        let task: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
        let mut index = 0u32;
        // SAFETY: a null-terminated name and a live counter; the calling thread's own pseudo handle.
        unsafe {
            if AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut index).is_null() {
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            }
        }
    }
}

/// Stream errors that do not end capture.
pub fn is_transient(kind: cpal::ErrorKind) -> bool {
    matches!(kind, cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged)
}

/// Real-time callback body: downmix to mono and hand off. Never blocks.
fn push_mono<T>(data: &[T], (channels, side): (u16, Option<usize>), tx: &SyncSender<Vec<f32>>, dropped: &AtomicU64)
where
    T: Sample,
    f32: FromSample<T>,
{
    let ch = channels.max(1) as usize;
    let mut mono = Vec::with_capacity(data.len() / ch);
    if ch == 1 {
        mono.extend(data.iter().map(|s| f32::from_sample(*s)));
    } else if let Some(side) = side.filter(|s| *s < ch) {
        mono.extend(data.chunks_exact(ch).map(|frame| f32::from_sample(frame[side])));
    } else {
        let inv = 1.0 / ch as f32;
        for frame in data.chunks_exact(ch) {
            let sum: f32 = frame.iter().map(|s| f32::from_sample(*s)).sum();
            mono.push(sum * inv);
        }
    }
    match tx.try_send(mono) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {
            dropped.fetch_add(1, Ordering::Relaxed);
        }
        Err(TrySendError::Disconnected(_)) => {}
    }
}

struct StreamFeeder {
    target: StreamTarget,
    cleaner: Option<Cleaner>,
    cleaned: Vec<f32>,
    resampler: Resampler,
    pending: Vec<f32>,
    frame_samples: usize,
    vad: Option<Vad>,
    scratch: Vec<f32>,
    closed: bool,
}

impl StreamFeeder {
    fn new(mut target: StreamTarget, in_rate: u32) -> Self {
        let frame_samples = (target.rate as usize * target.frame_ms as usize) / 1000;
        let cleaner = Cleaner::new(in_rate, target.noise);
        StreamFeeder {
            resampler: Resampler::new(if cleaner.is_some() { CLEAN_RATE } else { in_rate }, target.rate),
            cleaner,
            cleaned: Vec::new(),
            pending: Vec::with_capacity(frame_samples * 2),
            frame_samples: frame_samples.max(1),
            vad: target.vad.take(),
            scratch: Vec::with_capacity(4096),
            closed: false,
            target,
        }
    }

    fn send(&mut self, msg: AudioMsg) {
        if self.closed {
            return;
        }
        // Blocking send on the worker thread (never the audio callback): provides backpressure.
        // If the session ended, the receiver is gone and we stop sending.
        if self.target.tx.blocking_send(msg).is_err() {
            self.closed = true;
        }
    }

    fn push(&mut self, samples: &[f32]) {
        self.scratch.clear();
        match self.cleaner.as_mut() {
            Some(c) => {
                self.cleaned.clear();
                c.process(samples, &mut self.cleaned);
                self.resampler.process(&self.cleaned, &mut self.scratch);
            }
            None => self.resampler.process(samples, &mut self.scratch),
        }
        let out = std::mem::take(&mut self.scratch);
        self.emit(&out, false);
        self.scratch = out;
    }

    fn emit(&mut self, resampled: &[f32], _final: bool) {
        self.pending.extend_from_slice(resampled);
        let mut commit = false;
        if let Some(v) = self.vad.as_mut() {
            commit = v.process(resampled).contains(&VadEvent::Commit);
        }
        while self.pending.len() >= self.frame_samples {
            let frame: Vec<f32> = self.pending.drain(..self.frame_samples).collect();
            let mut bytes = Vec::with_capacity(frame.len() * 2);
            f32_to_pcm16_le(&frame, &mut bytes);
            self.send(AudioMsg::Pcm(bytes));
        }
        if commit {
            self.flush_pending();
            self.send(AudioMsg::Commit);
        }
    }

    fn flush_pending(&mut self) {
        if !self.pending.is_empty() {
            let frame = std::mem::take(&mut self.pending);
            let mut bytes = Vec::with_capacity(frame.len() * 2);
            f32_to_pcm16_le(&frame, &mut bytes);
            self.send(AudioMsg::Pcm(bytes));
        }
    }

    fn finish(mut self) {
        let mut tail = Vec::new();
        if let Some(c) = self.cleaner.as_mut() {
            self.cleaned.clear();
            c.flush(&mut self.cleaned);
            self.resampler.process(&self.cleaned, &mut tail);
        }
        self.resampler.flush(&mut tail);
        if !tail.is_empty() {
            self.emit(&tail, true);
        }
        self.flush_pending();
        let pending_speech = self.vad.as_ref().map(|v| v.has_pending_speech()).unwrap_or(true);
        self.send(AudioMsg::End { pending_speech });
    }
}

fn run_worker(
    mut cfg: CaptureConfig,
    rate: u32,
    data_rx: Receiver<Vec<f32>>,
    paused: Arc<AtomicBool>,
    active_frames: Arc<AtomicU64>,
    (dropped, lost): (Arc<AtomicU64>, Arc<AtomicU64>),
    stream_error: Arc<Mutex<Option<String>>>,
) -> CaptureOutcome {
    let mut error: Option<String> = None;
    let mut writer = match cfg.wav_path.as_ref() {
        Some(path) => {
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            match hound::WavWriter::create(path, spec) {
                Ok(w) => Some(w),
                Err(e) => {
                    error = Some(format!("could not create the recording file: {e}"));
                    None
                }
            }
        }
        None => None,
    };
    let mut feeder = cfg.stream.take().map(|t| StreamFeeder::new(t, rate));
    let level_every = ((rate as u64 * cfg.level_interval_ms.max(16) as u64) / 1000).max(1);
    let mut level_count: u64 = 0;
    let mut level_sumsq = 0.0f64;
    let mut level_peak = 0.0f32;
    let mut frames: u64 = 0;
    let mut write_failed = false;

    for chunk in data_rx.iter() {
        if paused.load(Ordering::Relaxed) {
            if let Some(f) = cfg.on_level.as_ref() {
                level_count += chunk.len() as u64;
                if level_count >= level_every {
                    f(0.0, 0.0);
                    level_count = 0;
                }
            }
            // A recording leaves the pause out. Voice typing hears silence instead, as if nobody spoke: the phrase being
            // spoken ends, and the connection stays.
            if let Some(f) = feeder.as_mut() {
                f.push(&vec![0.0; chunk.len()]);
            }
            continue;
        }
        if let Some(w) = writer.as_mut() {
            if !write_failed {
                for &s in &chunk {
                    let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                    if let Err(e) = w.write_sample(v) {
                        error = Some(format!("writing the recording failed: {e}"));
                        write_failed = true;
                        break;
                    }
                }
            }
        }
        if let Some(f) = feeder.as_mut() {
            f.push(&chunk);
        }
        frames += chunk.len() as u64;
        active_frames.store(frames, Ordering::Relaxed);
        if let Some(f) = cfg.on_level.as_ref() {
            for &s in &chunk {
                level_sumsq += (s * s) as f64;
                level_peak = level_peak.max(s.abs());
            }
            level_count += chunk.len() as u64;
            if level_count >= level_every {
                let rms = (level_sumsq / level_count as f64).sqrt() as f32;
                f(rms, level_peak);
                level_count = 0;
                level_sumsq = 0.0;
                level_peak = 0.0;
            }
        }
    }

    if let Some(f) = feeder.take() {
        f.finish();
    }
    let mut wav_path = None;
    if let Some(w) = writer.take() {
        match w.finalize() {
            Ok(()) => wav_path = cfg.wav_path.clone(),
            Err(e) => error = Some(format!("finalizing the recording failed: {e}")),
        }
    }
    if error.is_none() {
        if let Ok(g) = stream_error.lock() {
            error = g.clone();
        }
    }
    let (gaps, lost_ms) = (dropped.load(Ordering::Relaxed), lost.load(Ordering::Relaxed) / 1000);
    if gaps > 0 || lost_ms > 0 {
        tracing::warn!(
            "microphone: {gaps} gap(s), {lost_ms} ms lost in {} s of sound",
            frames / u64::from(rate.max(1))
        );
    }
    CaptureOutcome {
        sample_rate: rate,
        frames_written: frames,
        duration_ms: frames * 1000 / rate.max(1) as u64,
        dropped_chunks: dropped.load(Ordering::Relaxed),
        wav_path,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::{ErrorKind, StreamInstant};

    #[test]
    fn one_side_of_a_stereo_microphone_can_be_used() {
        let heard = |channels: u16, side: Option<usize>| {
            let (tx, rx) = sync_channel(1);
            push_mono(&[0.5f32, 0.0, 0.5, 0.0], (channels, side), &tx, &AtomicU64::new(0));
            rx.recv().unwrap()
        };
        assert_eq!(heard(2, None), [0.25, 0.25]);
        assert_eq!(heard(2, Some(0)), [0.5, 0.5]);
        assert_eq!(heard(2, Some(1)), [0.0, 0.0]);
        assert_eq!(heard(1, Some(1)), [0.5, 0.0, 0.5, 0.0], "a microphone with one side has no other");
    }

    #[test]
    fn while_paused_voice_typing_hears_silence() {
        let (data_tx, data_rx) = sync_channel(64);
        let (tx, mut rx) = tokio::sync::mpsc::channel(256);
        for _ in 0..50 {
            data_tx.send(vec![0.5f32; 160]).unwrap();
        }
        drop(data_tx);
        let cfg = CaptureConfig {
            device_id: None,
            auto_fallback: true,
            side: None,
            wav_path: None,
            stream: Some(StreamTarget {
                rate: 16_000,
                frame_ms: 100,
                tx,
                vad: Some(Vad::pauses(16_000)),
                noise: Noise::Off,
            }),
            level_interval_ms: 60,
            on_level: None,
            on_error: None,
        };
        let zero = || Arc::new(AtomicU64::new(0));
        let outcome = run_worker(
            cfg,
            16_000,
            data_rx,
            Arc::new(AtomicBool::new(true)),
            zero(),
            (zero(), zero()),
            Arc::new(Mutex::new(None)),
        );
        assert_eq!(outcome.duration_ms, 0, "the pause does not count");
        let mut bytes = Vec::new();
        while let Ok(msg) = rx.try_recv() {
            match msg {
                AudioMsg::Pcm(b) => bytes.extend(b),
                AudioMsg::End { pending_speech } => assert!(!pending_speech),
                AudioMsg::Commit => panic!("nobody spoke"),
            }
        }
        // Half a second, less the few samples the resampler may hold back.
        assert!(bytes.len() > 15_000 && bytes.iter().all(|b| *b == 0), "{} bytes", bytes.len());
    }

    #[test]
    fn holes_between_blocks_are_measured() {
        let at = |ms: u32| StreamInstant::new(5, ms * 1_000_000);
        let mut c = Clock::default();
        assert_eq!(c.hole_us(at(0), 480, 48_000), 0);
        assert_eq!(c.hole_us(at(10), 480, 48_000), 0);
        assert_eq!(c.hole_us(at(21), 480, 48_000), 0, "clocks are never quite equal");
        assert_eq!(c.hole_us(at(81), 480, 48_000), 50_000);
    }

    #[test]
    fn only_glitches_are_transient() {
        assert!(is_transient(ErrorKind::Xrun));
        assert!(is_transient(ErrorKind::DeviceChanged));
        assert!(!is_transient(ErrorKind::DeviceNotAvailable));
        assert!(!is_transient(ErrorKind::StreamInvalidated));
        assert!(!is_transient(ErrorKind::PermissionDenied));
    }
}
