//! BeepBridge desktop app: a thin Tauri shell around `bb-desktop`.
//!
//! The tray, server, typing queue and injector live in Rust and keep running when the window
//! is closed; closing the window destroys the webview (SPEC P10).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod i18n;
mod links;
mod logs;
mod notify;
mod tray;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bb_desktop::store::{self, Dirs, LinuxBackend, Settings};
use bb_desktop::{Command, Config, Event, Handle};
use tauri::{Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const MAIN_WINDOW: &str = "main";

pub struct AppState {
    pub handle: Handle,
    pub tray_available: bool,
    pub tray: Mutex<Option<tray::Tray>>,
    /// The folder dialog is open: it is BeepBridge's own window, so nothing is typed into it.
    pub folder_dialog: AtomicBool,
}

/// Shows the window, creating it again if it was closed.
pub fn show_window(app: &tauri::AppHandle, section: Option<&str>) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        if let Some(s) = section {
            let _ = w.emit("bb://navigate", s);
        }
        return;
    }
    let url = match section {
        Some(s) => format!("index.html#{s}"),
        None => "index.html".into(),
    };
    let built = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App(url.into()))
        .title("BeepBridge")
        .inner_size(960.0, 680.0)
        .min_inner_size(720.0, 480.0)
        .build();
    if let Err(e) = built {
        tracing::error!("cannot open the window: {e}");
    }
}

/// What closing the window does.
///
/// With a tray the webview is destroyed (SPEC P10): the tray, server and injector live in
/// Rust, and "Open" (or starting the app again) builds a new window. Without a tray the
/// window is the only way back into the app, so it is kept and minimised instead.
#[derive(Debug, PartialEq, Eq)]
enum CloseAction {
    Destroy,
    KeepMinimised,
}

fn close_action(tray_available: bool) -> CloseAction {
    if tray_available {
        CloseAction::Destroy
    } else {
        CloseAction::KeepMinimised
    }
}

/// Whether the desktop shows tray icons. GNOME needs the AppIndicator extension, which
/// registers `org.kde.StatusNotifierWatcher` on the session bus.
fn tray_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::block_on(async {
            let Ok(conn) = zbus::Connection::session().await else {
                return false;
            };
            let Ok(proxy) = zbus::fdo::DBusProxy::new(&conn).await else {
                return false;
            };
            let name = zbus::names::BusName::try_from("org.kde.StatusNotifierWatcher");
            match name {
                Ok(n) => proxy.name_has_owner(n).await.unwrap_or(false),
                Err(_) => false,
            }
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

fn main() {
    let dirs = match Dirs::platform().and_then(|d| d.create().map(|_| d)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("BeepBridge cannot create its settings folder: {e}");
            std::process::exit(1);
        }
    };
    logs::init(&dirs.logs());
    tracing::info!("BeepBridge {} starting", env!("CARGO_PKG_VERSION"));

    let settings: Settings = store::read_json(&dirs.settings()).unwrap_or_default();
    let (token_tx, mut token_rx) = tokio::sync::mpsc::unbounded_channel::<Option<String>>();
    let injector = bb_inject::create(bb_inject::Options {
        preference: match settings.linux_backend {
            LinuxBackend::Auto => bb_inject::Preference::Auto,
            LinuxBackend::X11 => bb_inject::Preference::X11,
            LinuxBackend::Portal => bb_inject::Preference::Portal,
            LinuxBackend::Uinput => bb_inject::Preference::Uinput,
        },
        uinput_layout: settings.uinput_layout.clone(),
        uinput_variant: settings.uinput_variant.clone(),
        portal_restore_token: settings.portal_restore_token.clone(),
        on_portal_token: Box::new(move |t| {
            let _ = token_tx.send(t);
        }),
    });

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_window(app, None);
        }))
        .setup(move |app| {
            let handle = tauri::async_runtime::block_on(bb_desktop::start(Config {
                dirs,
                injector,
                rng: bb_core::rng::SharedRng::os(),
                app_version: env!("CARGO_PKG_VERSION").into(),
                bind: None,
                mdns: None,
                clock: None,
                system_language: i18n::system().into(),
                offset: None,
                log: Default::default(),
                ledger_hook: None,
            }))?;
            // The tray counts as available only when the desktop shows tray icons *and* the
            // icon was really created: closing the window relies on it.
            let tray = match tray::Tray::build(app.handle()) {
                Ok(t) => Some(t),
                Err(e) => {
                    tracing::warn!("tray not available: {e}");
                    None
                }
            };
            app.manage(AppState {
                handle: handle.clone(),
                tray_available: tray.is_some() && tray_available(),
                tray: Mutex::new(tray),
                folder_dialog: AtomicBool::new(false),
            });

            // Forward new Wayland restore tokens to the core, which owns settings.json.
            let h = handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(t) = token_rx.recv().await {
                    h.send(Command::SetPortalToken(t));
                }
            });

            // Core events → window refresh and tray update.
            let app_handle = app.handle().clone();
            let mut events = handle.subscribe();
            tauri::async_runtime::spawn(async move {
                tray::refresh(&app_handle).await;
                notify::scan_log(&app_handle).await;
                loop {
                    match events.recv().await {
                        Ok(Event::Changed) | Ok(Event::Paired(_)) => {
                            let _ = app_handle.emit("bb://changed", ());
                            tray::refresh(&app_handle).await;
                            notify::release_started(&app_handle).await;
                            notify::scan_log(&app_handle).await;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            let _ = app_handle.emit("bb://changed", ());
                        }
                        Err(_) => break,
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            let state = window.state::<AppState>();
            match event {
                WindowEvent::Focused(f) => {
                    let own = *f || state.folder_dialog.load(Ordering::SeqCst);
                    state.handle.set_self_focused(own);
                }
                WindowEvent::CloseRequested { api, .. } => {
                    if close_action(state.tray_available) == CloseAction::KeepMinimised {
                        api.prevent_close();
                        let _ = window.minimize();
                    }
                }
                WindowEvent::Destroyed => state
                    .handle
                    .set_self_focused(state.folder_dialog.load(Ordering::SeqCst)),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::app_info,
            commands::open_pairing,
            commands::close_pairing,
            commands::set_paused,
            commands::cancel_releases,
            commands::revoke_device,
            commands::rename_device,
            commands::save_settings,
            commands::prepare_injector,
            commands::reset_portal_permission,
            commands::detected_layout,
            commands::open_link,
            commands::save_profile,
            commands::delete_profile,
            commands::import_profiles,
            commands::test_profile,
            commands::preview_profile,
            commands::retry_scan_log,
            commands::choose_scan_log_folder,
            commands::default_scan_log_folder,
            commands::open_scan_log_folder,
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(a) => a,
        Err(e) => {
            tracing::error!("BeepBridge failed to start: {e}");
            eprintln!("BeepBridge failed to start: {e}");
            std::process::exit(1);
        }
    };

    app.run(|app, event| {
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                // Last window closed: keep running in the tray.
                api.prevent_exit();
            } else {
                let state = app.state::<AppState>();
                tauri::async_runtime::block_on(state.handle.shutdown());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_destroys_the_window_only_when_a_tray_can_bring_it_back() {
        assert_eq!(close_action(true), CloseAction::Destroy);
        assert_eq!(close_action(false), CloseAction::KeepMinimised);
    }
}
