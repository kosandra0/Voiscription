//! The Android side of Voiscription that only Kotlin can do: the floating button over other apps, and typing into
//! them through the Voiscription voice keyboard. Rust calls the Kotlin `Phone` object through JNI; the button calls back
//! into `Java_com_voiscrption_app_Native_*` below. On other platforms the commands report "not available".

use serde::Serialize;
use tauri::AppHandle;

use crate::error::{AppError, AppResult};

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhoneStatus {
    /// This is the Android app.
    pub android: bool,
    /// "Display over other apps" is allowed.
    pub overlay: bool,
    /// The Voiscription voice keyboard is turned on in Android's keyboard settings.
    pub keyboard: bool,
    /// The floating button is on the screen.
    pub bubble: bool,
    /// The Voiscription keyboard is the keyboard in use, so dictated text is written into other apps.
    pub chosen: bool,
    /// The dot stays when the app is removed from Recent apps.
    pub keep: bool,
    /// A tap on the dot copies the words instead of writing them into the text box.
    pub copies: bool,
    /// This APK has the direct-typing service (the one on the website does not).
    pub direct: bool,
    /// Direct typing is turned on in Android's accessibility settings.
    pub typing: bool,
    pub microphone: bool,
    pub notifications: bool,
    /// Battery saving does not hold Voiscription back.
    pub battery: bool,
}

#[tauri::command]
pub async fn phone_status() -> AppResult<PhoneStatus> {
    imp::status()
}

/// Opens Android's own page for one setting: "overlay", "app" (Voiscription's app info), "keyboard" (keyboard settings), "pick" (the keyboard list),
/// "battery", "autostart", "typing" (accessibility), "microphone" or "notifications" (asks, or opens the page).
#[tauri::command]
pub async fn phone_open_setting(which: String) -> AppResult<()> {
    const PAGES: [&str; 9] =
        ["overlay", "app", "keyboard", "pick", "battery", "autostart", "typing", "microphone", "notifications"];
    if !PAGES.contains(&which.as_str()) {
        return Err(AppError::Validation("unknown setting".into()));
    }
    imp::open(&which)
}

/// How the floating dot looks. Kept by Android, on this phone only.
#[derive(Serialize, serde::Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DotLook {
    /// Diameter of the dot at rest, in dp (10–36).
    pub size: i32,
    /// 0.2 (barely visible) to 1 (solid).
    pub opacity: f32,
    /// "glass", "ring" or "mic".
    pub style: String,
}

/// The areas beside the page (behind the clock, the camera and the navigation bar) get the theme's background.
#[tauri::command]
pub async fn phone_set_bars(colour: String, light: bool) -> AppResult<()> {
    imp::set_bars(parse_colour(&colour)?, light)
}

/// "#rrggbb" as Android's colour number.
fn parse_colour(s: &str) -> AppResult<i32> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return Err(AppError::Validation("colour".into()));
    }
    let v = u32::from_str_radix(hex, 16).map_err(|_| AppError::Validation("colour".into()))?;
    Ok((0xFF00_0000u32 | v) as i32)
}

#[tauri::command]
pub async fn phone_dot_look() -> AppResult<DotLook> {
    imp::look()
}

/// Sets the look; `accent` and `accent2` are the theme colours as "#rrggbb".
#[tauri::command]
pub async fn phone_set_dot_look(look: DotLook, accent: String, accent2: String) -> AppResult<()> {
    let style =
        if matches!(look.style.as_str(), "glass" | "ring" | "mic") { look.style.clone() } else { "glass".into() };
    let look = DotLook { size: look.size.clamp(10, 36), opacity: look.opacity.clamp(0.2, 1.0), style };
    imp::set_look(&look, parse_colour(&accent)?, parse_colour(&accent2)?)
}

/// Whether the dot stays after Voiscription is removed from Recent apps.
#[tauri::command]
pub async fn phone_set_keep_dot(on: bool) -> AppResult<PhoneStatus> {
    imp::set_keep(on)?;
    imp::status()
}

/// Whether the dot copies the words (`on`) or writes them into the text box.
#[tauri::command]
pub async fn phone_set_dot_copies(on: bool) -> AppResult<PhoneStatus> {
    imp::set_copies(on)?;
    imp::status()
}

/// The user chose that the dot copies.
pub fn copies_by_choice() -> bool {
    imp::status().is_ok_and(|s| s.copies)
}

/// This is the direct-typing APK.
pub fn types_directly() -> bool {
    imp::status().is_ok_and(|s| s.direct)
}

/// True while the dot is on the screen and should outlive the app's window: then closing the window (removing
/// Voiscription from Recent apps) must not end the app, or the dot would have nothing to talk to.
pub fn keep_running() -> bool {
    imp::status().map(|s| s.bubble && s.keep).unwrap_or(false)
}

#[tauri::command]
pub async fn phone_set_bubble(on: bool) -> AppResult<PhoneStatus> {
    imp::bubble(on)?;
    imp::status()
}

/// While one of these exists, Android does not pause the app behind the browser. Does nothing on a PC.
pub struct StayAwake;

static AWAKE: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

impl StayAwake {
    pub fn start() -> StayAwake {
        let mut n = AWAKE.lock().unwrap_or_else(|e| e.into_inner());
        *n += 1;
        imp::awake(true);
        StayAwake
    }
}

impl Drop for StayAwake {
    fn drop(&mut self) {
        let mut n = AWAKE.lock().unwrap_or_else(|e| e.into_inner());
        *n = n.saturating_sub(1);
        // A second sign-in may have started before the first one was given up.
        if *n == 0 {
            imp::awake(false);
        }
    }
}

/// Remembers the app, so that the floating button can start and stop voice typing.
pub fn init(app: &AppHandle) {
    imp::init(app);
}

/// Tells the floating button what voice typing is doing ("listening", "idle", ...).
pub fn dictation_state(state: &str) {
    imp::dictation_state(state);
}

/// Tells the floating dot how loud the microphone is (root mean square, 0 to 1), so its waves follow the voice.
pub fn dictation_level(rms: f32) {
    imp::dictation_level(rms);
}

/// A short message shown over any app (warnings the user must see while Voiscription is not on the screen).
pub fn toast(text: &str) {
    imp::toast(text);
}

#[cfg(not(target_os = "android"))]
pub(crate) mod imp {
    use super::PhoneStatus;
    use crate::error::AppResult;
    use tauri::AppHandle;

    pub fn status() -> AppResult<PhoneStatus> {
        Ok(PhoneStatus::default())
    }
    pub fn open(_which: &str) -> AppResult<()> {
        Ok(())
    }
    pub fn bubble(_on: bool) -> AppResult<()> {
        Ok(())
    }
    pub fn set_keep(_on: bool) -> AppResult<()> {
        Ok(())
    }
    pub fn set_copies(_on: bool) -> AppResult<()> {
        Ok(())
    }
    pub fn look() -> AppResult<super::DotLook> {
        Ok(super::DotLook { size: 18, opacity: 0.55, style: "glass".into() })
    }
    #[allow(dead_code)]
    pub fn decode(_source: &str, _target: &str) -> i32 {
        2
    }
    pub fn notify_update(_version: &str, _url: &str) {}
    #[allow(dead_code)]
    pub fn import_uri(_link: &str) -> Option<String> {
        None
    }
    #[allow(dead_code)]
    pub fn write_uri(_source: &str, _link: &str) -> bool {
        false
    }
    pub fn set_look(_l: &super::DotLook, _a: i32, _b: i32) -> AppResult<()> {
        Ok(())
    }
    pub fn set_bars(_colour: i32, _light: bool) -> AppResult<()> {
        Ok(())
    }
    pub fn awake(_on: bool) {}
    pub fn init(_app: &AppHandle) {}
    pub fn dictation_state(_state: &str) {}
    pub fn dictation_level(_rms: f32) {}
    pub fn toast(_text: &str) {}
}

#[cfg(target_os = "android")]
pub(crate) mod imp {
    use std::sync::OnceLock;

    use jni::objects::{JClass, JObject, JString, JValue};
    use jni::JNIEnv;
    use tauri::AppHandle;

    use super::PhoneStatus;
    use crate::error::{AppError, AppResult};

    const CLASS: &str = "com.voiscrption.app.Phone";
    static APP: OnceLock<AppHandle> = OnceLock::new();

    fn failed() -> AppError {
        AppError::Insertion("Android did not answer".into())
    }

    /// Runs `f` with the app context and the Kotlin `Phone` class, loaded through the app's own class loader (this
    /// thread may not have been started by Java). A Java exception becomes an error, never a crash.
    pub(crate) fn with_phone<T>(
        f: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> jni::errors::Result<T>,
    ) -> AppResult<T> {
        let ctx = ndk_context::android_context();
        // SAFETY: the pointers come from the Android runtime and stay valid while the app runs.
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.map_err(|_| failed())?;
        let mut env = vm.attach_current_thread().map_err(|_| failed())?;
        // SAFETY: a global reference to the app context, kept by the runtime; not deleted here.
        let context = std::mem::ManuallyDrop::new(unsafe { JObject::from_raw(ctx.context().cast()) });
        let result = (|| {
            let loader = env.call_method(&*context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?.l()?;
            let name = env.new_string(CLASS)?;
            let class = env
                .call_method(&loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", &[JValue::Object(&name)])?
                .l()?;
            f(&mut env, &context, &JClass::from(class))
        })();
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        result.map_err(|_| failed())
    }

    fn string(env: &mut JNIEnv, v: JObject) -> jni::errors::Result<Option<String>> {
        if v.is_null() {
            return Ok(None);
        }
        Ok(Some(env.get_string(&JString::from(v))?.into()))
    }

    pub fn status() -> AppResult<PhoneStatus> {
        let bits = with_phone(|env, ctx, class| {
            env.call_static_method(class, "status", "(Landroid/content/Context;)I", &[JValue::Object(ctx)])?.i()
        })?;
        Ok(PhoneStatus {
            android: true,
            overlay: bits & 1 != 0,
            keyboard: bits & 2 != 0,
            bubble: bits & 4 != 0,
            keep: bits & 8 != 0,
            chosen: bits & 16 != 0,
            copies: bits & 32 != 0,
            direct: bits & 64 != 0,
            typing: bits & 128 != 0,
            microphone: bits & 256 != 0,
            notifications: bits & 512 != 0,
            battery: bits & 1024 != 0,
        })
    }

    pub fn set_keep(on: bool) -> AppResult<()> {
        with_phone(|env, ctx, class| {
            env.call_static_method(
                class,
                "setKeepDot",
                "(Landroid/content/Context;Z)V",
                &[JValue::Object(ctx), JValue::Bool(on.into())],
            )?;
            Ok(())
        })
    }

    pub fn set_copies(on: bool) -> AppResult<()> {
        with_phone(|env, ctx, class| {
            env.call_static_method(
                class,
                "setDotCopies",
                "(Landroid/content/Context;Z)V",
                &[JValue::Object(ctx), JValue::Bool(on.into())],
            )?;
            Ok(())
        })
    }

    pub fn open(which: &str) -> AppResult<()> {
        with_phone(|env, ctx, class| {
            let w = env.new_string(which)?;
            env.call_static_method(
                class,
                "open",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[JValue::Object(ctx), JValue::Object(&w)],
            )?;
            Ok(())
        })
    }

    pub fn bubble(on: bool) -> AppResult<()> {
        let ok = with_phone(|env, ctx, class| {
            env.call_static_method(
                class,
                "bubble",
                "(Landroid/content/Context;Z)Z",
                &[JValue::Object(ctx), JValue::Bool(on.into())],
            )?
            .z()
        })?;
        if !ok {
            return Err(AppError::Validation(
                "Allow the microphone and \"Display over other apps\" for Voiscription first.".into(),
            ));
        }
        Ok(())
    }

    pub fn init(app: &AppHandle) {
        let _ = APP.set(app.clone());
        if crate::cloud::auth::app_link::unread() {
            finish_sign_in();
        }
    }

    fn finish_sign_in() {
        let Some(app) = APP.get().cloned() else { return };
        tauri::async_runtime::spawn(async move { crate::cloud::service::finish_app_link(&app).await });
    }

    pub fn awake(on: bool) {
        let _ = with_phone(|env, ctx, class| {
            env.call_static_method(
                class,
                "awake",
                "(Landroid/content/Context;Z)V",
                &[JValue::Object(ctx), JValue::Bool(on.into())],
            )?;
            Ok(())
        });
    }

    pub fn set_bars(colour: i32, light: bool) -> AppResult<()> {
        with_phone(|env, ctx, class| {
            env.call_static_method(
                class,
                "bars",
                "(Landroid/content/Context;IZ)V",
                &[JValue::Object(ctx), JValue::Int(colour), JValue::Bool(light.into())],
            )?;
            Ok(())
        })
    }

    pub fn look() -> AppResult<super::DotLook> {
        let s = with_phone(|env, ctx, class| {
            let v = env
                .call_static_method(
                    class,
                    "look",
                    "(Landroid/content/Context;)Ljava/lang/String;",
                    &[JValue::Object(ctx)],
                )?
                .l()?;
            string(env, v)
        })?
        .unwrap_or_default();
        let mut parts = s.split('|');
        Ok(super::DotLook {
            size: parts.next().and_then(|v| v.parse().ok()).unwrap_or(18),
            opacity: parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.55),
            style: parts.next().unwrap_or("glass").to_string(),
        })
    }

    /// A content:// link from the file window, copied into the cache: its path.
    pub fn import_uri(link: &str) -> Option<String> {
        with_phone(|env, ctx, class| {
            let l = env.new_string(link)?;
            let v = env
                .call_static_method(
                    class,
                    "importUri",
                    "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(ctx), JValue::Object(&l)],
                )?
                .l()?;
            string(env, v)
        })
        .ok()
        .flatten()
        .filter(|p| !p.is_empty())
    }

    /// Writes `source` into the document behind a content:// link from the save window.
    pub fn write_uri(source: &str, link: &str) -> bool {
        with_phone(|env, ctx, class| {
            let (s, l) = (env.new_string(source)?, env.new_string(link)?);
            Ok(env
                .call_static_method(
                    class,
                    "writeUri",
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Z",
                    &[JValue::Object(ctx), JValue::Object(&s), JValue::Object(&l)],
                )?
                .z()?)
        })
        .unwrap_or(false)
    }

    /// Shows the "new version" notification once per version while the app runs.
    pub fn notify_update(version: &str, url: &str) {
        static SHOWN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        if *shown == version {
            return;
        }
        let done = with_phone(|env, ctx, class| {
            let (v, u) = (env.new_string(version)?, env.new_string(url)?);
            env.call_static_method(
                class,
                "notifyUpdate",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(ctx), JValue::Object(&v), JValue::Object(&u)],
            )?;
            Ok(())
        });
        if done.is_ok() {
            *shown = version.to_string();
        }
    }

    /** Audio or video file into a WAV with Android's decoders: 0 done, 1 no sound, 2 cannot read, 3 stopped. */
    pub fn decode(source: &str, target: &str) -> i32 {
        with_phone(|env, ctx, class| {
            let (s, t) = (env.new_string(source)?, env.new_string(target)?);
            Ok(env
                .call_static_method(
                    class,
                    "decode",
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)I",
                    &[JValue::Object(ctx), JValue::Object(&s), JValue::Object(&t)],
                )?
                .i()?)
        })
        .unwrap_or(2)
    }

    pub fn set_look(l: &super::DotLook, accent: i32, accent2: i32) -> AppResult<()> {
        with_phone(|env, ctx, class| {
            let style = env.new_string(&l.style)?;
            env.call_static_method(
                class,
                "style",
                "(Landroid/content/Context;IFLjava/lang/String;II)V",
                &[
                    JValue::Object(ctx),
                    JValue::Int(l.size),
                    JValue::Float(l.opacity),
                    JValue::Object(&style),
                    JValue::Int(accent),
                    JValue::Int(accent2),
                ],
            )?;
            Ok(())
        })
    }

    pub fn dictation_state(state: &str) {
        let _ = with_phone(|env, _ctx, class| {
            let s = env.new_string(state)?;
            env.call_static_method(class, "dictation", "(Ljava/lang/String;)V", &[JValue::Object(&s)])?;
            Ok(())
        });
    }

    pub fn dictation_level(rms: f32) {
        let _ = with_phone(|env, _ctx, class| {
            env.call_static_method(class, "level", "(F)V", &[JValue::Float(rms)])?;
            Ok(())
        });
    }

    pub fn toast(text: &str) {
        let _ = with_phone(|env, ctx, class| {
            let t = env.new_string(text)?;
            env.call_static_method(
                class,
                "toast",
                "(Landroid/content/Context;Ljava/lang/String;)V",
                &[JValue::Object(ctx), JValue::Object(&t)],
            )?;
            Ok(())
        });
    }

    /// Package of the app whose text box the Voiscription keyboard is writing into.
    pub fn focused_app() -> Option<String> {
        with_phone(|env, _ctx, class| {
            let v = env.call_static_method(class, "focusedApp", "()Ljava/lang/String;", &[])?.l()?;
            string(env, v)
        })
        .ok()
        .flatten()
    }

    /// Writes `text` into the focused text box of `package`. 0 written, 1 no text box, 2 password, 3 another app.
    pub fn insert(package: &str, text: &str, drop_stop: bool) -> AppResult<i32> {
        with_phone(|env, ctx, class| {
            let (p, t) = (env.new_string(package)?, env.new_string(text)?);
            env.call_static_method(
                class,
                "insert",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Z)I",
                &[JValue::Object(ctx), JValue::Object(&p), JValue::Object(&t), JValue::Bool(drop_stop.into())],
            )?
            .i()
        })
    }

    /// The browser came back from a sign-in.
    #[no_mangle]
    pub extern "system" fn Java_com_voiscrption_app_Native_link(mut env: JNIEnv, _class: JClass, link: JString) {
        let Ok(link) = env.get_string(&link).map(String::from) else { return };
        if crate::cloud::auth::app_link::arrived(link) {
            finish_sign_in();
        }
    }

    /// The floating button was tapped: start or stop voice typing.
    #[no_mangle]
    pub extern "system" fn Java_com_voiscrption_app_Native_toggle(_env: JNIEnv, _class: JClass) {
        let Some(app) = APP.get().cloned() else { return };
        tauri::async_runtime::spawn(async move {
            if let Err(e) = crate::transcription::live::toggle(&app, "bubble").await {
                tracing::info!("floating button: {e}");
            }
        });
    }
}
