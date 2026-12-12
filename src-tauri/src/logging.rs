//! File logging with a size cap (one rotated backup). Callers must never log secrets,
//! Authorization headers, transcript text or audio: only state, sizes and error kinds.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Mutex;

use tracing_subscriber::fmt::MakeWriter;

const MAX_LOG_BYTES: u64 = 1024 * 1024;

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

pub fn init(log_dir: PathBuf) {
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
