//! Secret storage. API keys are kept in Windows Credential Manager (DPAPI-protected,
//! per-user). They are never written to SQLite, JSON, logs, events or returned to the UI.

use serde::Serialize;

use crate::error::{AppError, AppResult};

pub const TARGET_PREFIX: &str = "Voiscrption/api-key/";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SecretProvider {
    Openai,
    Gemini,
    Anthropic,
    Qwen,
    Groq,
    Openrouter,
    Huggingface,
    Cloudflare,
    /// Not a key: the sign-in with a ChatGPT account (see transcription/chatgpt.rs).
    Chatgpt,
}

impl SecretProvider {
    pub fn parse(s: &str) -> AppResult<Self> {
        match s {
            "openai" => Ok(Self::Openai),
            "gemini" => Ok(Self::Gemini),
            "anthropic" => Ok(Self::Anthropic),
            "qwen" => Ok(Self::Qwen),
            "groq" => Ok(Self::Groq),
            "openrouter" => Ok(Self::Openrouter),
            "huggingface" => Ok(Self::Huggingface),
            "cloudflare" => Ok(Self::Cloudflare),
            "chatgpt" => Ok(Self::Chatgpt),
            _ => Err(AppError::Validation(format!("Unknown provider '{s}'"))),
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Openai => "openai",
            Self::Gemini => "gemini",
            Self::Anthropic => "anthropic",
            Self::Qwen => "qwen",
            Self::Groq => "groq",
            Self::Openrouter => "openrouter",
            Self::Huggingface => "huggingface",
            Self::Cloudflare => "cloudflare",
            Self::Chatgpt => "chatgpt",
        }
    }
    pub fn all() -> [SecretProvider; 9] {
        [
            Self::Openai,
            Self::Gemini,
            Self::Anthropic,
            Self::Qwen,
            Self::Groq,
            Self::Openrouter,
            Self::Huggingface,
            Self::Cloudflare,
            Self::Chatgpt,
        ]
    }
}

/// Basic shape check before storing. Does not prove the key works (use the connection test).
pub fn validate_key_shape(key: &str) -> AppResult<String> {
    let k = key.trim();
    if k.len() < 16 || k.len() > 512 {
        return Err(AppError::Validation("That does not look like an API key (unexpected length).".into()));
    }
    if k.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::Validation("API keys cannot contain spaces or line breaks.".into()));
    }
    Ok(k.to_string())
}

pub fn store_key(provider: SecretProvider, key: &str) -> AppResult<()> {
    if provider == SecretProvider::Chatgpt {
        return Err(AppError::Validation("ChatGPT uses a sign-in, not a key.".into()));
    }
    let key = validate_key_shape(key)?;
    imp::write(&target(provider.as_str()), &key)
}

pub fn read_key(provider: SecretProvider) -> AppResult<Option<String>> {
    if provider == SecretProvider::Chatgpt {
        // The requests get their token themselves; callers only need to know that there is a sign-in.
        return Ok(crate::transcription::chatgpt::signed_in().then(String::new));
    }
    imp::read(&target(provider.as_str()))
}

pub fn delete_key(provider: SecretProvider) -> AppResult<()> {
    imp::delete(&target(provider.as_str()))
}

pub fn has_key(provider: SecretProvider) -> bool {
    matches!(read_key(provider), Ok(Some(_)))
}

/// Windows takes up to 2,560 bytes per entry; a sign-in can be longer.
const PIECE: usize = 2400;

fn piece(name: &str, i: usize) -> String {
    format!("Voiscrption/sign-in/{name}/{i}")
}

/// Stores a secret of any length in as many entries as it needs.
pub fn store_long(name: &str, secret: &str) -> AppResult<()> {
    if !secret.is_ascii() {
        return Err(AppError::Credential("unexpected characters in the sign-in".into()));
    }
    let mut n = 0;
    for part in secret.as_bytes().chunks(PIECE) {
        imp::write(&piece(name, n), std::str::from_utf8(part).unwrap_or_default())?;
        n += 1;
    }
    while imp::read(&piece(name, n))?.is_some() {
        imp::delete(&piece(name, n))?;
        n += 1;
    }
    Ok(())
}

pub fn read_long(name: &str) -> AppResult<Option<String>> {
    let mut all = String::new();
    let mut n = 0;
    while let Some(part) = imp::read(&piece(name, n))? {
        all.push_str(&part);
        n += 1;
    }
    Ok((n > 0).then_some(all))
}

pub fn require_key(provider: SecretProvider) -> AppResult<String> {
    read_key(provider)?.ok_or_else(|| {
        AppError::Provider(crate::transcription::types::ProviderError::not_configured(provider.as_str()))
    })
}

fn target(name: &str) -> String {
    format!("{TARGET_PREFIX}{name}")
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    use crate::error::{AppError, AppResult};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn write(target: &str, secret: &str) -> AppResult<()> {
        let target_w = wide(target);
        let user_w = wide("Voiscrption");
        let blob = secret.as_bytes();
        // SAFETY: all pointers reference live buffers for the duration of the call.
        unsafe {
            let mut cred: CREDENTIALW = std::mem::zeroed();
            cred.Type = CRED_TYPE_GENERIC;
            cred.TargetName = target_w.as_ptr() as *mut u16;
            cred.UserName = user_w.as_ptr() as *mut u16;
            cred.CredentialBlobSize = blob.len() as u32;
            cred.CredentialBlob = blob.as_ptr() as *mut u8;
            cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
            if CredWriteW(&cred, 0) == 0 {
                return Err(AppError::Credential(format!("could not save the key (Windows error {})", GetLastError())));
            }
        }
        Ok(())
    }

    pub fn read(target: &str) -> AppResult<Option<String>> {
        let target_w = wide(target);
        // SAFETY: CredReadW allocates `pcred`; it is released with CredFree on every path.
        unsafe {
            let mut pcred: *mut CREDENTIALW = std::ptr::null_mut();
            if CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pcred) == 0 {
                let err = GetLastError();
                if err == ERROR_NOT_FOUND {
                    return Ok(None);
                }
                return Err(AppError::Credential(format!("could not read the key (Windows error {err})")));
            }
            let cred = &*pcred;
            let bytes = std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize).to_vec();
            CredFree(pcred as *const core::ffi::c_void);
            String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| AppError::Credential("stored key is not valid text; please re-enter it".into()))
        }
    }

    pub fn delete(target: &str) -> AppResult<()> {
        let target_w = wide(target);
        // SAFETY: valid null-terminated UTF-16 target name.
        unsafe {
            if CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) == 0 {
                let err = GetLastError();
                if err != ERROR_NOT_FOUND {
                    return Err(AppError::Credential(format!("could not remove the key (Windows error {err})")));
                }
            }
        }
        Ok(())
    }
}

/// Android: the Kotlin `SecretStore` encrypts with a key in the Android Keystore (see gen/android). Rust reaches it
/// through JNI; the app's own class loader is used, because this thread was not started by Java.
#[cfg(target_os = "android")]
mod imp {
    use jni::objects::{JObject, JString, JValue};
    use jni::JNIEnv;

    use crate::error::{AppError, AppResult};

    const CLASS: &str = "com.voiscrption.app.SecretStore";

    fn failed() -> AppError {
        AppError::Credential("the Android key store did not answer".into())
    }

    /// Runs `f` with the app's context and the SecretStore class. A Java exception becomes an error, never a crash.
    fn with_store<T>(f: impl FnOnce(&mut JNIEnv, &JObject, &JObject) -> jni::errors::Result<T>) -> AppResult<T> {
        let ctx = ndk_context::android_context();
        // SAFETY: the pointers come from the Android runtime and stay valid while the app runs.
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.map_err(|_| failed())?;
        let mut env = vm.attach_current_thread().map_err(|_| failed())?;
        // SAFETY: a global reference to the app context, kept by the runtime.
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };
        let result = (|| {
            let loader = env.call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let name = env.new_string(CLASS)?;
            let class = env
                .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
                .l()?;
            f(&mut env, &context, &class)
        })();
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        std::mem::forget(context);
        result.map_err(|_| failed())
    }

    pub fn write(target: &str, secret: &str) -> AppResult<()> {
        with_store(|env, ctx, class| {
            let (t, s) = (env.new_string(target)?, env.new_string(secret)?);
            env.call_static_method(
                <&jni::objects::JClass>::from(class),
                "write",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(ctx), JValue::Object(&t), JValue::Object(&s)],
            )?;
            Ok(())
        })
    }

    pub fn read(target: &str) -> AppResult<Option<String>> {
        with_store(|env, ctx, class| {
            let t = env.new_string(target)?;
            let v = env
                .call_static_method(
                    <&jni::objects::JClass>::from(class),
                    "read",
                    "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(ctx), JValue::Object(&t)],
                )?
                .l()?;
            if v.is_null() {
                return Ok(None);
            }
            Ok(Some(env.get_string(&JString::from(v))?.into()))
        })
    }

    pub fn delete(target: &str) -> AppResult<()> {
        with_store(|env, ctx, class| {
            let t = env.new_string(target)?;
            env.call_static_method(
                <&jni::objects::JClass>::from(class),
                "delete",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[JValue::Object(ctx), JValue::Object(&t)],
            )?;
            Ok(())
        })
    }
}

#[cfg(not(any(windows, target_os = "android")))]
mod imp {
    use crate::error::{AppError, AppResult};
    pub fn write(_t: &str, _s: &str) -> AppResult<()> {
        Err(AppError::Credential("secure storage is only implemented on Windows".into()))
    }
    pub fn read(_t: &str) -> AppResult<Option<String>> {
        Ok(None)
    }
    pub fn delete(_t: &str) -> AppResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_shape_validation() {
        assert!(validate_key_shape("short").is_err());
        assert!(validate_key_shape("sk-abc def ghi jkl mno pqr").is_err());
        assert_eq!(validate_key_shape("  sk-0123456789abcdefXYZ  ").unwrap(), "sk-0123456789abcdefXYZ");
    }

    #[cfg(windows)]
    #[test]
    fn long_secrets_are_split() {
        let name = format!("test-{}", uuid::Uuid::new_v4());
        assert_eq!(read_long(&name).unwrap(), None);
        let long: String = ('a'..='z').cycle().take(6000).collect();
        store_long(&name, &long).unwrap();
        assert_eq!(read_long(&name).unwrap(), Some(long));
        store_long(&name, "short").unwrap();
        assert_eq!(read_long(&name).unwrap().as_deref(), Some("short"));
        store_long(&name, "").unwrap();
        assert_eq!(read_long(&name).unwrap(), None);
    }

    /// Round-trips a dummy value through the real Windows Credential Manager under a unique
    /// test target, then deletes it.
    #[cfg(windows)]
    #[test]
    fn credential_manager_roundtrip() {
        let t = format!("Voiscrption/test/{}", uuid::Uuid::new_v4());
        assert_eq!(imp::read(&t).unwrap(), None);
        imp::write(&t, "dummy-value-not-a-real-key-123").unwrap();
        assert_eq!(imp::read(&t).unwrap().as_deref(), Some("dummy-value-not-a-real-key-123"));
        imp::write(&t, "replaced-dummy-value-456789").unwrap();
        assert_eq!(imp::read(&t).unwrap().as_deref(), Some("replaced-dummy-value-456789"));
        imp::delete(&t).unwrap();
        assert_eq!(imp::read(&t).unwrap(), None);
        imp::delete(&t).unwrap();
    }
}
