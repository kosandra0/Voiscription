//! What the app does with the account: keeping the session fresh, syncing in the background, connecting another
//! account, and reminding about new versions.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use super::auth::{self, Identity, Session, User};
use super::sync::{self, Me, Summary};
use super::update::{self, Release};
use super::{local, Api};
use crate::error::{AppError, AppResult};
use crate::events::{self, emit, notice};
use crate::state::AppState;
use crate::storage::settings;

const STATE_KEY: &str = "cloud_state";
const PROFILE_KEY: &str = "cloud_profile";
const NOTIFIED_KEY: &str = "update_notified";
const SNOOZE_KEY: &str = "update_snoozed";
/// How often the queue is looked at, how often the account is asked for changes made on another PC, and the shortest
/// pause between two rounds that only send what changed here (1.9.3: was 20 s / 120 s, which made a new name, picture or
/// statistics take up to about five minutes to reach another PC or the website).
const TICK: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(30);
const CHANGE_GAP: Duration = Duration::from_secs(8);
/// After a failed round the next one waits 30 s, then 60 s ... at most 5 minutes, so an expired sign-in is not hammered.
const FAILURE_BASE: Duration = Duration::from_secs(30);
const FAILURE_MAX: Duration = Duration::from_secs(5 * 60);
const UPDATE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const SNOOZE_HOURS: i64 = 24;

fn cloud_error(message: impl Into<String>) -> AppError {
    AppError::Cloud(message.into())
}

pub struct CloudState {
    pub api: Api,
    /// The Windows Credential Manager entry of the sign-in. A test copy of the app uses its own.
    store: String,
    token: tokio::sync::Mutex<()>,
    /// One round of syncing, or one change to the accounts, at a time.
    work: tokio::sync::Mutex<()>,
    /// The other account while the user decides which data to keep.
    other: Mutex<Option<Session>>,
    /// The link of a password mail was opened: ask for the new password.
    recovery: AtomicBool,
    running: AtomicBool,
    error: Mutex<Option<String>>,
    seen: Mutex<Option<User>>,
    update: Mutex<Option<Release>>,
}

impl CloudState {
    pub fn new(identifier: &str) -> Self {
        let store = if identifier.ends_with(".selftest") { "cloud-selftest" } else { "cloud" };
        CloudState {
            api: Api::official(),
            store: store.into(),
            token: Default::default(),
            work: Default::default(),
            other: Default::default(),
            recovery: Default::default(),
            running: Default::default(),
            error: Default::default(),
            seen: Default::default(),
            update: Default::default(),
        }
    }

    fn pending(&self) -> Option<Session> {
        self.other.lock().ok().and_then(|o| o.clone())
    }

    fn set_pending(&self, session: Option<Session>) {
        if let Ok(mut o) = self.other.lock() {
            *o = session;
        }
    }

    fn set_error(&self, error: Option<String>) {
        if let Ok(mut e) = self.error.lock() {
            *e = error;
        }
    }
}

/// Kept on this PC about syncing.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
struct SyncState {
    enabled: bool,
    /// The account this PC's data belongs to.
    owner: Option<String>,
    last_sync: Option<String>,
    /// The settings both sides agreed on last.
    settings: Option<Value>,
    settings_seen: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Profile {
    user_id: String,
    email: String,
}

fn sync_state(state: &AppState) -> SyncState {
    local::get_value(&state.db, STATE_KEY).ok().flatten().unwrap_or_default()
}

fn save_sync_state(state: &AppState, s: &SyncState) -> AppResult<()> {
    local::set_value(&state.db, STATE_KEY, s)
}

fn changed(app: &AppHandle) {
    emit(app, events::CLOUD_CHANGED, ());
}

// ---------- the session ----------

/// The signed-in session, renewed when it is about to end.
pub async fn session(app: &AppHandle) -> AppResult<Session> {
    let cloud = app.state::<CloudState>();
    let signed_out = || cloud_error("You are not signed in.");
    let current = auth::load(&cloud.store)?.ok_or_else(signed_out)?;
    let soon = chrono::Utc::now().timestamp() + 90;
    if current.expires_at > soon {
        return Ok(current);
    }
    let _one = cloud.token.lock().await;
    let current = auth::load(&cloud.store)?.ok_or_else(signed_out)?;
    if current.expires_at > soon {
        return Ok(current);
    }
    let req = cloud
        .api
        .request(reqwest::Method::POST, "/auth/v1/token?grant_type=refresh_token", None)
        .json(&json!({ "refresh_token": current.refresh_token }));
    match cloud.api.try_send(req).await {
        Ok(v) => {
            let fresh = Session::from_reply(&v)?;
            auth::save(&cloud.store, &fresh)?;
            Ok(fresh)
        }
        // Refused for good: the sign-in was ended elsewhere or the account is gone.
        Err(e) if matches!(e.status, 400 | 401 | 403) => {
            auth::forget(&cloud.store)?;
            changed(app);
            Err(cloud_error("Your sign-in has ended. Sign in again."))
        }
        Err(e) => Err(e.into()),
    }
}

/// After a successful sign-in of the app's own account.
pub async fn signed_in(app: &AppHandle, fresh: Session) -> AppResult<()> {
    let cloud = app.state::<CloudState>();
    auth::save(&cloud.store, &fresh)?;
    cloud.set_pending(None);
    cloud.set_error(None);
    if let Ok(user) = auth::user(&cloud.api, &fresh.access_token).await {
        remember(app, &user)?;
    }
    changed(app);
    Ok(())
}

fn remember(app: &AppHandle, user: &User) -> AppResult<()> {
    let profile = Profile { user_id: user.id.clone(), email: user.email.clone() };
    local::set_value(&app.state::<AppState>().db, PROFILE_KEY, &profile)?;
    if let Ok(mut seen) = app.state::<CloudState>().seen.lock() {
        *seen = Some(user.clone());
    }
    Ok(())
}

// ---------- what the Cloud page shows ----------

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    signed_in: bool,
    email: String,
    identities: Vec<Identity>,
    two_step: bool,
    /// Signed in with a password or provider, and the 6 digits are still missing.
    needs_code: bool,
    /// The password can be set now, after the link in the mail.
    recovery: bool,
    /// The account could not be reached; the details are the last known ones.
    offline: bool,
    sync: SyncStatus,
    /// Another account is waiting to be connected.
    connecting: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    enabled: bool,
    running: bool,
    last_sync: Option<String>,
    error: Option<String>,
    /// This PC's data was synced with a different account before.
    other_account: bool,
}

pub async fn status(app: &AppHandle) -> AppResult<Status> {
    let cloud = app.state::<CloudState>();
    let state = app.state::<AppState>();
    let mut out = Status::default();
    if auth::load(&cloud.store)?.is_none() {
        return Ok(out);
    }
    let current = match session(app).await {
        Ok(s) => s,
        Err(_) if auth::load(&cloud.store)?.is_none() => return Ok(out),
        Err(_) => {
            out.offline = true;
            auth::load(&cloud.store)?.ok_or_else(|| cloud_error("You are not signed in."))?
        }
    };
    let mut user = None;
    if !out.offline {
        match auth::user(&cloud.api, &current.access_token).await {
            Ok(u) => {
                remember(app, &u)?;
                user = Some(u);
            }
            Err(_) => out.offline = true,
        }
    }
    if user.is_none() {
        user = cloud.seen.lock().ok().and_then(|u| u.clone()).filter(|u| u.id == current.user_id);
    }
    let profile: Profile = local::get_value(&state.db, PROFILE_KEY)?.unwrap_or_default();
    out.signed_in = true;
    out.email = match &user {
        Some(u) => u.email.clone(),
        None if profile.user_id == current.user_id => profile.email,
        None => String::new(),
    };
    if let Some(u) = user {
        out.two_step = u.totp.is_some();
        out.needs_code = u.totp.is_some() && !current.passed_two_step();
        out.identities = u.identities;
    }
    out.recovery = cloud.recovery.load(Ordering::Relaxed);
    let kept = sync_state(&state);
    let mine = kept.owner.as_deref() == Some(current.user_id.as_str());
    out.sync = SyncStatus {
        enabled: kept.enabled && mine,
        running: cloud.running.load(Ordering::Relaxed),
        last_sync: kept.last_sync.filter(|_| mine),
        error: cloud.error.lock().ok().and_then(|e| e.clone()),
        other_account: kept.owner.is_some() && !mine && local::has_data(&state.db)?,
    };
    out.connecting = cloud.pending().is_some();
    Ok(out)
}

// ---------- signing in and out ----------

pub async fn sign_in_with_password(app: &AppHandle, email: &str, password: &str) -> AppResult<()> {
    let cloud = app.state::<CloudState>();
    let fresh = auth::with_password(&cloud.api, email, password).await?;
    signed_in(app, fresh).await
}

pub async fn sign_in_with_provider(
    app: &AppHandle,
    provider: &str,
    open: impl FnOnce(&str) -> AppResult<()>,
) -> AppResult<()> {
    let cloud = app.state::<CloudState>();
    let fresh = auth::with_provider(&cloud.api, provider, true, open).await?;
    signed_in(app, fresh).await
}

/// Android ended the app while the browser was open: the link that started it again finishes the sign-in.
#[cfg(target_os = "android")]
pub async fn finish_app_link(app: &AppHandle) {
    let api = app.state::<CloudState>().api.clone();
    let done = match auth::app_link::finish(&api).await {
        Ok(Some(fresh)) => signed_in(app, fresh).await,
        Ok(None) => return,
        Err(e) => Err(e),
    };
    match done {
        // The page may already show the sign-in step: load it again, now signed in.
        Ok(()) => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.eval("location.reload()");
            }
        }
        Err(e) => crate::phone::toast(&format!("Sign-in failed. {e}")),
    }
}

/// Returns true when a confirmation mail was sent: its link confirms the address, then the person signs in.
pub async fn sign_up(app: &AppHandle, email: &str, password: &str) -> AppResult<bool> {
    let api = app.state::<CloudState>().api.clone();
    match auth::sign_up(&api, email, password).await? {
        Some(fresh) => {
            signed_in(app, fresh).await?;
            Ok(false)
        }
        None => Ok(true),
    }
}

/// Sends the mail for a forgotten password. The link opens a page of the website, which works on any device.
pub async fn forgot_password(app: &AppHandle, email: &str) -> AppResult<()> {
    let api = app.state::<CloudState>().api.clone();
    auth::recover(&api, email).await
}

pub async fn set_password(app: &AppHandle, password: &str) -> AppResult<()> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    auth::set_password(&cloud.api, &current.access_token, password).await?;
    cloud.recovery.store(false, Ordering::Relaxed);
    changed(app);
    Ok(())
}

/// What `restore` did after a sign-in.
#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Restore {
    /// The account's data and settings are on this PC now, and sync is on.
    Restored,
    /// An account with nothing in the cloud yet: sync stays off until the person turns it on.
    Nothing,
    /// Sync was set up for this account on this PC before; it is left as the person chose it.
    Kept,
    /// This PC holds another account's data: the person decides on the Cloud page.
    Choose,
    /// The second step of the login is still missing.
    Later,
}

/// After a sign-in: an account that already holds data brings it, and its settings (name and picture too), to this PC.
/// An account that holds nothing yet is left alone. Somebody whose account holds data turned sync on elsewhere, so
/// nothing is sent to the cloud that was not wanted there.
pub async fn restore(app: &AppHandle) -> AppResult<Restore> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    let user = auth::user(&cloud.api, &current.access_token).await?;
    if user.totp.is_some() && !current.passed_two_step() {
        return Ok(Restore::Later);
    }
    let kept = sync_state(&app.state::<AppState>());
    if kept.owner.as_deref() == Some(current.user_id.as_str()) {
        return Ok(Restore::Kept);
    }
    if sync::summary(me_of(&cloud.api, &current)).await?.is_empty() {
        return Ok(Restore::Nothing);
    }
    Ok(if enable_sync(app, None).await? { Restore::Restored } else { Restore::Choose })
}

pub async fn sign_out(app: &AppHandle) -> AppResult<()> {
    auth::cancel();
    let cloud = app.state::<CloudState>();
    let _one = cloud.work.lock().await;
    if let Ok(current) = session(app).await {
        // Signed out here either way; the server is told when it can be reached.
        let _ = auth::sign_out(&cloud.api, &current.access_token).await;
    }
    auth::forget(&cloud.store)?;
    cloud.set_pending(None);
    cloud.set_error(None);
    cloud.recovery.store(false, Ordering::Relaxed);
    if let Ok(mut seen) = cloud.seen.lock() {
        *seen = None;
    }
    local::remove_value(&app.state::<AppState>().db, PROFILE_KEY)?;
    changed(app);
    Ok(())
}

// ---------- the authenticator app ----------

/// The second step while signing in.
pub async fn enter_code(app: &AppHandle, code: &str) -> AppResult<()> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    let user = auth::user(&cloud.api, &current.access_token).await?;
    let factor = user.totp.ok_or_else(|| cloud_error("This account has no two-step login."))?;
    let fresh = auth::verify_code(&cloud.api, &current.access_token, &factor, code).await?;
    signed_in(app, fresh).await
}

pub async fn start_two_step(app: &AppHandle) -> AppResult<auth::Enrolment> {
    let current = session(app).await?;
    auth::enrol(&app.state::<CloudState>().api, &current.access_token).await
}

/// The first code after scanning turns two-step login on.
pub async fn confirm_two_step(app: &AppHandle, factor: &str, code: &str) -> AppResult<()> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    let fresh = auth::verify_code(&cloud.api, &current.access_token, factor, code).await?;
    signed_in(app, fresh).await
}

/// Turning it off needs a current code.
pub async fn stop_two_step(app: &AppHandle, code: &str) -> AppResult<()> {
    enter_code(app, code).await?;
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    let user = auth::user(&cloud.api, &current.access_token).await?;
    if let Some(factor) = user.totp {
        auth::unenrol(&cloud.api, &current.access_token, &factor).await?;
    }
    changed(app);
    Ok(())
}

// ---------- syncing ----------

/// Returns false when this PC holds another account's data and the user has to say what happens to it.
pub async fn enable_sync(app: &AppHandle, choice: Option<&str>) -> AppResult<bool> {
    let current = session(app).await?;
    let state = app.state::<AppState>();
    {
        let cloud = app.state::<CloudState>();
        let _one = cloud.work.lock().await;
        let mut kept = sync_state(&state);
        if kept.owner.as_deref() != Some(current.user_id.as_str()) {
            match (kept.owner.is_some() && local::has_data(&state.db)?, choice) {
                (true, None) => return Ok(false),
                (true, Some("replace")) => {
                    local::backup_database(&state.db, &state.paths.data_dir.join("backups"), "before-account-change")?;
                    local::clear_synced(&state.db)?;
                    emit(app, events::LIBRARY_CHANGED, ());
                }
                (true, Some("combine")) | (false, _) => local::queue_everything(&state.db)?,
                (true, Some(_)) => return Err(AppError::Validation("Unknown choice.".into())),
            }
            sync::reset_cursor(&state.db)?;
            kept = SyncState::default();
            kept.owner = Some(current.user_id.clone());
        }
        kept.enabled = true;
        save_sync_state(&state, &kept)?;
    }
    sync_now(app).await?;
    Ok(true)
}

pub async fn disable_sync(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    let cloud = app.state::<CloudState>();
    let _one = cloud.work.lock().await;
    let mut kept = sync_state(&state);
    kept.enabled = false;
    save_sync_state(&state, &kept)?;
    cloud.set_error(None);
    changed(app);
    Ok(())
}

fn active(state: &AppState, current: &Session) -> bool {
    let kept = sync_state(state);
    kept.enabled && kept.owner.as_deref() == Some(current.user_id.as_str())
}

/// When the settings were last saved on this PC.
fn settings_saved_at(state: &AppState) -> AppResult<String> {
    let at: Option<String> = state
        .db
        .conn()?
        .query_row("SELECT updated_at FROM app_settings WHERE key = ?1", params![settings::SETTINGS_KEY], |r| r.get(0))
        .optional()?;
    Ok(at.unwrap_or_default())
}

fn take_settings(app: &AppHandle, value: &Value) -> AppResult<()> {
    let state = app.state::<AppState>();
    let old = state.settings();
    let new = local::with_portable(&old, value);
    if new == old {
        return Ok(());
    }
    settings::save(&state.db, &new)?;
    *state.settings.write().map_err(|_| AppError::Internal("settings lock".into()))? = new.clone();
    if old.appearance.title_bar != new.appearance.title_bar {
        crate::set_frame(app, new.appearance.title_bar != "system");
    }
    emit(app, "settings-changed", new);
    Ok(())
}

/// The settings a phone shares with the account: the profile's name and picture, and the user's own words.
const PHONE_SHARES: [(&str, &str); 3] =
    [("general", "profileName"), ("general", "profilePicture"), ("voice", "vocabulary")];

/// The shared values out of a settings value (the account's or this phone's).
fn profile_of(value: &Value) -> Value {
    let mut out = json!({});
    for (group, key) in PHONE_SHARES {
        if !value[group][key].is_null() {
            out[group][key] = value[group][key].clone();
        }
    }
    out
}

/// Phones did not share the user's own words before version 1.6.0. The first time, the words of both sides are kept,
/// and a name or picture changed on the phone (`general_changed`) and not sent yet stays.
fn first_share(remote: &Value, mine: &Value, general_changed: bool) -> Value {
    let list = |v: &Value| v["voice"]["vocabulary"].as_array().cloned().unwrap_or_default();
    let mut words = list(remote);
    for w in list(mine) {
        if !words.contains(&w) {
            words.push(w);
        }
    }
    let mut out = profile_of(if general_changed { mine } else { remote });
    out["voice"]["vocabulary"] = Value::Array(words);
    out
}

/// The phone's part of the settings sync: the profile's name and picture, and the user's own words. A change made on the phone is written
/// into the account's settings without touching the PC's other settings there.
async fn sync_profile(app: &AppHandle, me: Me<'_>, kept: &mut SyncState) -> AppResult<()> {
    let state = app.state::<AppState>();
    let mine = profile_of(&local::portable(&state.settings()));
    let remote = sync::settings(me).await?;
    let send = |base: Option<&Value>, from: &Value| {
        let mut value = base.filter(|b| b.is_object()).cloned().unwrap_or_else(|| json!({}));
        for (group, key) in PHONE_SHARES {
            value[group][key] = from[group][key].clone();
        }
        value
    };
    let first = kept.settings.as_ref().map_or(true, |base| base["voice"]["vocabulary"].is_null());
    if let (true, Some(r)) = (first, &remote) {
        let renamed = kept.settings.as_ref().is_some_and(|base| base["general"] != mine["general"]);
        take_settings(app, &first_share(&r.value, &mine, renamed))?;
        let now = profile_of(&local::portable(&state.settings()));
        kept.settings_seen = Some(r.updated_at.clone());
        if now != profile_of(&r.value) {
            sync::send_settings(me, &send(Some(&r.value), &now)).await?;
            kept.settings_seen = None;
        }
        kept.settings = Some(now);
        return Ok(());
    }
    let changed_here = kept.settings.as_ref().is_some_and(|base| *base != mine);
    match remote {
        None => {
            if changed_here {
                sync::send_settings(me, &send(None, &mine)).await?;
                kept.settings = Some(mine);
                kept.settings_seen = None;
            }
        }
        Some(r) if kept.settings_seen.as_deref() != Some(r.updated_at.as_str()) => {
            if changed_here && settings_saved_at(&state)? > local::normal_time(&r.updated_at) {
                sync::send_settings(me, &send(Some(&r.value), &mine)).await?;
                kept.settings = Some(mine);
                kept.settings_seen = None;
            } else {
                take_settings(app, &profile_of(&r.value))?;
                kept.settings = Some(profile_of(&local::portable(&state.settings())));
                kept.settings_seen = Some(r.updated_at);
            }
        }
        Some(r) if changed_here => {
            sync::send_settings(me, &send(Some(&r.value), &mine)).await?;
            kept.settings = Some(mine);
            kept.settings_seen = None;
        }
        Some(_) => {}
    }
    Ok(())
}

async fn sync_settings(app: &AppHandle, me: Me<'_>, kept: &mut SyncState) -> AppResult<()> {
    // The phone keeps its own settings: how Voiscription works on Android and on a PC is chosen separately. Only
    // the name and picture of the profile and the user's own words travel with the account, like transcripts,
    // recordings, statistics and learned words.
    if cfg!(mobile) {
        return sync_profile(app, me, kept).await;
    }
    let state = app.state::<AppState>();
    let mine = local::portable(&state.settings());
    let remote = sync::settings(me).await?;
    let changed_here = kept.settings.as_ref().is_some_and(|base| *base != mine);
    match remote {
        None => {
            sync::send_settings(me, &mine).await?;
            kept.settings = Some(mine);
            kept.settings_seen = None;
        }
        // Changed elsewhere. If both sides changed, the later change wins.
        Some(r) if kept.settings_seen.as_deref() != Some(r.updated_at.as_str()) => {
            if changed_here && settings_saved_at(&state)? > local::normal_time(&r.updated_at) {
                sync::send_settings(me, &mine).await?;
                kept.settings = Some(mine);
                kept.settings_seen = None;
            } else {
                take_settings(app, &r.value)?;
                kept.settings = Some(local::portable(&state.settings()));
                kept.settings_seen = Some(r.updated_at);
            }
        }
        Some(_) if changed_here => {
            sync::send_settings(me, &mine).await?;
            kept.settings = Some(mine);
            kept.settings_seen = None;
        }
        Some(_) => {}
    }
    Ok(())
}

/// One round. The caller holds `work`.
async fn round_locked(app: &AppHandle, current: &Session) -> AppResult<()> {
    let state = app.state::<AppState>();
    let cloud = app.state::<CloudState>();
    let me = Me { api: &cloud.api, token: &current.access_token, user: &current.user_id };
    let out = sync::round(me, &state.db, !state.dictation.is_active()).await?;
    // A problem with the learned words is reported after everything else is done, so it does not stop the rest.
    let learned = sync::learned_round(me, &state.db).await;
    if out.received > 0 || matches!(learned, Ok(true)) {
        emit(app, events::LIBRARY_CHANGED, ());
    }
    if out.too_large > 0 {
        notice(app, "warning", "A transcript is too large for your account and stays on this PC only.");
    }
    let mut kept = sync_state(&state);
    sync_settings(app, me, &mut kept).await?;
    kept.last_sync = Some(crate::storage::db::now_iso());
    save_sync_state(&state, &kept)?;
    learned.map(|_| ())
}

pub async fn sync_now(app: &AppHandle) -> AppResult<()> {
    let current = session(app).await?;
    let state = app.state::<AppState>();
    let cloud = app.state::<CloudState>();
    let _one = cloud.work.lock().await;
    if !active(&state, &current) {
        return Ok(());
    }
    cloud.running.store(true, Ordering::Relaxed);
    changed(app);
    let done = round_locked(app, &current).await;
    cloud.running.store(false, Ordering::Relaxed);
    cloud.set_error(done.as_ref().err().map(|e| e.to_string()));
    changed(app);
    done
}

// ---------- connecting another account ----------

#[derive(Serialize)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum Connect {
    /// That sign-in already belongs to this account.
    Already,
    Connected,
    /// The other account uses two-step login.
    Code,
    #[serde(rename_all = "camelCase")]
    Choose {
        mine: Summary,
        theirs: Summary,
        their_email: String,
    },
}

fn me_of<'a>(api: &'a Api, s: &'a Session) -> Me<'a> {
    Me { api, token: &s.access_token, user: &s.user_id }
}

/// The data of this account must be in the cloud before it can be compared.
fn require_sync(app: &AppHandle, current: &Session) -> AppResult<()> {
    if active(&app.state::<AppState>(), current) {
        Ok(())
    } else {
        Err(cloud_error("Turn on sync first, so that both accounts can be compared."))
    }
}

async fn save_copy(app: &AppHandle, me: Me<'_>, what: &str) -> AppResult<String> {
    let data = sync::export(me).await?;
    let dir = app.state::<AppState>().paths.data_dir.join("backups");
    let path = local::backup_path(&dir, what, "json")?;
    let text = serde_json::to_vec_pretty(&data)?;
    crate::paths::atomic_write(&path, &text)?;
    Ok(path.to_string_lossy().into_owned())
}

/// Takes the other account into this one. With `take_other` its data replaces this account's and this PC's.
async fn merge_locked(app: &AppHandle, mine: &Session, other: &Session, take_other: bool) -> AppResult<()> {
    let state = app.state::<AppState>();
    let cloud = app.state::<CloudState>();
    let api = &cloud.api;
    sync::offer(me_of(api, other), &mine.user_id).await?;
    sync::merge(me_of(api, mine), &other.user_id, take_other).await?;
    cloud.set_pending(None);
    if take_other {
        local::backup_database(&state.db, &state.paths.data_dir.join("backups"), "before-connecting")?;
        local::clear_synced(&state.db)?;
        sync::reset_cursor(&state.db)?;
        let mut kept = sync_state(&state);
        kept.settings = None;
        kept.settings_seen = None;
        save_sync_state(&state, &kept)?;
        emit(app, events::LIBRARY_CHANGED, ());
    }
    Ok(())
}

async fn compare(app: &AppHandle, other: Session) -> AppResult<Connect> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    let _one = cloud.work.lock().await;
    require_sync(app, &current)?;
    round_locked(app, &current).await?;
    let theirs = sync::summary(me_of(&cloud.api, &other)).await?;
    let mine = sync::summary(me_of(&cloud.api, &current)).await?;
    // There is only something to choose when both hold data.
    if theirs.is_empty() || mine.is_empty() {
        let take_other = !theirs.is_empty();
        merge_locked(app, &current, &other, take_other).await?;
        if take_other {
            round_locked(app, &current).await?;
        }
        changed(app);
        return Ok(Connect::Connected);
    }
    let their_email = auth::user(&cloud.api, &other.access_token).await.map(|u| u.email).unwrap_or_default();
    cloud.set_pending(Some(other));
    changed(app);
    Ok(Connect::Choose { mine, theirs, their_email })
}

async fn with_other(app: &AppHandle, other: Session) -> AppResult<Connect> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    if other.user_id == current.user_id {
        let _ = auth::sign_out(&cloud.api, &other.access_token).await;
        changed(app);
        return Ok(Connect::Already);
    }
    let user = auth::user(&cloud.api, &other.access_token).await?;
    if user.totp.is_some() && !other.passed_two_step() {
        cloud.set_pending(Some(other));
        return Ok(Connect::Code);
    }
    compare(app, other).await
}

pub async fn connect_provider(
    app: &AppHandle,
    provider: &str,
    open: impl FnOnce(&str) -> AppResult<()>,
) -> AppResult<Connect> {
    require_sync(app, &session(app).await?)?;
    let api = app.state::<CloudState>().api.clone();
    let other = auth::with_provider(&api, provider, false, open).await?;
    with_other(app, other).await
}

pub async fn connect_email(app: &AppHandle, email: &str, password: &str) -> AppResult<Connect> {
    require_sync(app, &session(app).await?)?;
    let api = app.state::<CloudState>().api.clone();
    let other = auth::with_password(&api, email, password).await?;
    with_other(app, other).await
}

pub async fn connect_code(app: &AppHandle, code: &str) -> AppResult<Connect> {
    let cloud = app.state::<CloudState>();
    let other = cloud.pending().ok_or_else(|| cloud_error("Start connecting the account again."))?;
    let user = auth::user(&cloud.api, &other.access_token).await?;
    let factor = user.totp.ok_or_else(|| cloud_error("Start connecting the account again."))?;
    let passed = auth::verify_code(&cloud.api, &other.access_token, &factor, code).await?;
    compare(app, passed).await
}

/// Keeps one account's data. Returns where the safety copy of the other's was saved.
pub async fn connect_choose(app: &AppHandle, keep_theirs: bool) -> AppResult<String> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    let _one = cloud.work.lock().await;
    let other = cloud.pending().ok_or_else(|| cloud_error("Start connecting the account again."))?;
    require_sync(app, &current)?;
    round_locked(app, &current).await?;
    let dropped = if keep_theirs { &current } else { &other };
    let copy = save_copy(app, me_of(&cloud.api, dropped), "removed-account-data").await?;
    merge_locked(app, &current, &other, keep_theirs).await?;
    if keep_theirs {
        round_locked(app, &current).await?;
    }
    changed(app);
    Ok(copy)
}

pub async fn connect_cancel(app: &AppHandle) {
    auth::cancel();
    let cloud = app.state::<CloudState>();
    if let Some(other) = cloud.pending() {
        let _ = auth::sign_out(&cloud.api, &other.access_token).await;
    }
    cloud.set_pending(None);
    changed(app);
}

pub async fn disconnect(app: &AppHandle, identity: &str) -> AppResult<()> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    sync::remove_sign_in(me_of(&cloud.api, &current), identity).await?;
    changed(app);
    Ok(())
}

// ---------- the user's data ----------

pub async fn download(app: &AppHandle) -> AppResult<String> {
    let current = session(app).await?;
    let cloud = app.state::<CloudState>();
    save_copy(app, me_of(&cloud.api, &current), "cloud-data").await
}

/// Removes everything stored for the account and turns sync off here. What is on this PC stays.
pub async fn delete_data(app: &AppHandle) -> AppResult<()> {
    let current = session(app).await?;
    let state = app.state::<AppState>();
    let cloud = app.state::<CloudState>();
    let _one = cloud.work.lock().await;
    sync::delete_data(me_of(&cloud.api, &current)).await?;
    sync::reset_cursor(&state.db)?;
    // The next time sync is turned on, everything on this PC is sent again.
    save_sync_state(&state, &SyncState::default())?;
    changed(app);
    Ok(())
}

pub async fn delete_account(app: &AppHandle) -> AppResult<()> {
    let current = session(app).await?;
    let state = app.state::<AppState>();
    let cloud = app.state::<CloudState>();
    {
        let _one = cloud.work.lock().await;
        sync::delete_account(me_of(&cloud.api, &current)).await?;
        sync::reset_cursor(&state.db)?;
        save_sync_state(&state, &SyncState::default())?;
    }
    sign_out(app).await
}

// ---------- in the background ----------

/// Whether the background loop starts a round now. `since_last` is the time since the last round (None: none yet),
/// `after_failure` how long to keep quiet after failed rounds, `to_send` whether something changed here.
fn should_sync(since_last: Option<Duration>, after_failure: Duration, to_send: bool) -> bool {
    let since = since_last.unwrap_or(Duration::MAX);
    if since < after_failure {
        return false;
    }
    since >= EVERY || (to_send && since >= CHANGE_GAP)
}

fn failure_wait(failures: u32) -> Duration {
    if failures == 0 {
        return Duration::ZERO;
    }
    FAILURE_BASE.saturating_mul(1u32 << (failures - 1).min(5)).min(FAILURE_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_made_here_goes_out_within_seconds_and_other_pcs_are_asked_every_half_minute() {
        let s = Duration::from_secs;
        assert!(should_sync(None, Duration::ZERO, false), "the first round runs at once");
        assert!(!should_sync(Some(s(5)), Duration::ZERO, true), "not twice within a few seconds");
        assert!(
            should_sync(Some(s(8)), Duration::ZERO, true),
            "a changed name, picture or statistics goes out after 8 s"
        );
        assert!(!should_sync(Some(s(20)), Duration::ZERO, false), "nothing changed: wait for the 30 s question");
        assert!(should_sync(Some(s(30)), Duration::ZERO, false), "changes made on another PC are fetched every 30 s");
    }

    #[test]
    fn failed_rounds_back_off_and_a_success_resets_it() {
        let s = Duration::from_secs;
        assert_eq!(failure_wait(0), Duration::ZERO);
        assert_eq!(failure_wait(1), s(30));
        assert_eq!(failure_wait(2), s(60));
        assert_eq!(failure_wait(4), s(240));
        assert_eq!(failure_wait(5), s(300));
        assert_eq!(failure_wait(99), s(300), "never longer than five minutes, and no overflow");
        assert!(
            !should_sync(Some(s(40)), failure_wait(2), true),
            "a changed setting does not hammer a failing sign-in"
        );
        assert!(should_sync(Some(s(61)), failure_wait(2), false));
    }
}

pub fn start(app: AppHandle) {
    let syncing = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last: Option<Instant> = None;
        let mut failures: u32 = 0;
        loop {
            tokio::time::sleep(TICK).await;
            let state = syncing.state::<AppState>();
            let kept = sync_state(&state);
            if !kept.enabled || !crate::network::is_online() {
                continue;
            }
            // Something to send: rows in the queue (not while voice typing is still rewriting its rows), or a changed
            // name, picture or other shared setting.
            let settings_changed =
                kept.settings.as_ref().is_some_and(|base| *base != local::portable(&state.settings()));
            let queued = !state.dictation.is_active() && local::has_pending(&state.db).unwrap_or(false);
            if !should_sync(last.map(|t| t.elapsed()), failure_wait(failures), settings_changed || queued) {
                continue;
            }
            // The reason is shown on the Cloud page.
            match sync_now(&syncing).await {
                Ok(()) => failures = 0,
                Err(e) => {
                    failures = failures.saturating_add(1);
                    tracing::info!("sync not finished: {}", e.kind());
                }
            }
            last = Some(Instant::now());
        }
    });
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        let mut at_start = true;
        loop {
            if crate::network::is_online() {
                if let Err(e) = check_update(&app, at_start).await {
                    tracing::info!("update check: {e}");
                }
                at_start = false;
                tokio::time::sleep(UPDATE_EVERY).await;
            } else {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        }
    });
}

// ---------- new versions ----------

#[derive(Serialize, Deserialize, Default)]
struct Snooze {
    version: String,
    until: i64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    current: &'static str,
    available: Option<Release>,
    /// "Remind me later" was pressed.
    snoozed: bool,
}

impl UpdateStatus {
    /// The release page of the newer version.
    pub fn url(&self) -> Option<String> {
        self.available.as_ref().map(|r| r.url.clone())
    }
}

pub fn update_status(app: &AppHandle) -> UpdateStatus {
    let available = app.state::<CloudState>().update.lock().ok().and_then(|u| u.clone());
    let snooze: Snooze = local::get_value(&app.state::<AppState>().db, SNOOZE_KEY).ok().flatten().unwrap_or_default();
    let snoozed = available
        .as_ref()
        .is_some_and(|r| r.version == snooze.version && chrono::Utc::now().timestamp() < snooze.until);
    UpdateStatus { current: crate::APP_VERSION, available, snoozed }
}

pub fn remind_later(app: &AppHandle) -> AppResult<()> {
    if let Some(r) = update_status(app).available {
        let until = chrono::Utc::now().timestamp() + SNOOZE_HOURS * 3600;
        local::set_value(&app.state::<AppState>().db, SNOOZE_KEY, &Snooze { version: r.version, until })?;
    }
    emit(app, events::UPDATE_CHANGED, update_status(app));
    Ok(())
}

/// Nothing that an installer closing the app would cut off.
fn idle(state: &AppState) -> bool {
    !state.recording.lock().map(|r| r.is_some()).unwrap_or(true)
        && !state.dictation.is_active()
        && !state.jobs.has_active()
}

pub async fn check_update(app: &AppHandle, at_start: bool) -> AppResult<UpdateStatus> {
    // The releases on GitHub are the Windows app; the Android app has its own numbers and is published on the
    // website, so it asks the website.
    let found = if cfg!(mobile) {
        update::latest_android(update::ANDROID_SITE, crate::APP_VERSION, crate::phone::types_directly()).await?
    } else {
        update::latest(update::OFFICIAL, env!("CARGO_PKG_VERSION")).await?
    };
    if let Ok(mut u) = app.state::<CloudState>().update.lock() {
        u.clone_from(&found);
    }
    let status = update_status(app);
    emit(app, events::UPDATE_CHANGED, status.clone());
    let Some(release) = found else { return Ok(status) };
    if cfg!(mobile) {
        crate::phone::imp::notify_update(&release.version, &release.url);
    }
    let state = app.state::<AppState>();
    if !cfg!(mobile) && at_start && state.settings().general.auto_update && idle(&state) {
        notice(app, "info", format!("Installing Voiscription {}…", release.version));
        match install_update(app).await {
            Ok(()) => return Ok(status),
            Err(e) => tracing::warn!("automatic update failed: {e}"),
        }
    }
    let told: Option<String> = local::get_value(&state.db, NOTIFIED_KEY)?;
    if told.as_deref() != Some(release.version.as_str()) && !status.snoozed {
        use tauri_plugin_notification::NotificationExt;
        let body = format!("Version {} is ready. Open Voiscription to get it.", release.version);
        match app.notification().builder().title("A new version of Voiscription").body(body).show() {
            Ok(()) => local::set_value(&state.db, NOTIFIED_KEY, &release.version)?,
            Err(e) => tracing::info!("notification not shown: {e}"),
        }
    }
    Ok(status)
}

/// On Android a new version is a new APK from the release page; the app cannot replace itself.
#[cfg(mobile)]
pub async fn install_update(_app: &AppHandle) -> AppResult<()> {
    Err(cloud_error("Download the new version from the release page."))
}

/// Downloads the new version, checks its signature against the key built into this app, and installs it.
#[cfg(desktop)]
pub async fn install_update(app: &AppHandle) -> AppResult<()> {
    use tauri_plugin_updater::UpdaterExt;
    let failed = |_| cloud_error("The update could not be installed. Download it from the release page instead.");
    if !idle(&app.state::<AppState>()) {
        return Err(AppError::Busy("Finish recording, voice typing and file jobs before updating.".into()));
    }
    let update = app.updater().map_err(failed)?.check().await.map_err(failed)?;
    let Some(update) = update else {
        return Err(cloud_error("This version can only be installed from the release page."));
    };
    update.download_and_install(|_, _| {}, || {}).await.map_err(failed)?;
    app.restart()
}
