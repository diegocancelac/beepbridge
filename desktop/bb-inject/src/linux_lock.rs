//! Screen lock detection on Linux: logind `LockedHint` of the caller's session (SPEC §7).

use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(500);

pub(crate) struct LockWatch {
    conn: Option<zbus::Connection>,
    warned: bool,
}

impl LockWatch {
    pub(crate) fn new() -> Self {
        Self {
            conn: None,
            warned: false,
        }
    }

    /// Queries logind. If logind cannot be asked, reports unlocked and logs once: refusing
    /// every scan on systems without logind would make the app unusable.
    pub(crate) fn locked(&mut self, rt: &tokio::runtime::Runtime) -> bool {
        match rt.block_on(async { tokio::time::timeout(TIMEOUT, self.query()).await }) {
            Ok(Ok(v)) => v,
            other => {
                if !self.warned {
                    tracing::warn!("cannot read logind LockedHint: {other:?}");
                    self.warned = true;
                }
                self.conn = None;
                false
            }
        }
    }

    async fn query(&mut self) -> zbus::Result<bool> {
        if self.conn.is_none() {
            self.conn = Some(zbus::Connection::system().await?);
        }
        let conn = self.conn.as_ref().expect("set above");
        let proxy = zbus::Proxy::new(
            conn,
            "org.freedesktop.login1",
            "/org/freedesktop/login1/session/auto",
            "org.freedesktop.login1.Session",
        )
        .await?;
        proxy.get_property::<bool>("LockedHint").await
    }
}

pub(crate) fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
}
