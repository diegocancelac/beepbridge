//! System notices. The one for a backlog release (SPEC §6.6 rule 5): "Typing 12 scans in 5 s into:
//! window title". It is informative: Cancel is in the tray menu, in the window and on the
//! phone, because desktop notification buttons are not available on every system.
//!
//! The title of the window is shown to the user only; it is never written to a log.
//!
//! The scan log notices (§10.1) come from the core, which decides when there is one.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::{NotificationExt, PermissionState};

use crate::{AppState, i18n};

/// Scans of one release arrive within a few milliseconds of each other: wait a moment so the
/// notice counts all of them.
const GATHER: Duration = Duration::from_millis(700);

/// Releases already announced, by their end time, with the target the notice named.
static ANNOUNCED: Mutex<Option<HashMap<i64, Option<String>>>> = Mutex::new(None);

/// The last scan log notice shown.
static LOG_NOTICE: AtomicU64 = AtomicU64::new(0);

/// Call after every change of the core: shows a new notice about the scan log.
pub async fn scan_log(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(snap) = state.handle.snapshot().await else {
        return;
    };
    let Some(notice) = snap.scan_log.notice else {
        return;
    };
    if LOG_NOTICE.swap(notice.id, Ordering::SeqCst) == notice.id {
        return;
    }
    let lang = i18n::resolve(&snap.settings.language);
    let key = match (notice.failing, notice.rows) {
        (true, 0) => "log.unwritable",
        (true, _) => "log.not_saved",
        (false, _) => "log.recovered",
    };
    let body = i18n::t(lang, key, &[("n", notice.rows.to_string())]);
    show(app, &i18n::t(lang, "app.name", &[]), &body);
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Call after every change of the core: announces releases that have just started, and again
/// when the window in focus changes during the countdown.
pub async fn release_started(app: &AppHandle) {
    if let Some(d) = pass(app).await {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(d).await;
            pass(&app).await;
        });
    }
}

/// One look at the releases. Returns how long to wait before looking again when a release is
/// too young to count its scans.
async fn pass(app: &AppHandle) -> Option<Duration> {
    let state = app.state::<AppState>();
    let snap = state.handle.snapshot().await?;
    let now = now_ms();
    let lang = i18n::resolve(&snap.settings.language);
    let mut wait = None;
    let mut toasts = Vec::new();
    {
        let mut guard = ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner());
        let seen = guard.get_or_insert_with(HashMap::new);
        seen.retain(|due, _| snap.releases.iter().any(|r| r.due == *due));
        for r in &snap.releases {
            if seen.get(&r.due) == Some(&r.target) {
                continue;
            }
            let age = now - r.started;
            if age < GATHER.as_millis() as i64 {
                wait = Some(Duration::from_millis(
                    (GATHER.as_millis() as i64 - age) as u64,
                ));
                continue;
            }
            seen.insert(r.due, r.target.clone());
            let seconds = ((r.due - now).max(0) + 999) / 1000;
            let params = [
                ("n", r.count.to_string()),
                ("phone", r.phone.clone()),
                ("s", seconds.to_string()),
                (
                    "target",
                    r.target
                        .clone()
                        .unwrap_or_else(|| i18n::t(lang, "release.focused_window", &[])),
                ),
            ];
            toasts.push(i18n::t(lang, "release.notice", &params));
        }
    }
    for body in toasts {
        show(app, &i18n::t(lang, "app.name", &[]), &body);
    }
    wait
}

fn show(app: &AppHandle, title: &str, body: &str) {
    let n = app.notification();
    if n.permission_state().ok() != Some(PermissionState::Granted) {
        let _ = n.request_permission();
    }
    if let Err(e) = n.builder().title(title).body(body).show() {
        // The text is not logged: it names the focused window.
        tracing::debug!("notification not shown: {e}");
    }
}
