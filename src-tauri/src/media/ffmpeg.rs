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
    let mut child = command(&tools.ffmpeg)
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-threads", &threads.max(1).to_string(), "-i"])
        .arg(input)
        .args(["-map", "0:a:0", "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", "-y"])
        .arg(output)
        .spawn()
        .map_err(|e| AppError::Media(format!("Could not run ffmpeg: {e}")))?;
    let mut stderr = child.stderr.take();
    let status = tokio::select! {
        s = child.wait() => s.map_err(|e| AppError::Media(format!("ffmpeg failed: {e}")))?,
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            return Err(AppError::Cancelled);
        }
    };
    if !status.success() {
        let mut msg = String::new();
        if let Some(e) = stderr.as_mut() {
            use tokio::io::AsyncReadExt;
            let mut buf = Vec::new();
            let _ = e.read_to_end(&mut buf).await;
            msg = String::from_utf8_lossy(&buf).lines().last().unwrap_or("").chars().take(200).collect();
        }
        return Err(AppError::Media(format!(
            "Audio extraction failed{}",
            if msg.is_empty() { String::new() } else { format!(": {msg}") }
        )));
    }
    Ok(())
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
