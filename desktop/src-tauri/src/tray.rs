//! Tray icon and menu (SPEC §11.2). The icon images are derived from the app logo at run
//! time: normal, greyed when paused or unable to type, and with an amber dot when attention
//! is needed.

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager};

use bb_core::msg::Typing;
use bb_desktop::Command;

use crate::{AppState, i18n, show_window};

const LOGO: &[u8] = include_bytes!("../icons/32x32.png");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Normal,
    Grey,
    Attention,
}

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem<tauri::Wry>,
    toggle: MenuItem<tauri::Wry>,
    cancel: MenuItem<tauri::Wry>,
    pair: MenuItem<tauri::Wry>,
    open: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
    paused: bool,
    look: Option<Look>,
}

fn image(look: Look) -> Image<'static> {
    let base = Image::from_bytes(LOGO).expect("bundled logo is a valid PNG");
    let (w, h) = (base.width(), base.height());
    let mut rgba = base.rgba().to_vec();
    match look {
        Look::Normal => {}
        Look::Grey => {
            for px in rgba.as_chunks_mut::<4>().0 {
                let y =
                    (u32::from(px[0]) * 30 + u32::from(px[1]) * 59 + u32::from(px[2]) * 11) / 100;
                px[0] = y as u8;
                px[1] = y as u8;
                px[2] = y as u8;
            }
        }
        Look::Attention => {
            // Amber #FBAF37 dot in the bottom-right corner.
            let r = (w.min(h) as f32) * 0.22;
            let (cx, cy) = (w as f32 - r - 0.5, h as f32 - r - 0.5);
            for y in 0..h {
                for x in 0..w {
                    let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                    if d <= r {
                        let i = ((y * w + x) * 4) as usize;
                        rgba[i..i + 4].copy_from_slice(&[0xfb, 0xaf, 0x37, 0xff]);
                    }
                }
            }
        }
    }
    Image::new_owned(rgba, w, h)
}

impl Tray {
    pub fn build(app: &AppHandle) -> tauri::Result<Self> {
        let status = MenuItem::with_id(app, "status", "BeepBridge", false, None::<&str>)?;
        let toggle = MenuItem::with_id(app, "toggle", "Pause", true, None::<&str>)?;
        let cancel = MenuItem::with_id(app, "cancel", "Cancel", false, None::<&str>)?;
        let pair = MenuItem::with_id(app, "pair", "Pair", true, None::<&str>)?;
        let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
        let menu = Menu::with_items(
            app,
            &[
                &status,
                &PredefinedMenuItem::separator(app)?,
                &toggle,
                &cancel,
                &pair,
                &open,
                &PredefinedMenuItem::separator(app)?,
                &quit,
            ],
        )?;
        let icon = TrayIconBuilder::with_id("main")
            .icon(image(Look::Normal))
            .tooltip("BeepBridge")
            .menu(&menu)
            .show_menu_on_left_click(true)
            .on_menu_event(|app, ev| on_menu(app, ev.id().as_ref()))
            .build(app)?;
        Ok(Self {
            icon,
            status,
            toggle,
            cancel,
            pair,
            open,
            quit,
            paused: false,
            look: None,
        })
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    let state = app.state::<AppState>();
    match id {
        "toggle" => {
            let paused = state
                .tray
                .lock()
                .ok()
                .and_then(|t| t.as_ref().map(|t| t.paused))
                .unwrap_or(false);
            state.handle.send(Command::SetPaused(!paused));
        }
        "cancel" => state.handle.send(Command::CancelReleases),
        "pair" => {
            state.handle.send(Command::OpenPairing);
            show_window(app, Some("phones"));
        }
        "open" => show_window(app, None),
        "quit" => app.exit(0),
        _ => {}
    }
}

/// Updates texts and icon from a fresh snapshot.
pub async fn refresh(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(snap) = state.handle.snapshot().await else {
        return;
    };
    let lang = i18n::resolve(&snap.settings.language);
    let connected = snap.phones.iter().filter(|p| p.connected).count();
    // Nothing being typed is the more urgent news; otherwise a log that is not saved.
    let log = snap
        .scan_log
        .error
        .as_ref()
        .map(|_| match snap.scan_log.pending {
            0 => i18n::t(lang, "log.unwritable", &[]),
            n => i18n::t(lang, "log.not_saved", &[("n", n.to_string())]),
        });
    let status = match snap.typing {
        Typing::Unavailable => i18n::t(
            lang,
            "tray.unavailable",
            &[(
                "reason",
                i18n::t(
                    lang,
                    &format!(
                        "reason.{}",
                        snap.reason.map(|r| r.as_str()).unwrap_or("other")
                    ),
                    &[],
                ),
            )],
        ),
        Typing::Paused => i18n::t(lang, "tray.paused", &[]),
        Typing::Armed if connected == 0 => i18n::t(lang, "tray.idle", &[]),
        Typing::Armed => i18n::t(lang, "tray.connected", &[("n", connected.to_string())]),
    };
    let failing = log.is_some();
    let status = match log {
        Some(log) if snap.typing != Typing::Unavailable => log,
        _ => status,
    };
    let counting = !snap.releases.is_empty();
    let attention = snap.typing == Typing::Unavailable || failing || counting;
    let look = if attention || !snap.uncertain.is_empty() {
        Look::Attention
    } else if snap.typing == Typing::Paused {
        Look::Grey
    } else {
        Look::Normal
    };
    let paused = snap.typing == Typing::Paused;
    let Ok(mut guard) = state.tray.lock() else {
        return;
    };
    let Some(tray) = guard.as_mut() else {
        return;
    };
    let _ = tray.status.set_text(&status);
    let _ = tray.toggle.set_text(i18n::t(
        lang,
        if paused { "tray.resume" } else { "tray.pause" },
        &[],
    ));
    let _ = tray
        .toggle
        .set_enabled(snap.typing != Typing::Unavailable || paused);
    let _ = tray
        .cancel
        .set_text(i18n::t(lang, "tray.cancel_typing", &[]));
    let _ = tray.cancel.set_enabled(counting);
    let _ = tray.pair.set_text(i18n::t(lang, "tray.pair", &[]));
    let _ = tray.open.set_text(i18n::t(lang, "tray.open", &[]));
    let _ = tray.quit.set_text(i18n::t(lang, "tray.quit", &[]));
    let _ = tray
        .icon
        .set_tooltip(Some(format!("BeepBridge — {status}")));
    if tray.look != Some(look) {
        let _ = tray.icon.set_icon(Some(image(look)));
        tray.look = Some(look);
    }
    tray.paused = paused;
}
