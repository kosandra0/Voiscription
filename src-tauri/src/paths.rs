//! Application directories. Everything lives under the per-user app data / cache dirs.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult};

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub db_file: PathBuf,
    pub default_recordings_dir: PathBuf,
    pub temp_jobs_dir: PathBuf,
    pub log_dir: PathBuf,
    /// Local speech engine and models. Created only when a model is downloaded.
    pub speech_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve(app: &AppHandle) -> AppResult<Self> {
        let data_dir = app.path().app_data_dir().map_err(|e| AppError::Io(e.to_string()))?;
        let cache_dir = app.path().app_cache_dir().map_err(|e| AppError::Io(e.to_string()))?;
        let paths = AppPaths {
            db_file: data_dir.join("voiscrption.db"),
            default_recordings_dir: data_dir.join("recordings"),
            temp_jobs_dir: cache_dir.join("jobs"),
            log_dir: data_dir.join("logs"),
            speech_dir: data_dir.join("speech"),
            data_dir,
        };
        for dir in [&paths.data_dir, &paths.default_recordings_dir, &paths.temp_jobs_dir, &paths.log_dir] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(paths)
    }
}

/// Writes `bytes` to `target` atomically: a sibling temp file is written, flushed and renamed.
pub fn atomic_write(target: &Path, bytes: &[u8]) -> AppResult<()> {
    use std::io::Write;
    let parent = target.parent().ok_or_else(|| AppError::Validation("Invalid output path".into()))?;
    std::fs::create_dir_all(parent)?;
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| AppError::Validation("Invalid output file name".into()))?;
    let tmp = parent.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if let Err(e) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Removes leftover per-job temp folders from earlier runs (crash, forced quit).
pub fn clean_stale_job_dirs(temp_jobs_dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(temp_jobs_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(&p);
            }
        }
    }
}

/// Makes a string safe to use as a Windows file name component.
pub fn sanitize_file_stem(input: &str) -> String {
    let mut out: String = input
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    out = out.trim().trim_end_matches('.').to_string();
    if out.is_empty() {
        out = "untitled".into();
    }
    if out.chars().count() > 80 {
        out = out.chars().take(80).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_replaces_reserved_chars() {
        assert_eq!(sanitize_file_stem("a<b>c:d"), "a_b_c_d");
        assert_eq!(sanitize_file_stem("  name.  "), "name");
        assert_eq!(sanitize_file_stem(""), "untitled");
    }

    #[test]
    fn atomic_write_creates_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("out.txt");
        atomic_write(&target, b"hello").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello");
        atomic_write(&target, b"again").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "again");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
