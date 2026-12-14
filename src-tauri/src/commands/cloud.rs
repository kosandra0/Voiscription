//! Account, sync and update commands. The work is in `cloud/`; no token ever reaches the page.

use tauri::AppHandle;

use crate::cloud::auth::{self, Enrolment};
use crate::cloud::service::{self, Connect, Restore, Status, UpdateStatus};
use crate::commands::core::open_in_browser;
use crate::error::{AppError, AppResult};
use crate::logging::sign_in as log_line;

/// Notes the outcome of one sign-in step in `sign-in.log`. Only the way and what went wrong in the account service's
/// own words: never a password, code, token or address. Errors of other kinds (files, database) give only their kind,
/// because their text can hold a path.
fn record<T>(what: &str, result: AppResult<T>) -> AppResult<T> {
    log_line(&match &result {
        Ok(_) => format!("{what}: ok"),
        Err(AppError::Cancelled) => format!("{what}: cancelled"),
        Err(e @ (AppError::Cloud(_) | AppError::Validation(_))) => format!("{what}: failed: {e}"),
        Err(e) => format!("{what}: failed ({})", e.kind()),
    });
    result
}

/// The name of a provider as it is written in the log; anything else is not copied there.
fn way(provider: &str) -> &str {
    if auth::PROVIDERS.contains(&provider) {
        provider
    } else {
        "unknown provider"
    }
}

#[tauri::command]
pub async fn cloud_status(app: AppHandle) -> AppResult<Status> {
    service::status(&app).await
}

#[tauri::command]
pub async fn cloud_sign_in(app: AppHandle, email: String, password: String) -> AppResult<()> {
    record("email: sign-in", service::sign_in_with_password(&app, &email, &password).await)
}

/// True: a confirmation mail was sent.
#[tauri::command]
pub async fn cloud_sign_up(app: AppHandle, email: String, password: String) -> AppResult<bool> {
    record("email: sign-up", service::sign_up(&app, &email, &password).await)
}

/// After a sign-in: brings the data and settings of an account that already holds some to this PC.
#[tauri::command]
pub async fn cloud_restore(app: AppHandle) -> AppResult<Restore> {
    record("account: bring data back", service::restore(&app).await)
}

#[tauri::command]
pub async fn cloud_provider_sign_in(app: AppHandle, provider: String) -> AppResult<()> {
    let way = way(&provider);
    log_line(&format!("{way}: sign-in started"));
    record(
        &format!("{way}: sign-in"),
        service::sign_in_with_provider(&app, &provider, |url| open_in_browser(&app, url)).await,
    )
}

/// Stops waiting for the browser.
#[tauri::command]
pub async fn cloud_cancel() -> AppResult<()> {
    auth::cancel();
    Ok(())
}

#[tauri::command]
pub async fn cloud_forgot_password(app: AppHandle, email: String) -> AppResult<()> {
    record("email: password reset mail", service::forgot_password(&app, &email).await)
}

#[tauri::command]
pub async fn cloud_set_password(app: AppHandle, password: String) -> AppResult<()> {
    record("password: set", service::set_password(&app, &password).await)
}

#[tauri::command]
pub async fn cloud_sign_out(app: AppHandle) -> AppResult<()> {
    record("sign-out", service::sign_out(&app).await)
}

#[tauri::command]
pub async fn cloud_enter_code(app: AppHandle, code: String) -> AppResult<()> {
    record("two-step: code at sign-in", service::enter_code(&app, &code).await)
}

#[tauri::command]
pub async fn cloud_start_two_step(app: AppHandle) -> AppResult<Enrolment> {
    record("two-step: set-up", service::start_two_step(&app).await)
}

#[tauri::command]
pub async fn cloud_confirm_two_step(app: AppHandle, factor_id: String, code: String) -> AppResult<()> {
    record("two-step: confirm", service::confirm_two_step(&app, &factor_id, &code).await)
}

#[tauri::command]
pub async fn cloud_stop_two_step(app: AppHandle, code: String) -> AppResult<()> {
    record("two-step: turn off", service::stop_two_step(&app, &code).await)
}

/// False: this PC has another account's data; call again with "combine" or "replace".
#[tauri::command]
pub async fn cloud_enable_sync(app: AppHandle, choice: Option<String>) -> AppResult<bool> {
    service::enable_sync(&app, choice.as_deref()).await
}

#[tauri::command]
pub async fn cloud_disable_sync(app: AppHandle) -> AppResult<()> {
    service::disable_sync(&app).await
}

#[tauri::command]
pub async fn cloud_sync_now(app: AppHandle) -> AppResult<()> {
    service::sync_now(&app).await
}

#[tauri::command]
pub async fn cloud_connect_provider(app: AppHandle, provider: String) -> AppResult<Connect> {
    let way = way(&provider);
    log_line(&format!("{way}: connect started"));
    record(
        &format!("{way}: connect"),
        service::connect_provider(&app, &provider, |url| open_in_browser(&app, url)).await,
    )
}

#[tauri::command]
pub async fn cloud_connect_email(app: AppHandle, email: String, password: String) -> AppResult<Connect> {
    record("email: connect", service::connect_email(&app, &email, &password).await)
}

#[tauri::command]
pub async fn cloud_connect_code(app: AppHandle, code: String) -> AppResult<Connect> {
    record("connect: two-step code", service::connect_code(&app, &code).await)
}

/// `keep`: "mine" or "theirs". Returns where the safety copy of the removed data is.
#[tauri::command]
pub async fn cloud_connect_choose(app: AppHandle, keep: String) -> AppResult<String> {
    let theirs = match keep.as_str() {
        "mine" => false,
        "theirs" => true,
        _ => return Err(AppError::Validation("Choose which data to keep.".into())),
    };
    record("connect: keep data", service::connect_choose(&app, theirs).await)
}

#[tauri::command]
pub async fn cloud_connect_cancel(app: AppHandle) -> AppResult<()> {
    service::connect_cancel(&app).await;
    Ok(())
}

#[tauri::command]
pub async fn cloud_disconnect(app: AppHandle, identity_id: String) -> AppResult<()> {
    record("disconnect a sign-in", service::disconnect(&app, &identity_id).await)
}

#[tauri::command]
pub async fn cloud_download(app: AppHandle) -> AppResult<String> {
    service::download(&app).await
}

#[tauri::command]
pub async fn cloud_delete_data(app: AppHandle) -> AppResult<()> {
    service::delete_data(&app).await
}

#[tauri::command]
pub async fn cloud_delete_account(app: AppHandle) -> AppResult<()> {
    record("delete account", service::delete_account(&app).await)
}

#[tauri::command]
pub async fn update_status(app: AppHandle) -> AppResult<UpdateStatus> {
    Ok(service::update_status(&app))
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> AppResult<UpdateStatus> {
    service::check_update(&app, false).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> AppResult<()> {
    service::install_update(&app).await
}

#[tauri::command]
pub async fn remind_update_later(app: AppHandle) -> AppResult<()> {
    service::remind_later(&app)
}

/// Opens the release page of the newer version.
#[tauri::command]
pub async fn open_update_page(app: AppHandle) -> AppResult<()> {
    let url =
        service::update_status(&app).url().ok_or_else(|| AppError::NotFound("There is no newer version.".into()))?;
    open_in_browser(&app, &url)
}
