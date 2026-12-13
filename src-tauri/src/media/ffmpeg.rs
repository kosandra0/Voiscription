//! FFmpeg / ffprobe as external processes. Always invoked with a fixed executable path and an
//! argument vector (never through a shell). FFmpeg is not bundled in v1.0.0 (licensing review
//! pending): it is detected next to the app, in a user-chosen folder, or on PATH.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::Serialize;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegStatus {
    pub found: bool,
    pub ffmpeg_path: Option<String>,
    pub ffprobe_path: Option<String>,
    pub version: Option<String>,
    /// "app" | "custom" | "path"
    pub source: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

fn pair_in(dir: &Path) -> Option<FfmpegTools> {
    let ffmpeg = dir.join("ffmpeg.exe");
    let ffprobe = dir.join("ffprobe.exe");
    (ffmpeg.is_file() && ffprobe.is_file()).then_some(FfmpegTools { ffmpeg, ffprobe })
}

pub fn locate(custom_dir: Option<&str>) -> Option<(FfmpegTools, &'static str)> {
    if let Some(d) = custom_dir.filter(|d| !d.trim().is_empty()) {
        if let Some(t) = pair_in(Path::new(d)) {
            return Some((t, "custom"));
        }
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        if let Some(t) = pair_in(&dir).or_else(|| pair_in(&dir.join("ffmpeg"))) {
            return Some((t, "app"));
        }
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        if let Some(t) = pair_in(&dir) {
            return Some((t, "path"));
        }
    }
    None
}

fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// "ffmpeg version 9.0.2-essentials_build-www.gyan.dev Copyright ..." -> "9.0.2-essentials_build-www.gyan.dev"
pub fn parse_version(first_line: &str) -> String {
    let rest = first_line.trim().strip_prefix("ffmpeg version ").unwrap_or(first_line.trim());
    rest.split_whitespace().next().unwrap_or("").chars().take(60).collect()
}

pub async fn status(custom_dir: Option<&str>) -> FfmpegStatus {
    match locate(custom_dir) {
        None => FfmpegStatus { found: false, ffmpeg_path: None, ffprobe_path: None, version: None, source: None },
        Some((t, source)) => {
            let version = command(&t.ffmpeg)
                .arg("-version")
                .output()
                .await
                .ok()
                .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(parse_version));
            FfmpegStatus {
                found: version.is_some(),
                ffmpeg_path: Some(t.ffmpeg.to_string_lossy().into()),
                ffprobe_path: Some(t.ffprobe.to_string_lossy().into()),
                version,
                source: Some(source.into()),
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub has_audio: bool,
    pub has_video: bool,
    pub audio_codec: Option<String>,
    pub duration_ms: Option<i64>,
    pub format_name: Option<String>,
}

pub fn parse_probe(json: &str) -> AppResult<ProbeResult> {
    let v: serde_json::Value = serde_json::from_str(json)
        .map_err(|_| AppError::Media("Could not read this file's media information.".into()))?;
    let streams = v.get("streams").and_then(|s| s.as_array()).cloned().unwrap_or_default();
    let audio = streams.iter().find(|s| s.get("codec_type").and_then(|c| c.as_str()) == Some("audio"));
    let has_video = streams.iter().any(|s| {
        s.get("codec_type").and_then(|c| c.as_str()) == Some("video")
            && s.get("disposition").and_then(|d| d.get("attached_pic")).and_then(|a| a.as_i64()) != Some(1)
    });
    let duration_ms = v
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|d| d.parse::<f64>().ok())
        .map(|s| (s * 1000.0) as i64);
    Ok(ProbeResult {
        has_audio: audio.is_some(),
        has_video,
        audio_codec: audio.and_then(|a| a.get("codec_name")).and_then(|c| c.as_str()).map(String::from),
        duration_ms,
        format_name: v.get("format").and_then(|f| f.get("format_name")).and_then(|c| c.as_str()).map(String::from),
    })
}

pub async fn probe(tools: &FfmpegTools, input: &Path) -> AppResult<ProbeResult> {
    let out = command(&tools.ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name:stream_disposition=attached_pic:format=duration,format_name",
            "-of",
            "json",
        ])
        .arg(input)
        .output()
        .await
        .map_err(|e| AppError::Media(format!("Could not run ffprobe: {e}")))?;
    if !out.status.success() {
        return Err(AppError::Media(
            "This file could not be opened. It may be damaged or use a format FFmpeg does not support.".into(),
        ));
    }
    parse_probe(&String::from_utf8_lossy(&out.stdout))
}

/// Extracts the first audio stream to mono 16 kHz PCM16 WAV. Cancellable (kills the process).
pub async fn extract_audio(
    tools: &FfmpegTools,
    input: &Path,
    output: &Path,
    threads: u8,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let what = ["-map", "0:a:0", "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"];
    run(tools, input, output, &what, threads, cancel).await.map_err(|e| match e {
        AppError::Media(m) => AppError::Media(format!("Audio extraction failed{m}")),
        other => other,
    })
}

/// What a recording can be saved as.
pub const EXPORT_FORMATS: &[&str] = &["mp3", "m4a", "flac", "wav"];

/// Writes a copy of a recording in another format. `format` is one of `EXPORT_FORMATS`.
pub async fn convert(tools: &FfmpegTools, input: &Path, output: &Path, format: &str, threads: u8) -> AppResult<()> {
    let what: &[&str] = match format {
        "mp3" => &["-c:a", "libmp3lame", "-q:a", "2"],
        "m4a" => &["-c:a", "aac", "-b:a", "128k"],
        "flac" => &["-c:a", "flac"],
        _ => &["-c:a", "pcm_s16le"],
    };
    run(tools, input, output, what, threads, &CancellationToken::new()).await.map_err(|e| match e {
        AppError::Media(m) => AppError::Media(format!("The recording could not be converted{m}")),
        other => other,
    })
}

/// Runs FFmpeg with one input and one output. Cancelling kills it. The error holds only the last line it wrote.
async fn run(
    tools: &FfmpegTools,
    input: &Path,
    output: &Path,
    what: &[&str],
    threads: u8,
    cancel: &CancellationToken,
) -> AppResult<()> {
    use tokio::io::AsyncReadExt;
    let mut child = command(&tools.ffmpeg)
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-threads", &threads.max(1).to_string(), "-i"])
        .arg(input)
        .args(what)
        .arg("-y")
        .arg(output)
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| AppError::Media(format!(": {e}")))?;
    // Read while it runs: a damaged file can give more messages than the pipe holds, and FFmpeg would wait for ever.
    let mut stderr = child.stderr.take();
    let messages = async {
        let (mut tail, mut buf) = (Vec::new(), [0u8; 4096]);
        while let Some(n) = match stderr.as_mut() {
            Some(e) => e.read(&mut buf).await.ok().filter(|n| *n > 0),
            None => None,
        } {
            tail.extend_from_slice(&buf[..n]);
            let extra = tail.len().saturating_sub(8192);
            tail.drain(..extra);
        }
        tail
    };
    let (status, tail) = tokio::select! {
        done = async { tokio::join!(child.wait(), messages) } => done,
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            return Err(AppError::Cancelled);
        }
    };
    if status.map_err(|e| AppError::Media(format!(": {e}")))?.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&tail);
    let last: String = text.lines().last().unwrap_or("").chars().take(200).collect();
    Err(AppError::Media(if last.is_empty() { String::new() } else { format!(": {last}") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_version_line() {
        assert_eq!(
            parse_version("ffmpeg version 9.0.2-essentials_build-www.gyan.dev Copyright (c) 2000-2026"),
            "9.0.2-essentials_build-www.gyan.dev"
        );
        assert_eq!(parse_version("ffmpeg version n7.1 Copyright"), "n7.1");
    }

    /// Needs FFmpeg on this PC; says so and passes where there is none.
    #[tokio::test]
    async fn a_recording_is_converted_and_a_damaged_file_refused() {
        let Some((tools, _)) = locate(None) else {
            println!("no FFmpeg here: not tested");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("in.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&wav, spec).unwrap();
        (0..32_000).for_each(|i| w.write_sample(((i % 80) * 100) as i16).unwrap());
        w.finalize().unwrap();
        for format in ["mp3", "m4a", "flac"] {
            let out = dir.path().join(format!("out.part.{format}"));
            convert(&tools, &wav, &out, format, 1).await.unwrap();
            let p = probe(&tools, &out).await.unwrap();
            assert!(p.has_audio && (p.duration_ms.unwrap() - 2_000).abs() < 150, "{format}: {p:?}");
        }
        let bad = dir.path().join("bad.wav");
        std::fs::write(&bad, vec![7u8; 5_000]).unwrap();
        let e = convert(&tools, &bad, &dir.path().join("x.mp3"), "mp3", 1).await.unwrap_err().to_string();
        assert!(e.contains("could not be converted"), "{e}");
    }

    #[test]
    fn parses_probe_json() {
        let r = parse_probe(
            r#"{"streams":[{"codec_name":"h264","codec_type":"video","disposition":{"attached_pic":0}},{"codec_name":"aac","codec_type":"audio"}],
                "format":{"format_name":"mov,mp4,m4a","duration":"12.500"}}"#,
        )
        .unwrap();
        assert!(r.has_audio && r.has_video);
        assert_eq!(r.audio_codec.as_deref(), Some("aac"));
        assert_eq!(r.duration_ms, Some(12_500));
        let silent = parse_probe(r#"{"streams":[{"codec_name":"h264","codec_type":"video"}],"format":{}}"#).unwrap();
        assert!(!silent.has_audio);
        let mp3_art = parse_probe(
            r#"{"streams":[{"codec_type":"audio","codec_name":"mp3"},{"codec_type":"video","codec_name":"png","disposition":{"attached_pic":1}}],"format":{}}"#,
        )
        .unwrap();
        assert!(!mp3_art.has_video);
    }
}
