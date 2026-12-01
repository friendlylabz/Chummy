//! Security and Privacy → Secrets: how secrets are kept, unlocking Chummy
//! when they're behind a password, and moving them to another way.

use chummy_store::access::{Access, Status};
use tauri::{AppHandle, Emitter, Manager, State};
use zeroize::Zeroizing;

use super::CmdResult;
use crate::events;
use crate::state::AppState;

#[tauri::command(async)]
pub fn secrets_status(state: State<'_, AppState>) -> Status {
    state.secrets.status()
}

fn changed(app: &AppHandle, state: &AppState) {
    let _ = app.emit(events::SECRETS_CHANGED, state.secrets.status());
}

/// Starts what needs secrets: paused runs, scheduled jobs and channels.
/// At startup, or once Chummy is unlocked.
pub fn start_unlocked(app: &AppHandle) {
    let state = app.state::<AppState>();
    chummy_session::paused::load(&crate::platform::AppPlatform::new(app));
    if let Err(e) = super::jobs::start(app) {
        chummy_log::system::log(
            chummy_log::system::Level::Error,
            "jobs",
            "Scheduled jobs couldn't start",
            &[("error", &e)],
        );
    }
    crate::channels::start(app);
    changed(app, &state);
}

/// Unlocks Chummy with its password, then starts what was waiting for it.
#[tauri::command]
pub async fn unlock_secrets(app: AppHandle, password: String) -> CmdResult<()> {
    let password = Zeroizing::new(password);
    let state = app.state::<AppState>();
    if !state.secrets.locked() {
        return Ok(());
    }
    let secrets = state.secrets.clone();
    tauri::async_runtime::spawn_blocking(move || secrets.unlock(&password))
        .await
        .map_err(|e| e.to_string())??;
    chummy_log::system::log(
        chummy_log::system::Level::Info,
        "security",
        "Chummy was unlocked",
        &[],
    );
    // The trusted loops' key was locked away until now.
    state.reopen_trust();
    start_unlocked(&app);
    Ok(())
}

/// Keeps secrets another way (or, in password mode, with a new password):
/// moves every one, checks them, then removes them from where they were.
/// Returns how many were moved.
#[tauri::command]
pub async fn save_secrets(
    app: AppHandle,
    access: Access,
    password: Option<String>,
) -> CmdResult<usize> {
    let password = password.map(Zeroizing::new);
    if access == Access::Password {
        let Some(p) = password.as_deref() else {
            return Err("Enter a password.".into());
        };
        if let Some(problem) = chummy_bundle::password_problem(p) {
            return Err(problem);
        }
    }
    let state = app.state::<AppState>();
    if state.secrets.locked() {
        return Err("Unlock Chummy first.".into());
    }
    let handle = app.clone();
    let moved = tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        state.switch_secrets(&handle, access, password.as_ref().map(|p| p.as_str()))
    })
    .await
    .map_err(|e| e.to_string())?;
    changed(&app, &state);
    moved
}
