//! Wayland backend: xdg-desktop-portal RemoteDesktop via `ashpd` (SPEC §7).
//!
//! Requests a keyboard device with `persist_mode = 2` and stores the restore token, so later
//! starts reuse the permission without a dialog. Text is sent as keysyms (Unicode keysyms
//! for characters outside Latin-1). Wayland exposes no focused window and no modifier state,
//! so those checks are not available here; the screen lock comes from logind.

use std::thread::sleep;
use std::time::Duration;

use ashpd::desktop::remote_desktop::{
    DeviceType, KeyState, NotifyKeyboardKeysymOptions, RemoteDesktop, SelectDevicesOptions,
    StartOptions,
};
use ashpd::desktop::{CreateSessionOptions, PersistMode, Session};

use crate::keys::char_keysym;
use crate::linux_lock::{LockWatch, runtime};
use crate::{Action, BackendKind, InjectError, Injector, Modifier, Unavailable};

struct Active {
    proxy: RemoteDesktop,
    session: Session<RemoteDesktop>,
}

pub struct PortalInjector {
    rt: tokio::runtime::Runtime,
    active: Option<Active>,
    token: Option<String>,
    on_token: Box<dyn FnMut(Option<String>) + Send>,
    refused: Option<Unavailable>,
    lock: LockWatch,
}

impl PortalInjector {
    pub fn new(token: Option<String>, on_token: Box<dyn FnMut(Option<String>) + Send>) -> Self {
        Self {
            rt: runtime(),
            active: None,
            token,
            on_token,
            refused: None,
            lock: LockWatch::new(),
        }
    }

    /// Forgets the stored permission; the next `prepare` shows the dialog again.
    pub fn reset_permission(&mut self) {
        self.close();
        self.token = None;
        (self.on_token)(None);
    }

    fn close(&mut self) {
        if let Some(a) = self.active.take() {
            let _ = self.rt.block_on(a.session.close());
        }
    }

    async fn start(token: Option<&str>) -> Result<(Active, Option<String>), Unavailable> {
        let proxy = RemoteDesktop::new().await.map_err(|e| {
            tracing::warn!("RemoteDesktop portal unavailable: {e}");
            Unavailable::NoBackend
        })?;
        let session = proxy
            .create_session(CreateSessionOptions::default())
            .await
            .map_err(|e| {
                tracing::warn!("RemoteDesktop create_session failed: {e}");
                Unavailable::NoBackend
            })?;
        proxy
            .select_devices(
                &session,
                SelectDevicesOptions::default()
                    .set_devices(DeviceType::KEYBOARD)
                    .set_persist_mode(PersistMode::ExplicitlyRevoked)
                    .set_restore_token(token),
            )
            .await
            .map_err(|e| {
                tracing::warn!("RemoteDesktop select_devices failed: {e}");
                Unavailable::NoBackend
            })?;
        let selected = proxy
            .start(&session, None, StartOptions::default())
            .await
            .and_then(|r| r.response())
            .map_err(|e| {
                tracing::info!("RemoteDesktop start refused: {e}");
                Unavailable::PermissionMissing
            })?;
        if !selected.devices().contains(DeviceType::KEYBOARD) {
            return Err(Unavailable::PermissionMissing);
        }
        let new_token = selected.restore_token().map(str::to_owned);
        Ok((Active { proxy, session }, new_token))
    }

    fn key(&mut self, keysym: u32, pressed: bool) -> Result<(), InjectError> {
        let a = self
            .active
            .as_ref()
            .ok_or_else(|| InjectError("portal session not started".into()))?;
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        let r = self.rt.block_on(a.proxy.notify_keyboard_keysym(
            &a.session,
            keysym as i32,
            state,
            NotifyKeyboardKeysymOptions::default(),
        ));
        if let Err(e) = r {
            // The session is gone (revoked or closed): force a new prepare.
            self.active = None;
            return Err(InjectError(format!("portal: {e}")));
        }
        Ok(())
    }

    fn tap(&mut self, keysym: u32, mods: &[Modifier]) -> Result<(), InjectError> {
        for m in mods {
            self.key(m.keysym(), true)?;
        }
        let r = self.key(keysym, true).and_then(|_| self.key(keysym, false));
        for m in mods.iter().rev() {
            let _ = self.key(m.keysym(), false);
        }
        r
    }
}

impl Drop for PortalInjector {
    fn drop(&mut self) {
        self.close();
    }
}

impl Injector for PortalInjector {
    fn kind(&self) -> BackendKind {
        BackendKind::Portal
    }

    fn prepare(&mut self) -> Result<(), Unavailable> {
        if self.active.is_some() {
            return Ok(());
        }
        let token = self.token.clone();
        match self.rt.block_on(Self::start(token.as_deref())) {
            Ok((active, new_token)) => {
                self.active = Some(active);
                self.refused = None;
                if new_token != self.token {
                    self.token = new_token.clone();
                    (self.on_token)(new_token);
                }
                Ok(())
            }
            Err(e) => {
                self.refused = Some(e);
                Err(e)
            }
        }
    }

    fn ready(&mut self) -> Result<(), Unavailable> {
        if self.active.is_some() {
            Ok(())
        } else {
            Err(self.refused.unwrap_or(Unavailable::PermissionMissing))
        }
    }

    fn screen_locked(&mut self) -> bool {
        self.lock.locked(&self.rt)
    }

    fn type_actions(&mut self, actions: &[Action], char_delay_ms: u32) -> Result<(), InjectError> {
        let delay = Duration::from_millis(u64::from(char_delay_ms));
        for a in actions {
            match a {
                Action::Text(t) => {
                    for c in t.chars() {
                        self.tap(char_keysym(c), &[])?;
                        if !delay.is_zero() {
                            sleep(delay);
                        }
                    }
                }
                Action::Key { key, mods } => self.tap(key.keysym(), mods)?,
                Action::Delay(ms) => sleep(Duration::from_millis(u64::from(*ms))),
            }
        }
        Ok(())
    }
}
