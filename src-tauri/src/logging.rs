//! File logging with a size cap (one rotated backup). Callers must never log secrets,
//! Authorization headers, transcript text or audio: only state, sizes and error kinds.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use tracing_subscriber::fmt::MakeWriter;

const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// The sign-in log: what happened with each way of signing in, and why it failed. It is a file of its own so that a
/// sign-in problem can be read without the rest. Never passwords, codes, tokens, addresses or file paths.
static SIGN_IN: OnceLock<CappedLog> = OnceLock::new();

pub struct CappedLog {
    path: PathBuf,
    inner: Mutex<Option<File>>,
}

impl CappedLog {
    pub fn new(path: PathBuf) -> Self {
        CappedLog { path, inner: Mutex::new(None) }
    }

    fn write_bytes(&self, buf: &[u8]) -> io::Result<()> {
        let mut guard = self.inner.lock().map_err(|_| io::Error::other("log lock poisoned"))?;
        let too_big = std::fs::metadata(&self.path).map(|m| m.len() > MAX_LOG_BYTES).unwrap_or(false);
        if too_big {
            *guard = None;
            let backup = self.path.with_extension("log.1");
            let _ = std::fs::remove_file(&backup);
            let _ = std::fs::rename(&self.path, &backup);
        }
        if guard.is_none() {
            *guard = Some(OpenOptions::new().create(true).append(true).open(&self.path)?);
        }
        if let Some(f) = guard.as_mut() {
            f.write_all(buf)?;
        }
        Ok(())
    }
}

pub struct CappedLogWriter<'a>(&'a CappedLog);

impl Write for CappedLogWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write_bytes(buf)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for CappedLog {
    type Writer = CappedLogWriter<'a>;
    fn make_writer(&'a self) -> Self::Writer {
        CappedLogWriter(self)
    }
}

fn sign_in_line(stamp: &str, text: &str) -> String {
    let flat: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(300).collect();
    format!("{stamp} {flat}\n")
}

/// Adds one line to `sign-in.log`. Does nothing before the log is set up.
pub fn sign_in(text: &str) {
    if let Some(log) = SIGN_IN.get() {
        let stamp = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let _ = log.write_bytes(sign_in_line(&stamp, text).as_bytes());
    }
}

pub fn init(log_dir: PathBuf) {
    let _ = SIGN_IN.set(CappedLog::new(log_dir.join("sign-in.log")));
    let log = CappedLog::new(log_dir.join("voiscrption.log"));
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_target(false)
        .with_writer(log)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_line_is_one_short_line() {
        let line = sign_in_line("T", "google: failed: first\nsecond\r\n\u{7}third");
        assert_eq!(line, "T google: failed: first second   third\n");
        let long = sign_in_line("T", &"x".repeat(1000));
        assert_eq!(long.trim_end().len(), 2 + 300);
    }

    #[test]
    fn the_sign_in_log_is_a_file_of_its_own() {
        let dir = std::env::temp_dir().join(format!("voiscrption-signin-log-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = CappedLog::new(dir.join("sign-in.log"));
        log.write_bytes(sign_in_line("T", "spotify: sign-in started").as_bytes()).unwrap();
        log.write_bytes(sign_in_line("T", "spotify: sign-in failed").as_bytes()).unwrap();
        let text = std::fs::read_to_string(dir.join("sign-in.log")).unwrap();
        assert_eq!(text, "T spotify: sign-in started\nT spotify: sign-in failed\n");
        std::fs::remove_dir_all(&dir).unwrap();
        // Before the log is set up, writing a line is harmless.
        sign_in("nothing happens");
    }
}
