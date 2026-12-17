//! IPC commands for the window. Each one forwards to the desktop core.

use bb_core::ident::DeviceId;
use bb_desktop::store::Settings;
use bb_desktop::{Command, Snapshot};
use serde::Serialize;
use tauri::State;

use crate::AppState;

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
