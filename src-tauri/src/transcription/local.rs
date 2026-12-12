//! On-device speech recognition with Vosk (Apache 2.0): no account, no key and no network after the download.
//!
//! * The engine DLLs and each model are downloaded only when the user asks, from fixed official addresses, and are
//!   checked against pinned SHA-256 values before they are unpacked or loaded.
//! * The DLL is loaded at run time, so the app starts and runs normally without it.
//! * A model is read into memory when first needed, shared by dictation and file jobs, and released after a minute
//!   without use. Recognition uses one thread per recogniser and never runs on an audio, async or UI thread.
//! * Vosk writes lowercase text without punctuation. Nothing is added to it here.

use std::ffi::{c_char, c_float, c_int, c_void, CStr, CString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::protocol::LiveEvent;
use super::types::{FileTranscription, ProviderError, ProviderErrorKind, TimedSegment};
use crate::audio::capture::AudioMsg;
use crate::error::{AppError, AppResult};

pub const RATE: u32 = 16_000;
/// Short parts give file jobs visible progress and a quick resume; there is no upload limit here.
pub const FILE_CHUNK_SECS: u32 = 120;
/// A model without users stays in memory this long.
const KEEP_LOADED: Duration = Duration::from_secs(60);

/// A file this app may download: fixed address, exact size and checksum.
#[derive(Clone, Copy, Debug)]
pub struct Package {
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    pub unpacked_bytes: u64,
}

const ENGINE_DIR: &str = "vosk-0.3.45";
const ENGINE_FILES: &[&str] = &["libvosk.dll", "libstdc++-6.dll", "libgcc_s_seh-1.dll", "libwinpthread-1.dll"];
pub const ENGINE: Package = Package {
    url: "https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-win64-0.3.45.zip",
    bytes: 14_882_445,
    sha256: "f1dcc9cca460630f81ea8f71794f69c80bed6556d2a4e6237b5785e1d2dff34b",
    unpacked_bytes: 29_000_000,
};

pub struct LocalModel {
    pub id: &'static str,
    pub name: &'static str,
    pub language: &'static str,
    pub language_code: &'static str,
    pub quality: &'static str,
    /// Measured on the reference PC, or said to be unmeasured.
    pub measured: &'static str,
    pub package: Package,
}

macro_rules! vosk_model {
    ($id:literal, $language:literal, $code:literal, $quality:literal, $bytes:literal, $sha256:literal, $unpacked:literal) => {
        LocalModel {
            id: $id,
            name: concat!($language, ", small"),
            language: $language,
            language_code: $code,
            quality: $quality,
            measured: "Speed on this PC has not been measured.",
            package: Package {
                url: concat!("https://alphacephei.com/vosk/models/", $id, ".zip"),
                bytes: $bytes,
                sha256: $sha256,
                unpacked_bytes: $unpacked,
            },
        }
    };
}

/// English and Hindi first, then by name. Only models with a stated Apache 2.0 or MIT licence are listed.
/// The publisher gives MD5 values at most; these were computed from the official HTTPS downloads on 2026-12-12,
/// so a later change of the file at that address is refused.
pub const MODELS: &[LocalModel] = &[
    LocalModel {
        id: "vosk-model-small-en-in-0.4",
        name: "English (India), small",
        language: "English (India)",
        language_code: "en",
        quality: "Small model: good for clear dictation, less accurate than cloud models.",
        measured: "On the reference PC (Pentium G3240, one thread): about 3.5 times faster than real time, about 150 MB of memory.",
        package: Package {
            url: "https://alphacephei.com/vosk/models/vosk-model-small-en-in-0.4.zip",
            bytes: 37_573_330,
            sha256: "20663dcac4d5cb783a579c54d98339344a688e4ec6e1b4a4b059fd1235454cc7",
            unpacked_bytes: 60_000_000,
        },
    },
    LocalModel {
        id: "vosk-model-small-en-us-0.15",
        name: "English (US), small",
        language: "English (US)",
        language_code: "en",
        quality: "Small model: good for clear dictation, less accurate than cloud models.",
        measured: "On the reference PC (Pentium G3240, one thread): about 3 times faster than real time, about 185 MB of memory.",
        package: Package {
            url: "https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip",
            bytes: 41_205_931,
            sha256: "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498",
            unpacked_bytes: 75_000_000,
        },
    },
    LocalModel {
        id: "vosk-model-small-hi-0.22",
        name: "Hindi, small",
        language: "Hindi",
        language_code: "hi",
        quality: "Small model: less accurate than cloud models.",
        measured: "Speed and accuracy with Hindi speech have not been measured. It may fall behind on older PCs.",
        package: Package {
            url: "https://alphacephei.com/vosk/models/vosk-model-small-hi-0.22.zip",
            bytes: 44_458_845,
            sha256: "7c50a10866889f0ac21d912c20537a055a597ed09fc1d3e5bcd798f9f0017e48",
            unpacked_bytes: 87_000_000,
        },
    },
    vosk_model!("vosk-model-small-ar-tn-0.1-linto", "Arabic (Tunisian)", "ar", "Publisher's own tests: about 16 wrong words in 100.", 165_703_754, "dec314da301a22ceee91a9c7121f469e17f6be9dbb6fce8c3d37739a20d16b38", 279_000_000),
    vosk_model!("vosk-model-small-ca-0.4", "Catalan", "ca", "The publisher gives no accuracy figure.", 43_405_881, "99f90bfff5c2b187c705ddbc20aaa2600eddc359466f404404f1db6029fba5d4", 95_000_000),
    vosk_model!("vosk-model-small-cn-0.22", "Chinese (Mandarin)", "zh", "Publisher's own tests: about 17 to 38 wrong words in 100.", 43_898_754, "3af8b0e7e0f835ae9d414ce5df580237a3cfb08d586c9fbbb0f7ff29ad5b14ba", 69_000_000),
    vosk_model!("vosk-model-small-cs-0.4-rhasspy", "Czech", "cs", "Publisher's own tests: about 21 wrong words in 100.", 46_088_666, "287c3bbefc8ad67b4ab9636eecef3d62acc3719990777d03e226db5a7f19fbda", 71_000_000),
    vosk_model!("vosk-model-small-nl-0.22", "Dutch", "nl", "Publisher's own tests: about 22 to 27 wrong words in 100.", 40_441_176, "039811c3b829de64e4f123a9f684a53784005b212a346ac0b899dc7efce2ed0a", 69_000_000),
    vosk_model!("vosk-model-small-eo-0.42", "Esperanto", "eo", "Publisher's own tests: about 7 wrong words in 100.", 43_839_401, "4459ca908f7eae862a5975305f2a720735f5205a9884d8f559dc46fe70034636", 69_000_000),
    vosk_model!("vosk-model-small-fr-0.22", "French", "fr", "Publisher's own tests: about 19 to 27 wrong words in 100.", 42_233_323, "cabf6180e177eb9b3a9a9d43a437bd5e549f3a7d09525e5d69a3fed787be12ad", 69_000_000),
    vosk_model!("vosk-model-small-ka-0.42", "Georgian", "ka", "Publisher's own tests: about 14 to 18 wrong words in 100.", 45_682_310, "a4aa25c879c479428694d6839bbdfcaf1e879361f34f6a9301d750e95cc63b6d", 98_000_000),
    vosk_model!("vosk-model-small-de-0.15", "German", "de", "Publisher's own tests: about 14 to 31 wrong words in 100.", 46_499_967, "b7e53c90b1f0a38456f4cd62b366ecd58803cd97cd42b06438e2c131713d5e43", 96_000_000),
    vosk_model!("vosk-model-small-gu-0.42", "Gujarati", "gu", "Publisher's own tests: about 20 wrong words in 100.", 108_054_987, "e87b7055e52b38a493a8308cf815b6fc05b9a89ef8aee18b4cbc2867cfc5f42a", 348_000_000),
    vosk_model!("vosk-model-small-it-0.22", "Italian", "it", "Publisher's own tests: about 17 to 26 wrong words in 100.", 49_665_141, "9ec65e75861d1c6c2e457cccd932705340dcdf233f5b239f00733b4de0bf3267", 92_000_000),
    vosk_model!("vosk-model-small-ja-0.22", "Japanese", "ja", "Publisher's own tests: about 10 to 17 wrong characters in 100.", 49_704_573, "efa092d280153a77615e9e0c7d7283e93e600de3d19d3bec686c57ef19d52eac", 99_000_000),
    vosk_model!("vosk-model-small-kz-0.42", "Kazakh", "kk", "Publisher's own tests: about 10 to 30 wrong words in 100.", 59_697_294, "b6d6bfe6195c866805bd18b1f56723e4d2ba4866e81df1481006d0c5704fda4f", 107_000_000),
    vosk_model!("vosk-model-small-ko-0.22", "Korean", "ko", "Publisher's own tests: about 28 wrong words in 100.", 86_914_329, "eea36124087fed26c59996a4761519458e3bd185e8ea9d9865ad8760c4a1d989", 265_000_000),
    vosk_model!("vosk-model-small-ky-0.42", "Kyrgyz", "ky", "Publisher's own tests: about 17 to 19 wrong words in 100.", 51_041_096, "7a3595e6a6bd138e1f82689e7b13bdc838d84d96a83cbb1848658ee5094307b2", 92_000_000),
    vosk_model!("vosk-model-small-fa-0.42", "Persian (Farsi)", "fa", "Publisher's own tests: about 14 to 23 wrong words in 100.", 53_431_220, "977cb5faa538f3a835ccfd35f5f6d8284b5c450b89c700b9bd4736b66536ad46", 102_000_000),
    vosk_model!("vosk-model-small-pl-0.22", "Polish", "pl", "Publisher's own tests: about 12 to 18 wrong words in 100.", 52_979_372, "c4cd16498ea544f446f9e9a55cbd602b71cfe5a2b6f2b0834d81e1b6fce15f0d", 96_000_000),
    vosk_model!("vosk-model-small-pt-0.3", "Portuguese", "pt", "Publisher's own tests: about 33 to 69 wrong words in 100.", 32_453_112, "6e1ce909032e1afa7a88e68a3d628ecafff302bdf195befab308826c395e93b7", 54_000_000),
    vosk_model!("vosk-model-small-ru-0.22", "Russian", "ru", "Publisher's own tests: about 12 to 32 wrong words in 100.", 46_236_750, "961d5ff98a17f4aa6de69864d0aa71fa5bac682301d2b5d17a3f24c5c99a46d4", 92_000_000),
    vosk_model!("vosk-model-small-es-0.42", "Spanish", "es", "Publisher's own tests: about 11 to 17 wrong words in 100.", 39_817_833, "09b239888f633ef2f0b4e09736e3d9936acfd810bc65d53fad45261762c6511f", 61_000_000),
    vosk_model!("vosk-model-small-tg-0.22", "Tajik", "tg", "Publisher's own tests: about 38 wrong words in 100.", 51_879_043, "870a7e0051e0cdc019e8d5f03acd89b44ef32f8d3935e2cf4e834d61921f0175", 105_000_000),
    vosk_model!("vosk-model-small-te-0.42", "Telugu", "te", "Poor accuracy: the publisher's own test shows about 88 wrong words in 100.", 60_544_249, "3e77b05becc7599a596ccebd8b22cb95eb4eca0cfca524827cdfbfd66af09497", 128_000_000),
    vosk_model!("vosk-model-small-tr-0.3", "Turkish", "tr", "The publisher gives no accuracy figure.", 36_855_784, "8c8d07cec1bce31add14967c16891c84152cdf76d391e33c08278119b9ea96e5", 59_000_000),
    vosk_model!("vosk-model-small-uz-0.22", "Uzbek", "uz", "Publisher's own tests: about 13 to 14 wrong words in 100.", 51_061_189, "ffb77328df64f222a3fac6e368e0baff9dc1258f11b6b5ca5deaa82e5f688e6a", 107_000_000),
    vosk_model!("vosk-model-small-vn-0.4", "Vietnamese", "vi", "Publisher's own tests: about 16 wrong words in 100.", 33_656_337, "efe5c8494212110471a79befc48c79da679e5b1fc52a4ffb500222ff86d622e5", 54_000_000),
];

pub fn model(id: &str) -> AppResult<&'static LocalModel> {
    MODELS.iter().find(|m| m.id == id).ok_or_else(|| AppError::Validation("Unknown local speech model.".into()))
}

fn err(kind: ProviderErrorKind, msg: impl Into<String>) -> ProviderError {
    ProviderError::new("local", kind, msg)
}

// ---------- files on disk ----------

/// `<app data>\speech`: `engine\`, `models\` and, during a download, `tmp\`.
#[derive(Clone, Debug)]
pub struct SpeechDir(pub PathBuf);

impl SpeechDir {
    fn engine(&self) -> PathBuf {
        self.0.join("engine").join(ENGINE_DIR)
    }
    fn model(&self, id: &str) -> PathBuf {
        self.0.join("models").join(id)
    }
    fn tmp(&self) -> PathBuf {
        self.0.join("tmp")
    }
    pub fn engine_installed(&self) -> bool {
        ENGINE_FILES.iter().all(|f| self.engine().join(f).is_file())
    }
    /// Directories appear under their final name only after a complete, verified unpack.
    pub fn model_installed(&self, id: &str) -> bool {
        // Older models (Portuguese) keep their files in the top folder; the engine accepts both layouts.
        let dir = self.model(id);
        dir.join("am").join("final.mdl").is_file() || dir.join("final.mdl").is_file()
    }
    pub fn ready(&self, id: &str) -> bool {
        model(id).is_ok() && self.engine_installed() && self.model_installed(id)
    }
    /// Removes what an interrupted download left behind.
    pub fn clean_tmp(&self) {
        let _ = std::fs::remove_dir_all(self.tmp());
    }
}

fn dir_size(p: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(p) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

// ---------- status for the UI ----------

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelView {
    pub id: &'static str,
    pub name: &'static str,
    pub language: &'static str,
    pub language_code: &'static str,
    pub quality: &'static str,
    pub measured: &'static str,
    pub download_bytes: u64,
    /// Size on disk when installed, otherwise the approximate size after unpacking.
    pub disk_bytes: u64,
    pub installed: bool,
    pub loaded: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub model_id: String,
    /// "engine" | "model" | "unpacking"
    pub phase: &'static str,
    pub done: u64,
    pub total: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LocalStatus {
    pub engine_installed: bool,
    pub engine_version: &'static str,
    pub engine_download_bytes: u64,
    pub folder: String,
    pub models: Vec<LocalModelView>,
    pub installing: Option<InstallProgress>,
}

pub fn status(dir: &SpeechDir) -> LocalStatus {
    // While a model is being read the cache is locked; do not make the UI wait for it.
    let loaded = CACHE.try_lock().ok().and_then(|c| c.model.as_ref().map(|(id, _)| id.clone()));
    LocalStatus {
        engine_installed: dir.engine_installed(),
        engine_version: "Vosk 0.3.45",
        engine_download_bytes: ENGINE.bytes,
        folder: dir.0.to_string_lossy().into(),
        models: MODELS
            .iter()
            .map(|m| {
                let installed = dir.model_installed(m.id);
                LocalModelView {
                    id: m.id,
                    name: m.name,
                    language: m.language,
                    language_code: m.language_code,
                    quality: m.quality,
                    measured: m.measured,
                    download_bytes: m.package.bytes,
                    disk_bytes: if installed { dir_size(&dir.model(m.id)) } else { m.package.unpacked_bytes },
                    installed,
                    loaded: loaded.as_deref() == Some(m.id),
                }
            })
            .collect(),
        installing: lock(&INSTALL).as_ref().map(|(p, _)| p.clone()),
    }
}

// ---------- install / remove ----------

static INSTALL: Mutex<Option<(InstallProgress, CancellationToken)>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn cancel_install() {
    if let Some((_, c)) = lock(&INSTALL).as_ref() {
        c.cancel();
    }
}

/// Downloads the engine (first time) and one model. Only called after the user confirmed the download.
pub async fn install(
    dir: &SpeechDir,
    id: &str,
    on_progress: &(dyn Fn(&InstallProgress) + Send + Sync),
) -> AppResult<()> {
    let m = model(id)?;
    let cancel = CancellationToken::new();
    {
        let mut g = lock(&INSTALL);
        if g.is_some() {
            return Err(AppError::Busy("Another model is being downloaded. Wait for it or cancel it first.".into()));
        }
        let p = InstallProgress { model_id: id.into(), phase: "model", done: 0, total: m.package.bytes };
        *g = Some((p, cancel.clone()));
    }
    let report = |phase: &'static str, done: u64, total: u64| {
        let p = InstallProgress { model_id: id.into(), phase, done, total };
        if let Some(i) = lock(&INSTALL).as_mut() {
            i.0 = p.clone();
        }
        on_progress(&p);
    };
    let result = install_inner(dir, m, &cancel, &report).await;
    dir.clean_tmp();
    *lock(&INSTALL) = None;
    result
}

async fn install_inner(
    dir: &SpeechDir,
    m: &'static LocalModel,
    cancel: &CancellationToken,
    report: &(dyn Fn(&'static str, u64, u64) + Send + Sync),
) -> AppResult<()> {
    let need_engine = !dir.engine_installed();
    let need_model = !dir.model_installed(m.id);
    std::fs::create_dir_all(dir.tmp())?;
    let needed = [(need_engine, &ENGINE), (need_model, &m.package)]
        .iter()
        .filter(|(n, _)| *n)
        .map(|(_, p)| p.bytes + p.unpacked_bytes)
        .sum::<u64>();
    if let Some(free) = free_bytes(&dir.0) {
        if free < needed + 50_000_000 {
            return Err(AppError::Io(format!(
                "Not enough free disk space: about {} MB are needed.",
                (needed + 50_000_000) / 1_000_000
            )));
        }
    }
    if need_engine {
        let zip = dir.tmp().join("engine.zip");
        fetch(&ENGINE, &zip, cancel, &|d| report("engine", d, ENGINE.bytes)).await?;
        report("unpacking", 0, 0);
        place(zip, dir.tmp().join("engine"), dir.engine(), Some(ENGINE_FILES)).await?;
    }
    if need_model {
        let zip = dir.tmp().join("model.zip");
        fetch(&m.package, &zip, cancel, &|d| report("model", d, m.package.bytes)).await?;
        report("unpacking", 0, 0);
        place(zip, dir.tmp().join("model"), dir.model(m.id), None).await?;
    }
    if !dir.ready(m.id) {
        return Err(AppError::Io("The downloaded model is incomplete. Try the download again.".into()));
    }
    Ok(())
}

/// Streams a package to `to`, checking size and SHA-256. A wrong file is deleted and reported.
async fn fetch(
    p: &Package,
    to: &Path,
    cancel: &CancellationToken,
    progress: &(dyn Fn(u64) + Send + Sync),
) -> AppResult<()> {
    use tokio::io::AsyncWriteExt;
    let net = |_| {
        AppError::Provider(err(
            ProviderErrorKind::Network,
            "The download was interrupted. Check your internet connection and try again.",
        ))
    };
    let stalled =
        |_| AppError::Provider(err(ProviderErrorKind::Timeout, "The download stopped responding. Try again later."));
    let stall = Duration::from_secs(45);
    let run = async {
        let mut resp = tokio::time::timeout(stall, super::http::client().get(p.url).send())
            .await
            .map_err(stalled)?
            .map_err(net)?;
        if !resp.status().is_success() {
            return Err(AppError::Provider(err(
                ProviderErrorKind::Server,
                format!("The download server answered with status {}.", resp.status().as_u16()),
            )));
        }
        let mut file = tokio::fs::File::create(to).await?;
        let (mut hash, mut done, mut shown) = (Sha256::new(), 0u64, Instant::now());
        progress(0);
        while let Some(chunk) = tokio::time::timeout(stall, resp.chunk()).await.map_err(stalled)?.map_err(net)? {
            done += chunk.len() as u64;
            if done > p.bytes {
                break;
            }
            hash.update(&chunk);
            file.write_all(&chunk).await?;
            if shown.elapsed() >= Duration::from_millis(250) {
                shown = Instant::now();
                progress(done);
            }
        }
        file.flush().await?;
        let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if done != p.bytes || actual != p.sha256 {
            return Err(AppError::Validation(
                "The downloaded file does not match the expected checksum, so it was deleted and not installed.".into(),
            ));
        }
        progress(done);
        Ok(())
    };
    let result = tokio::select! {
        r = run => r,
        _ = cancel.cancelled() => Err(AppError::Cancelled),
    };
    if result.is_err() {
        let _ = tokio::fs::remove_file(to).await;
    }
    result
}

/// Unpacks into a temporary folder, then moves it to its final name in one step.
async fn place(zip: PathBuf, tmp: PathBuf, to: PathBuf, only: Option<&'static [&'static str]>) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let _ = std::fs::remove_dir_all(&tmp);
        unpack(&zip, &tmp, only)?;
        let _ = std::fs::remove_file(&zip);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = std::fs::remove_dir_all(&to);
        std::fs::rename(&tmp, &to)?;
        Ok(())
    })
    .await
    .map_err(|_| AppError::Internal("unpacking crashed".into()))?
}

/// Unpacks a zip without its single top folder. Entries that point outside the target are refused.
fn unpack(zip: &Path, to: &Path, only: Option<&[&str]>) -> AppResult<()> {
    const MAX_TOTAL: u64 = 400_000_000;
    let bad = |_| AppError::Io("The downloaded archive could not be read.".into());
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip)?).map_err(bad)?;
    std::fs::create_dir_all(to)?;
    let mut total = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(bad)?;
        let Some(path) = entry.enclosed_name() else {
            return Err(AppError::Validation("The downloaded archive contains an unsafe path.".into()));
        };
        let inner: PathBuf = path.components().skip(1).collect();
        if inner.as_os_str().is_empty() || only.is_some_and(|o| !o.iter().any(|f| Path::new(f) == inner)) {
            continue;
        }
        let target = to.join(&inner);
        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::File::create(&target)?;
        total += std::io::copy(&mut entry.take(MAX_TOTAL - total), &mut out)?;
        if total >= MAX_TOTAL {
            return Err(AppError::Validation("The downloaded archive is larger than expected.".into()));
        }
    }
    Ok(())
}

/// Deletes a model from disk. Refused while it is in use.
pub fn remove(dir: &SpeechDir, id: &str) -> AppResult<()> {
    model(id)?;
    let mut c = lock(&CACHE);
    if let Some((loaded, m)) = &c.model {
        if loaded == id {
            if Arc::strong_count(m) > 1 {
                return Err(AppError::Busy("This model is in use. Stop voice typing or the running job first.".into()));
            }
            c.model = None;
        }
    }
    let path = dir.model(id);
    if path.exists() {
        std::fs::remove_dir_all(&path)?;
    }
    Ok(())
}

#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn free_bytes(p: &Path) -> Option<u64> {
    let w = wide(p);
    let mut free = 0u64;
    // SAFETY: `w` is a live null-terminated path and `free` a valid output pointer.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            w.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(not(windows))]
fn free_bytes(_: &Path) -> Option<u64> {
    None
}

/// The engine opens files with narrow (ANSI) paths, so a path with other characters needs its short form.
fn narrow_path(p: &Path) -> Result<CString, ProviderError> {
    let text = p.to_string_lossy().to_string();
    #[cfg(windows)]
    let text = if text.is_ascii() {
        text
    } else {
        let w = wide(p);
        let mut buf = [0u16; 1024];
        // SAFETY: `w` is null-terminated; `buf` is valid for its stated length.
        let n = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
        } as usize;
        String::from_utf16_lossy(&buf[..n.min(buf.len())])
    };
    if text.is_empty() || !text.is_ascii() {
        return Err(err(
            ProviderErrorKind::BadRequest,
            "The speech engine cannot open its model because the Windows user folder contains characters it does not support.",
        ));
    }
    CString::new(text).map_err(|_| err(ProviderErrorKind::BadRequest, "Invalid model path."))
}

// ---------- engine ----------

type Ptr = *mut c_void;

struct Api {
    model_new: unsafe extern "C" fn(*const c_char) -> Ptr,
    model_free: unsafe extern "C" fn(Ptr),
    rec_new: unsafe extern "C" fn(Ptr, c_float) -> Ptr,
    rec_free: unsafe extern "C" fn(Ptr),
    set_words: unsafe extern "C" fn(Ptr, c_int),
    accept: unsafe extern "C" fn(Ptr, *const c_char, c_int) -> c_int,
    result: unsafe extern "C" fn(Ptr) -> *const c_char,
    partial: unsafe extern "C" fn(Ptr) -> *const c_char,
    final_result: unsafe extern "C" fn(Ptr) -> *const c_char,
}

/// Loads the engine once; it stays loaded until the app exits.
fn api(dir: &SpeechDir) -> Result<&'static Api, ProviderError> {
    static API: OnceLock<Api> = OnceLock::new();
    if let Some(a) = API.get() {
        return Ok(a);
    }
    if !dir.engine_installed() {
        return Err(not_installed());
    }
    let path = dir.engine().join("libvosk.dll");
    let failed = |e: libloading::Error| {
        tracing::warn!("local speech engine did not load: {e}");
        err(
            ProviderErrorKind::Server,
            "The speech engine files could not be loaded. Remove the model and download it again.",
        )
    };
    // SAFETY: the library was verified against its pinned checksum when installed, its dependencies are searched only
    // beside it and in System32, and the symbol types match vosk_api.h 0.3.45. It is leaked, so symbols stay valid.
    let a = unsafe {
        #[cfg(windows)]
        let lib: libloading::Library = {
            use libloading::os::windows::{Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};
            Library::load_with_flags(&path, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)
                .map_err(failed)?
                .into()
        };
        #[cfg(not(windows))]
        let lib = libloading::Library::new(&path).map_err(failed)?;
        let lib: &'static libloading::Library = Box::leak(Box::new(lib));
        let log: libloading::Symbol<unsafe extern "C" fn(c_int)> = lib.get(b"vosk_set_log_level\0").map_err(failed)?;
        log(-1);
        Api {
            model_new: *lib.get(b"vosk_model_new\0").map_err(failed)?,
            model_free: *lib.get(b"vosk_model_free\0").map_err(failed)?,
            rec_new: *lib.get(b"vosk_recognizer_new\0").map_err(failed)?,
            rec_free: *lib.get(b"vosk_recognizer_free\0").map_err(failed)?,
            set_words: *lib.get(b"vosk_recognizer_set_words\0").map_err(failed)?,
            accept: *lib.get(b"vosk_recognizer_accept_waveform\0").map_err(failed)?,
            result: *lib.get(b"vosk_recognizer_result\0").map_err(failed)?,
            partial: *lib.get(b"vosk_recognizer_partial_result\0").map_err(failed)?,
            final_result: *lib.get(b"vosk_recognizer_final_result\0").map_err(failed)?,
        }
    };
    Ok(API.get_or_init(|| a))
}

fn not_installed() -> ProviderError {
    err(
        ProviderErrorKind::ModelUnavailable,
        "No local speech model is installed. Download one under AI Providers > Local models.",
    )
}

struct Model {
    ptr: Ptr,
    api: &'static Api,
}
// SAFETY: a Vosk model is read-only after loading and documented for sharing between recognisers on several threads.
unsafe impl Send for Model {}
unsafe impl Sync for Model {}

impl Drop for Model {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from vosk_model_new and is freed once.
        unsafe { (self.api.model_free)(self.ptr) }
    }
}

struct Cache {
    model: Option<(String, Arc<Model>)>,
    last_used: Option<Instant>,
    reaper: bool,
}
static CACHE: Mutex<Cache> = Mutex::new(Cache { model: None, last_used: None, reaper: false });

/// A loaded model in use. Dropping the last one starts the release countdown.
struct Lease(Arc<Model>);

impl Drop for Lease {
    fn drop(&mut self) {
        let mut c = lock(&CACHE);
        c.last_used = Some(Instant::now());
        if !c.reaper {
            c.reaper = std::thread::Builder::new().name("local-asr-release".into()).spawn(reap).is_ok();
        }
    }
}

/// Waits until the cached model has been unused for `KEEP_LOADED`, frees it and ends.
fn reap() {
    loop {
        std::thread::sleep(Duration::from_secs(10));
        let mut c = lock(&CACHE);
        let in_use = c.model.as_ref().is_some_and(|(_, m)| Arc::strong_count(m) > 1);
        let recent = c.last_used.is_some_and(|t| t.elapsed() < KEEP_LOADED);
        if !in_use && !recent {
            if c.model.take().is_some() {
                tracing::info!("local speech model released from memory");
            }
            c.reaper = false;
            return;
        }
    }
}

/// Blocking: reads the model from disk unless it is already in memory (1 to 2 seconds on the reference PC).
fn acquire(dir: &SpeechDir, id: &str) -> Result<Lease, ProviderError> {
    let mut c = lock(&CACHE);
    if let Some((loaded, m)) = &c.model {
        if loaded == id {
            return Ok(Lease(m.clone()));
        }
    }
    if !dir.ready(id) {
        return Err(not_installed());
    }
    // Free the previous model first, so two are not in memory at once (unless the other is still in use).
    c.model = None;
    let api = api(dir)?;
    let path = narrow_path(&dir.model(id))?;
    let t = Instant::now();
    // SAFETY: `path` is a live C string.
    let ptr = unsafe { (api.model_new)(path.as_ptr()) };
    if ptr.is_null() {
        return Err(err(
            ProviderErrorKind::Server,
            "The speech model could not be loaded. Remove it and download it again.",
        ));
    }
    tracing::info!("local speech model {id} loaded in {} ms", t.elapsed().as_millis());
    let m = Arc::new(Model { ptr, api });
    c.model = Some((id.to_string(), m.clone()));
    Ok(Lease(m))
}

struct Recognizer<'m> {
    ptr: Ptr,
    model: &'m Model,
}

impl<'m> Recognizer<'m> {
    fn new(model: &'m Model, words: bool) -> Result<Self, ProviderError> {
        // SAFETY: the model outlives the recogniser (borrowed).
        let ptr = unsafe { (model.api.rec_new)(model.ptr, RATE as c_float) };
        if ptr.is_null() {
            return Err(err(ProviderErrorKind::Server, "The speech engine could not start."));
        }
        if words {
            // SAFETY: valid recogniser.
            unsafe { (model.api.set_words)(ptr, 1) };
        }
        Ok(Recognizer { ptr, model })
    }

    /// Feeds PCM16 bytes. True when an utterance ended.
    fn accept(&mut self, pcm: &[u8]) -> Result<bool, ProviderError> {
        // SAFETY: the engine reads `len` bytes from a live buffer.
        match unsafe { (self.model.api.accept)(self.ptr, pcm.as_ptr() as *const c_char, pcm.len() as c_int) } {
            n if n < 0 => Err(err(ProviderErrorKind::Server, "The speech engine reported an error.")),
            n => Ok(n == 1),
        }
    }

    fn read(&self, f: unsafe extern "C" fn(Ptr) -> *const c_char) -> Value {
        // SAFETY: the engine returns a C string valid until its next call; it is copied here.
        let s = unsafe {
            let p = f(self.ptr);
            if p.is_null() {
                return Value::Null;
            }
            CStr::from_ptr(p).to_string_lossy().into_owned()
        };
        serde_json::from_str(&s).unwrap_or(Value::Null)
    }
    fn result(&self) -> Value {
        self.read(self.model.api.result)
    }
    fn partial(&self) -> String {
        self.read(self.model.api.partial)["partial"].as_str().unwrap_or("").to_string()
    }
    fn final_result(&self) -> Value {
        self.read(self.model.api.final_result)
    }
}

impl Drop for Recognizer<'_> {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from vosk_recognizer_new and is freed once.
        unsafe { (self.model.api.rec_free)(self.ptr) }
    }
}

fn result_text(v: &Value) -> String {
    v["text"].as_str().unwrap_or("").trim().to_string()
}

/// One segment per utterance, with the times the engine reported for its first and last word.
fn segment(v: &Value) -> Option<TimedSegment> {
    let text = result_text(v);
    let words = v["result"].as_array()?;
    let ms = |x: &Value| x.as_f64().map(|s| (s * 1000.0).round() as i64);
    Some(TimedSegment {
        start_ms: ms(&words.first()?["start"])?,
        end_ms: ms(&words.last()?["end"])?,
        text: (!text.is_empty()).then_some(text)?,
        speaker: None,
    })
}

/// A live recognition session. `run` blocks and belongs on its own thread.
pub struct LocalLive {
    pub dir: SpeechDir,
    pub model_id: String,
}

impl LocalLive {
    /// Sends `Ready` once the model is loaded, then partials and finals, and `Finished` after `AudioMsg::End`.
    /// Ends silently when the audio channel closes (cancel).
    pub fn run(self, mut audio: mpsc::Receiver<AudioMsg>, events: mpsc::UnboundedSender<LiveEvent>) {
        if let Err(e) = self.run_inner(&mut audio, &events) {
            let _ = events.send(LiveEvent::Error(e));
        }
    }

    fn run_inner(
        &self,
        audio: &mut mpsc::Receiver<AudioMsg>,
        events: &mpsc::UnboundedSender<LiveEvent>,
    ) -> Result<(), ProviderError> {
        let lease = acquire(&self.dir, &self.model_id)?;
        let mut rec = Recognizer::new(&lease.0, false)?;
        let _ = events.send(LiveEvent::Ready);
        let mut n = 0u32;
        let mut shown = String::new();
        let finish = |n: &mut u32, v: Value| {
            let text = result_text(&v);
            if !text.is_empty() {
                let _ = events.send(LiveEvent::Final { item_id: format!("l{n}"), text });
            }
            *n += 1;
        };
        while let Some(msg) = audio.blocking_recv() {
            match msg {
                AudioMsg::Pcm(bytes) => {
                    if rec.accept(&bytes)? {
                        finish(&mut n, rec.result());
                        shown.clear();
                    } else {
                        let p = rec.partial();
                        if !p.is_empty() && p != shown {
                            let _ = events.send(LiveEvent::Partial { item_id: format!("l{n}"), text: p.clone() });
                            shown = p;
                        }
                    }
                }
                AudioMsg::Commit => {}
                AudioMsg::End { .. } => {
                    finish(&mut n, rec.final_result());
                    let _ = events.send(LiveEvent::Finished);
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

/// Blocking: transcribes one mono 16 kHz PCM16 WAV part, with real utterance timestamps.
pub fn transcribe_wav(
    dir: &SpeechDir,
    id: &str,
    wav: &Path,
    cancelled: &dyn Fn() -> bool,
) -> AppResult<FileTranscription> {
    let lease = acquire(dir, id)?;
    let mut rec = Recognizer::new(&lease.0, true)?;
    let mut reader = hound::WavReader::open(wav).map_err(|e| AppError::Media(format!("Cannot read audio: {e}")))?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.bits_per_sample != 16 || spec.sample_rate != RATE {
        return Err(AppError::Media("internal: the local engine expects mono 16 kHz audio".into()));
    }
    let mut texts: Vec<String> = Vec::new();
    let mut segments = Vec::new();
    let mut take = |v: Value| {
        let t = result_text(&v);
        if !t.is_empty() {
            texts.push(t);
            segments.extend(segment(&v));
        }
    };
    let mut buf: Vec<u8> = Vec::with_capacity(RATE as usize);
    let mut samples = reader.samples::<i16>();
    loop {
        if cancelled() {
            return Err(AppError::Cancelled);
        }
        buf.clear();
        // Half a second at a time, so a cancel is seen quickly.
        for s in samples.by_ref().take(RATE as usize / 2) {
            buf.extend_from_slice(&s.map_err(|e| AppError::Media(format!("Corrupt audio data: {e}")))?.to_le_bytes());
        }
        if buf.is_empty() {
            break;
        }
        if rec.accept(&buf)? {
            take(rec.result());
        }
    }
    take(rec.final_result());
    if segments.len() != texts.len() {
        segments.clear();
    }
    let language = model(id).ok().map(|m| m.language_code.to_string());
    Ok(FileTranscription { text: texts.join(" "), segments, language, turns: vec![] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, data) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn unpack_strips_the_top_folder_and_refuses_escapes() {
        let d = tempfile::tempdir().unwrap();
        let z = d.path().join("a.zip");
        make_zip(&z, &[("top/am/final.mdl", b"m"), ("top/README", b"r")]);
        let out = d.path().join("out");
        unpack(&z, &out, None).unwrap();
        assert_eq!(std::fs::read(out.join("am/final.mdl")).unwrap(), b"m");
        let only = d.path().join("only");
        unpack(&z, &only, Some(&["README"])).unwrap();
        assert!(only.join("README").is_file() && !only.join("am").exists());

        let evil = d.path().join("evil.zip");
        make_zip(&evil, &[("top/../../escaped.txt", b"x")]);
        assert!(unpack(&evil, &d.path().join("e/e"), None).is_err());
        assert!(!d.path().join("escaped.txt").exists());
    }

    #[test]
    fn catalogue_is_pinned_and_nothing_is_installed_by_default() {
        let d = tempfile::tempdir().unwrap();
        let dir = SpeechDir(d.path().join("speech"));
        for m in MODELS {
            assert!(m.package.url.starts_with("https://alphacephei.com/vosk/models/"));
            assert!(m.package.url.ends_with(&format!("{}.zip", m.id)));
            assert_eq!(m.package.sha256.len(), 64);
            assert!(m.package.bytes < 170_000_000 && m.package.unpacked_bytes < 400_000_000, "only small models");
            assert_eq!(MODELS.iter().filter(|o| o.id == m.id || o.language == m.language).count(), 1);
            assert!(!dir.ready(m.id));
        }
        let s = status(&dir);
        assert!(!s.engine_installed && s.models.iter().all(|m| !m.installed));
        let e = acquire(&dir, MODELS[0].id).err().unwrap();
        assert_eq!(e.kind, ProviderErrorKind::ModelUnavailable);
        assert!(model("../../etc").is_err());
    }

    /// Serves `body` once over loopback HTTP.
    fn serve(body: &'static [u8]) -> &'static str {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m.zip", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0u8; 4096]);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(body);
        });
        Box::leak(url.into_boxed_str())
    }

    #[tokio::test]
    async fn a_download_is_kept_only_when_its_checksum_matches() {
        let d = tempfile::tempdir().unwrap();
        let to = d.path().join("m.zip");
        // SHA-256 of "abc" (FIPS 180-2 test vector).
        let good = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let pkg = |body, sha256| Package { url: serve(body), bytes: 3, sha256, unpacked_bytes: 3 };
        let c = CancellationToken::new();
        fetch(&pkg(b"abc", good), &to, &c, &|_| {}).await.unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"abc");
        for body in [&b"abd"[..], b"ab", b"abcd"] {
            assert!(fetch(&pkg(body, good), &to, &c, &|_| {}).await.is_err());
            assert!(!to.exists(), "a wrong file is deleted");
        }
        c.cancel();
        let r = fetch(&pkg(b"abc", good), &to, &c, &|_| {}).await;
        assert!(matches!(r, Err(AppError::Cancelled)));
        assert!(!to.exists());
    }

    #[test]
    fn segments_use_the_engine_times() {
        let v: Value = serde_json::from_str(
            r#"{"result":[{"word":"good","start":0.51,"end":0.9},{"word":"day","start":0.9,"end":1.2}],"text":"good day"}"#,
        )
        .unwrap();
        let s = segment(&v).unwrap();
        assert_eq!((s.start_ms, s.end_ms, s.text.as_str()), (510, 1200, "good day"));
        assert!(segment(&serde_json::json!({ "text": "" })).is_none());
    }

    /// Loads every language model in the real engine and runs a short clip through it. The clip is English, so the
    /// words mean nothing for other languages; this proves that the pinned archives work with the pinned engine.
    /// VOISCRPTION_SPEECH_TEST as below; VOISCRPTION_SPEECH_MODELS is a folder with `<model id>.zip` files.
    #[test]
    #[ignore = "needs the real engine and all model archives"]
    fn every_language_model_loads_and_runs() {
        let src = PathBuf::from(std::env::var("VOISCRPTION_SPEECH_TEST").expect("VOISCRPTION_SPEECH_TEST"));
        let zips = PathBuf::from(std::env::var("VOISCRPTION_SPEECH_MODELS").expect("VOISCRPTION_SPEECH_MODELS"));
        let d = tempfile::tempdir().unwrap().keep();
        let dir = SpeechDir(d.join("speech"));
        unpack(&src.join("engine.zip"), &dir.engine(), Some(ENGINE_FILES)).unwrap();
        let mut failed = Vec::new();
        for m in MODELS.iter().filter(|m| zips.join(format!("{}.zip", m.id)).is_file()) {
            let zip = zips.join(format!("{}.zip", m.id));
            let hash: String =
                Sha256::digest(std::fs::read(&zip).unwrap()).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hash, m.package.sha256);
            unpack(&zip, &dir.model(m.id), None).unwrap();
            let ready = dir.ready(m.id);
            let t = Instant::now();
            let r = transcribe_wav(&dir, m.id, &src.join("tts.wav"), &|| false);
            println!(
                "{} ready={ready} {:?} {}",
                m.id,
                t.elapsed(),
                r.as_ref().map_or_else(|e| e.to_string(), |f| f.text.chars().take(40).collect())
            );
            if !ready || r.is_err() {
                failed.push(m.id);
            }
            if let Err(e) = remove(&dir, m.id) {
                println!("  remove: {e}");
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
    }

    /// Real engine and model, offline. Set VOISCRPTION_SPEECH_TEST to a folder holding `engine.zip`, `model.zip`
    /// (the pinned archives), `tts.wav` (mono 16 kHz speech) and optionally VOISCRPTION_SPEECH_MODEL.
    #[test]
    #[ignore = "needs the real engine and model archives"]
    fn real_engine_transcribes_live_and_from_a_file() {
        let src = PathBuf::from(std::env::var("VOISCRPTION_SPEECH_TEST").expect("VOISCRPTION_SPEECH_TEST"));
        let id = std::env::var("VOISCRPTION_SPEECH_MODEL").unwrap_or_else(|_| MODELS[1].id.into());
        let d = tempfile::tempdir().unwrap();
        let dir = SpeechDir(d.path().join("speech"));
        for (zip, pkg, to, only) in [
            ("engine.zip", &ENGINE, dir.engine(), Some(ENGINE_FILES)),
            ("model.zip", &model(&id).unwrap().package, dir.model(&id), None),
        ] {
            let bytes = std::fs::read(src.join(zip)).unwrap();
            let hash: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hash, pkg.sha256);
            unpack(&src.join(zip), &to, only).unwrap();
        }
        assert!(dir.ready(&id));

        let wav = src.join("tts.wav");
        let secs = {
            let r = hound::WavReader::open(&wav).unwrap();
            r.duration() as f64 / f64::from(RATE)
        };
        let t = Instant::now();
        let f = transcribe_wav(&dir, &id, &wav, &|| false).unwrap();
        println!("FILE load+decode {:?} for {secs:.1} s, {} segments\n{}", t.elapsed(), f.segments.len(), f.text);
        assert!(!f.text.is_empty() && !f.segments.is_empty());
        assert!(f.segments.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));

        let (tx, rx) = mpsc::channel(10_000);
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        let samples: Vec<u8> = hound::WavReader::open(&wav)
            .unwrap()
            .into_samples::<i16>()
            .flat_map(|s| s.unwrap().to_le_bytes())
            .collect();
        for c in samples.chunks(3200) {
            tx.try_send(AudioMsg::Pcm(c.to_vec())).unwrap();
        }
        tx.try_send(AudioMsg::End { pending_speech: true }).unwrap();
        let t = Instant::now();
        LocalLive { dir: dir.clone(), model_id: id.clone() }.run(rx, ev_tx);
        let decode = t.elapsed();
        let (mut finals, mut partials, mut ready, mut finished) = (Vec::new(), 0, false, false);
        while let Ok(e) = ev_rx.try_recv() {
            match e {
                LiveEvent::Ready => ready = true,
                LiveEvent::Partial { .. } => partials += 1,
                LiveEvent::Final { text, .. } => finals.push(text),
                LiveEvent::Finished => finished = true,
                other => panic!("{other:?}"),
            }
        }
        println!(
            "LIVE decode {decode:?}, RTF {:.3}, {partials} partials\n{}",
            decode.as_secs_f64() / secs,
            finals.join(" | ")
        );
        assert!(ready && finished && partials > 0);
        // The two paths cut the audio differently, so a word may differ. Only meaningful when the clip's language fits.
        if id.contains("-en-") {
            let file: Vec<&str> = f.text.split(' ').collect();
            let live = finals.join(" ");
            let same = live.split(' ').zip(&file).filter(|(a, b)| a == *b).count();
            assert!(same * 10 >= file.len() * 9, "live and file recognition agree: {same} of {} words", file.len());
        }

        assert!(transcribe_wav(&dir, &id, &wav, &|| true).is_err(), "a cancelled file stops");
        remove(&dir, &id).unwrap();
        assert!(!dir.model_installed(&id));
        // The DLL stays loaded until the process ends, so the temp folder itself cannot be deleted here.
        let _ = d.keep();
    }
}
