//! IPC commands for the window. Each one forwards to the desktop core.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use bb_core::ident::DeviceId;
use bb_core::msg::Reason;
use bb_core::profile::Profile;
use bb_desktop::profiles::ProfileError;
use bb_desktop::render::{self, PreviewStep};
use bb_desktop::store::Settings;
use bb_desktop::{Command, Snapshot};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::{AppState, MAIN_WINDOW, i18n};

type Res<T> = Result<T, String>;

#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    tray_available: bool,
    site: &'static str,
    repo: &'static str,
}

#[tauri::command]
pub async fn get_snapshot(state: State<'_, AppState>) -> Res<Snapshot> {
    state
        .handle
        .snapshot()
        .await
        .ok_or_else(|| "core stopped".into())
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        tray_available: state.tray_available,
        site: crate::links::SITE,
        repo: crate::links::REPO,
    }
}

/// Opens one of the About screen links ("site" or "repo") in the system browser.
#[tauri::command]
pub fn open_link(target: String) -> Res<()> {
    crate::links::open(&target)
}

#[tauri::command]
pub fn open_pairing(state: State<'_, AppState>) {
    state.handle.send(Command::OpenPairing);
}

#[tauri::command]
pub fn close_pairing(state: State<'_, AppState>) {
    state.handle.send(Command::ClosePairing);
}

/// "Cancel" of a countdown (the banner and the tray menu): every scan not typed yet goes back
/// to its phone.
#[tauri::command]
pub fn cancel_releases(state: State<'_, AppState>) {
    state.handle.send(Command::CancelReleases);
}

#[tauri::command]
pub fn set_paused(state: State<'_, AppState>, paused: bool) {
    state.handle.send(Command::SetPaused(paused));
}

#[tauri::command]
pub fn revoke_device(state: State<'_, AppState>, id: String) -> Res<()> {
    let id = DeviceId::from_hex(&id).map_err(|e| e.to_string())?;
    state.handle.send(Command::Revoke(id));
    Ok(())
}

#[tauri::command]
pub fn rename_device(state: State<'_, AppState>, id: String, name: String) -> Res<()> {
    let id = DeviceId::from_hex(&id).map_err(|e| e.to_string())?;
    state.handle.send(Command::RenameDevice(id, name));
    Ok(())
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: Settings) {
    state
        .handle
        .send(Command::UpdateSettings(Box::new(settings)));
}

#[tauri::command]
pub fn prepare_injector(state: State<'_, AppState>) {
    state.handle.send(Command::PrepareInjector);
}

#[tauri::command]
pub fn reset_portal_permission(state: State<'_, AppState>) {
    state.handle.send(Command::ResetInjectorPermission);
    state.handle.send(Command::PrepareInjector);
}

/// The keyboard layout the system reports, for the `uinput` setting (empty off Linux).
#[tauri::command]
pub async fn detected_layout() -> String {
    // It asks D-Bus on a runtime of its own, so it must not run on this one.
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "linux")]
        {
            bb_inject::uinput::detect_layout().label()
        }
        #[cfg(not(target_os = "linux"))]
        {
            String::new()
        }
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn save_profile(
    state: State<'_, AppState>,
    profile: Profile,
) -> Result<String, ProfileError> {
    state.handle.save_profile(profile).await
}

#[tauri::command]
pub async fn delete_profile(state: State<'_, AppState>, id: String) -> Result<(), ProfileError> {
    state.handle.delete_profile(id).await
}

#[tauri::command]
pub async fn import_profiles(
    state: State<'_, AppState>,
    json: String,
) -> Result<usize, ProfileError> {
    state.handle.import_profiles(json).await
}

/// "Test in 5 s": types `code` with the saved profile after the delay.
#[tauri::command]
pub async fn test_profile(
    state: State<'_, AppState>,
    id: String,
    code: String,
) -> Result<(), ProfileError> {
    state.handle.test_profile(id, code).await
}

/// What the (possibly unsaved) profile would type for a sample code. Pure: nothing is typed.
#[tauri::command]
pub fn preview_profile(profile: Profile, code: String) -> Result<Vec<PreviewStep>, Reason> {
    render::preview(&profile, &code)
}

/// "Retry now" of the scan log warning.
#[tauri::command]
pub fn retry_scan_log(state: State<'_, AppState>) {
    state.handle.send(Command::RetryScanLog);
}

/// "Choose another folder" for the scan log, with the system's dialog. The window never names
/// a path itself.
#[tauri::command]
pub async fn choose_scan_log_folder(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    let snap = state.handle.snapshot().await.ok_or("core stopped")?;
    let lang = i18n::resolve(&snap.settings.language);
    let mut dialog = app
        .dialog()
        .file()
        .set_title(i18n::t(lang, "log.choose_title", &[]))
        .set_directory(&snap.scan_log.folder);
    let window = app.get_webview_window(MAIN_WINDOW);
    if let Some(w) = &window {
        dialog = dialog.set_parent(w);
    }
    state.folder_dialog.store(true, Ordering::SeqCst);
    state.handle.set_self_focused(true);
    let chosen = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_folder()).await;
    state.folder_dialog.store(false, Ordering::SeqCst);
    let focused = window.is_some_and(|w| w.is_focused().unwrap_or(false));
    state.handle.set_self_focused(focused);
    let chosen = chosen.map_err(|e| e.to_string())?;
    if let Some(path) = chosen.and_then(|p| p.into_path().ok()) {
        state
            .handle
            .send(Command::SetScanLogDir(path.display().to_string()));
    }
    Ok(())
}

/// Back to `Documents/BeepBridge`.
#[tauri::command]
pub fn default_scan_log_folder(state: State<'_, AppState>) {
    state.handle.send(Command::SetScanLogDir(String::new()));
}

/// Opens the scan log folder in the file manager.
#[tauri::command]
pub async fn open_scan_log_folder(state: State<'_, AppState>) -> Res<()> {
    let snap = state.handle.snapshot().await.ok_or("core stopped")?;
    let folder = PathBuf::from(snap.scan_log.folder);
    let default = snap.settings.scan_log_dir.is_empty();
    // A network drive may take long to answer.
    tauri::async_runtime::spawn_blocking(move || {
        if default {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        }
        crate::links::open_folder(&folder)
    })
    .await
    .map_err(|e| e.to_string())?
}
