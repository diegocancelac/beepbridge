//! The hub: one task that owns the desktop state (sessions, typing queue, pairing window,
//! devices, settings) and takes every decision. Connections, the typing thread and the UI
//! talk to it through channels, so there are no locks around the queue.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bb_core::ident::{DeviceId, KEY_LEN, StaticKey};
use bb_core::ledger::Lookup;
use bb_core::msg::{
    Ack, Hello, MAX_TARGET_CHARS, PROTOCOL_VERSION, PcMsg, PcState, PhoneMsg, Reason, Scan, Status,
    SyncItem, Typing, Welcome, error_code,
};
use bb_core::noise::PeerInfo;
use bb_core::pair_uri::{self, PairUri};
use bb_core::profile::{Profile, ProfileSet};
use bb_core::rng::SharedRng;
use bb_core::time::{parse_rfc3339, rfc3339_utc};
use bb_inject::{BackendKind, Injector, Unavailable};
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::conn::{self, ConnCtx, PairTicket};
use crate::ledger::{Ledger, LedgerError};
use crate::localtime::{self, Offset};
use crate::net::{is_private, local_addresses};
use crate::profiles::{ProfileError, Profiles};
use crate::render;
use crate::scanlog::{self, IoHook, LogError, LogReport, LogWriter};
use crate::store::{self, Devices, Dirs, Settings};
use crate::typist::{self, Clock, FocusRead, Job, Outcome, ScanControl, Typist, TypistEvent};
use crate::watch::Watch;

/// Global FIFO limit (SPEC §6.7).
pub const QUEUE_LIMIT: usize = 200;
/// Pairing window (SPEC §5.2).
pub const PAIRING_WINDOW_MS: i64 = 5 * 60 * 1000;
pub const PAIRING_MAX_FAILURES: u32 = 3;
const RECENT_LIMIT: usize = 50;
/// Handed back releases remembered per phone (SPEC §6.6 rule 5). Bounded by number and not by
/// time: what still arrives of one can take as long as the disk takes.
const RETURNED_LIMIT: usize = 32;
/// A scan log that stays broken is notified again after this long.
const LOG_NOTICE_AGAIN_MS: i64 = 15 * 60 * 1000;
const PURGE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// Housekeeping period. A release re-reads the focused window every second tick.
const TICK: Duration = Duration::from_millis(250);
/// Allow a transient focus read failure to recover over the next housekeeping ticks.
const FOCUS_RETRY: Duration = Duration::from_millis(350);

/// Messages for a connection task.
#[derive(Debug)]
pub enum ToConn {
    Send(PcMsg),
    /// Send this (if any) and close.
    Close(Option<PcMsg>),
}

/// Messages from connection tasks.
pub enum FromConn {
    PairStart {
        conn: u64,
        reply: oneshot::Sender<Option<PairTicket>>,
    },
    PairDone {
        conn: u64,
        attempted: bool,
        result: Option<([u8; KEY_LEN], PeerInfo)>,
        reply: oneshot::Sender<bool>,
    },
    IsPaired {
        public: [u8; KEY_LEN],
        reply: oneshot::Sender<bool>,
    },
    Attach {
        conn: u64,
        device: DeviceId,
        public: [u8; KEY_LEN],
        tx: mpsc::UnboundedSender<ToConn>,
        /// [`Watch::jumps`] when the connection was attached.
        jumps: u64,
    },
    Msg {
        conn: u64,
        device: DeviceId,
        msg: PhoneMsg,
    },
    Detach {
        conn: u64,
        device: DeviceId,
    },
}

/// Commands from the UI shell.
pub enum Command {
    Snapshot(oneshot::Sender<Snapshot>),
    OpenPairing,
    ClosePairing,
    SetPaused(bool),
    Revoke(DeviceId),
    RenameDevice(DeviceId, String),
    UpdateSettings(Box<Settings>),
    PrepareInjector,
    /// Forget the Wayland permission; the next prepare shows the system dialog again.
    ResetInjectorPermission,
    /// Creates (empty `id`) or replaces a profile; replies with its id.
    SaveProfile(Box<Profile>, oneshot::Sender<Result<String, ProfileError>>),
    DeleteProfile(String, oneshot::Sender<Result<(), ProfileError>>),
    /// Imports a profile, a list of profiles or a profile set from JSON text.
    ImportProfiles(String, oneshot::Sender<Result<usize, ProfileError>>),
    /// "Test in 5 s": types `code` rendered with the profile once the delay is over.
    TestProfile(String, String, oneshot::Sender<Result<(), ProfileError>>),
    /// Cancels every release that is counting down or waiting to be typed (the tray menu and
    /// the banner). What is already being typed is not interrupted.
    CancelReleases,
    /// "Retry now" of the scan log warning.
    RetryScanLog,
    /// "Choose another folder"; empty goes back to the default one.
    SetScanLogDir(String),
    /// The injector produced a new Wayland restore token (or cleared it).
    SetPortalToken(Option<String>),
    Shutdown(oneshot::Sender<()>),
}

/// Something changed; the UI should refresh its snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Changed,
    /// A pairing finished with this device name.
    Paired(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct PhoneView {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub fingerprint: String,
    pub connected: bool,
    pub paired_at: i64,
    pub last_seen: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairingView {
    pub code: String,
    pub code_display: String,
    pub uri: String,
    pub qr_svg: String,
    pub addresses: Vec<String>,
    pub port: u16,
    pub name: String,
    pub expires_at: i64,
    pub failures: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanView {
    pub phone: String,
    pub device_id: String,
    pub seq: u64,
    pub status: Status,
    pub reason: Option<Reason>,
    /// The code. Kept in memory only; the UI masks it until clicked.
    pub code: Option<String>,
    pub at: i64,
}

/// Everything the window shows.
#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub name: String,
    pub fingerprint: String,
    pub port: u16,
    pub addresses: Vec<String>,
    pub typing: Typing,
    pub reason: Option<Reason>,
    pub queue: u32,
    pub backend: &'static str,
    pub wayland: bool,
    pub phones: Vec<PhoneView>,
    pub pairing: Option<PairingView>,
    /// `paired:<name>`, `too_many_attempts` or `expired` after the window closed.
    pub pairing_result: Option<String>,
    pub recent: Vec<ScanView>,
    pub uncertain: Vec<ScanView>,
    pub settings: Settings,
    pub warnings: Vec<String>,
    pub profiles: ProfileSet,
    pub profile_test: Option<ProfileTestView>,
    /// Backlog releases counting down, oldest first.
    pub releases: Vec<ReleaseView>,
    pub scan_log: ScanLogView,
}

/// The CSV scan log as the window and the tray show it (SPEC §10.1).
#[derive(Debug, Clone, Serialize)]
pub struct ScanLogView {
    pub enabled: bool,
    pub folder: String,
    /// Rows typed and not written yet.
    pub pending: usize,
    pub error: Option<LogError>,
    /// The latest thing to tell the user with a system notification.
    pub notice: Option<LogNotice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogNotice {
    /// Goes up with every notice, so that each one is shown once.
    pub id: u64,
    /// `true`: the log cannot be written and `rows` wait. `false`: it recovered and `rows`
    /// were written.
    pub failing: bool,
    pub rows: usize,
}

/// A backlog release that has not started typing yet (SPEC §6.6).
#[derive(Debug, Clone, Serialize)]
pub struct ReleaseView {
    pub phone: String,
    pub count: usize,
    /// When the countdown started and when typing starts, in ms since the epoch.
    pub started: i64,
    pub due: i64,
    /// Title of the window that has focus now, if the OS says. Local only: it is not logged.
    pub target: Option<String>,
}

/// State of the editor's "Test in 5 s".
#[derive(Debug, Clone, Serialize)]
pub struct ProfileTestView {
    /// `waiting`, `typing`, `typed`, `failed` or `refused`.
    pub state: &'static str,
    pub reason: Option<Reason>,
    /// When the test types (or typed), in ms since the epoch.
    pub due: i64,
}

/// Seconds between pressing "Test" and the keystrokes, so the user can focus the target.
pub const PROFILE_TEST_DELAY_MS: i64 = 5_000;
const PROFILE_TEST_SHOWN_MS: i64 = 15_000;

struct PendingTest {
    due: i64,
    rendered: render::Rendered,
}

/// Start-up configuration.
pub struct Config {
    pub dirs: Dirs,
    pub injector: Box<dyn Injector>,
    pub rng: SharedRng,
    pub app_version: String,
    /// Bind address; `None` binds all interfaces on the configured port range.
    pub bind: Option<SocketAddr>,
    /// Override the mDNS setting (tests turn it off).
    pub mdns: Option<bool>,
    pub clock: Option<Clock>,
    /// `en` or `es`, the language of the system, for what follows it (the CSV separator).
    pub system_language: String,
    /// Local time zone of the scan log; `None` is the system's.
    pub offset: Option<Offset>,
    pub log: LogOptions,
    /// Runs before each new scan is recorded in the ledger. Tests use it to stand for a slow
    /// disk.
    pub ledger_hook: Option<IoHook>,
}

/// Timings of the scan log writer, which tests shorten.
#[derive(Clone)]
pub struct LogOptions {
    pub retry: Duration,
    pub stall: Duration,
    /// Runs before each access to the log folder.
    pub hook: Option<IoHook>,
}

impl Default for LogOptions {
    fn default() -> Self {
        Self {
            retry: scanlog::RETRY,
            stall: scanlog::STALL,
            hook: None,
        }
    }
}

/// Handle to a running desktop core.
#[derive(Clone)]
pub struct Handle {
    cmd: mpsc::UnboundedSender<Command>,
    events: broadcast::Sender<Event>,
    self_focused: Arc<AtomicBool>,
    pub local_addr: SocketAddr,
}

impl Handle {
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub async fn snapshot(&self) -> Option<Snapshot> {
        let (tx, rx) = oneshot::channel();
        self.cmd.send(Command::Snapshot(tx)).ok()?;
        rx.await.ok()
    }

    pub fn send(&self, c: Command) {
        let _ = self.cmd.send(c);
    }

    /// The shell reports whether a BeepBridge window has keyboard focus (SPEC P6).
    pub fn set_self_focused(&self, focused: bool) {
        self.self_focused.store(focused, Ordering::SeqCst);
    }

    async fn ask<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<T, ProfileError>>) -> Command,
    ) -> Result<T, ProfileError> {
        let (tx, rx) = oneshot::channel();
        self.cmd
            .send(make(tx))
            .map_err(|_| ProfileError::Io("core stopped".into()))?;
        rx.await
            .map_err(|_| ProfileError::Io("core stopped".into()))?
    }

    pub async fn save_profile(&self, p: Profile) -> Result<String, ProfileError> {
        self.ask(|tx| Command::SaveProfile(Box::new(p), tx)).await
    }

    pub async fn delete_profile(&self, id: String) -> Result<(), ProfileError> {
        self.ask(|tx| Command::DeleteProfile(id, tx)).await
    }

    pub async fn import_profiles(&self, json: String) -> Result<usize, ProfileError> {
        self.ask(|tx| Command::ImportProfiles(json, tx)).await
    }

    pub async fn test_profile(&self, id: String, code: String) -> Result<(), ProfileError> {
        self.ask(|tx| Command::TestProfile(id, code, tx)).await
    }

    pub async fn shutdown(&self) {
        let (tx, rx) = oneshot::channel();
        if self.cmd.send(Command::Shutdown(tx)).is_ok() {
            let _ = rx.await;
        }
    }
}

struct Session {
    conn: u64,
    tx: mpsc::UnboundedSender<ToConn>,
    hello: bool,
}

struct Queued {
    device: DeviceId,
    seq: u64,
    rendered: render::Rendered,
    code: String,
    /// What the scan log will say, if it is on when the scan is typed.
    row: Option<String>,
    /// The release it came with, if any.
    release: Option<String>,
    /// Focused window it must be typed into (set when its countdown ends).
    expect_focus: Option<String>,
}

struct Inflight {
    scan: Queued,
    control: Arc<ScanControl>,
}

/// A backlog release collecting scans and counting down (SPEC §6.6 rule 5).
struct Release {
    id: String,
    device: DeviceId,
    started: i64,
    deadline: i64,
    focus_retry_until: Option<Instant>,
    scans: Vec<Queued>,
    /// The target the phone was last told about; `None` before the first focus read.
    shown: Option<Option<String>>,
}

/// The releases handed back, per phone, with why. One is never opened again: what still
/// arrives with its ID goes back for the same reason. The oldest is forgotten first.
#[derive(Default)]
struct Returned(HashMap<DeviceId, VecDeque<(String, Reason)>>);

impl Returned {
    /// The first reason stays.
    fn add(&mut self, device: DeviceId, id: &str, reason: Reason) {
        let list = self.0.entry(device).or_default();
        if list.iter().any(|(r, _)| r == id) {
            return;
        }
        if list.len() == RETURNED_LIMIT {
            list.pop_front();
        }
        list.push_back((id.to_owned(), reason));
    }

    fn reason(&self, device: &DeviceId, id: &str) -> Option<Reason> {
        let list = self.0.get(device)?;
        list.iter()
            .find(|(r, _)| r == id)
            .map(|(_, reason)| *reason)
    }

    fn forget(&mut self, device: &DeviceId) {
        self.0.remove(device);
    }
}

struct Pairing {
    code: String,
    expires_at: i64,
    failures: u32,
    active_conn: Option<u64>,
    addresses: Vec<IpAddr>,
}

struct Hub {
    dirs: Dirs,
    settings: Settings,
    devices: Devices,
    profiles: Profiles,
    pending_test: Option<PendingTest>,
    /// Stops the profile tests handed to the typist, oldest first.
    test_controls: VecDeque<Arc<ScanControl>>,
    profile_test: Option<ProfileTestView>,
    key: StaticKey,
    rng: SharedRng,
    ledger: Arc<Mutex<Ledger>>,
    ledger_hook: Option<IoHook>,
    sessions: HashMap<DeviceId, Session>,
    queue: VecDeque<Queued>,
    inflight: Option<Inflight>,
    releases: Vec<Release>,
    returned: Returned,
    /// Last focus read, refreshed while a countdown runs.
    focus: FocusRead,
    focus_pending: bool,
    ticks: u64,
    paused: bool,
    availability: Result<(), Unavailable>,
    backend: BackendKind,
    pairing: Option<Pairing>,
    pairing_result: Option<String>,
    recent: VecDeque<ScanView>,
    typist: Typist,
    port: u16,
    events: broadcast::Sender<Event>,
    app_version: String,
    last_state: Option<PcState>,
    clock: Clock,
    watch: Arc<Watch>,
    mdns: Option<crate::mdns::Advertiser>,
    mdns_wanted: bool,
    system_language: String,
    offset: Offset,
    log: LogWriter,
    log_stall: Duration,
    log_error: Option<LogError>,
    /// Rows written while the log was failing, for the "recovered" notice.
    log_recovered: usize,
    /// When the failure was last notified.
    log_notified_at: i64,
    log_notice: Option<LogNotice>,
}

/// Where and how the log is written with these settings.
fn log_target(dirs: &Dirs, settings: &Settings, system_language: &str) -> scanlog::Target {
    let chosen = !settings.scan_log_dir.is_empty();
    scanlog::Target {
        enabled: settings.scan_log_enabled,
        dir: if chosen {
            PathBuf::from(&settings.scan_log_dir)
        } else {
            dirs.default_scan_log()
        },
        create_dir: !chosen,
        separator: settings.separator(system_language),
        guard: settings.csv_formula_guard,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

async fn bind(settings: &Settings, bind: Option<SocketAddr>) -> std::io::Result<TcpListener> {
    if let Some(addr) = bind {
        return TcpListener::bind(addr).await;
    }
    let mut last = None;
    for p in settings.port..settings.port.saturating_add(10) {
        match TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), p)).await {
            Ok(l) => return Ok(l),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::ErrorKind::AddrInUse.into()))
}

/// Starts the desktop core: loads state, recovers the ledger, binds the server and spawns the
/// hub and the typing thread.
pub async fn start(cfg: Config) -> std::io::Result<Handle> {
    let clock: Clock = cfg.clock.unwrap_or_else(|| Arc::new(now_ms));
    cfg.dirs.create()?;
    let mut settings: Settings = store::read_json(&cfg.dirs.settings())?;
    settings.clamp();
    let devices: Devices = store::read_json(&cfg.dirs.devices())?;
    let profiles = Profiles::load(cfg.dirs.profiles())?;
    let key = store::load_or_create_identity(&cfg.dirs.identity(), &cfg.rng)?;
    let mut ledger = Ledger::open(&cfg.dirs.ledger()).map_err(std::io::Error::other)?;
    let recovered = ledger
        .recover_on_start(clock())
        .map_err(std::io::Error::other)?;
    if recovered > 0 {
        tracing::warn!("{recovered} ledger entries recovered after an unclean stop");
    }
    if let Err(e) = ledger.set_logging(settings.scan_log_enabled) {
        tracing::error!("cannot drop the pending scan log rows: {e}");
    }
    if let Err(e) = ledger.purge(clock()) {
        tracing::error!("ledger purge failed: {e}");
    }
    let ledger = Arc::new(Mutex::new(ledger));

    let listener = bind(&settings, cfg.bind).await?;
    let local_addr = listener.local_addr()?;

    let (ev_tx, _) = broadcast::channel(64);
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (conn_tx, conn_rx) = mpsc::unbounded_channel();
    let (typ_tx, typ_rx) = mpsc::unbounded_channel();
    let self_focused = Arc::new(AtomicBool::new(false));
    let backend = cfg.injector.kind();
    let offset = cfg.offset.unwrap_or_else(localtime::system);
    // Before the typing thread: what is pending now is what an earlier run left.
    let (log_tx, log_rx) = mpsc::unbounded_channel();
    let log = LogWriter::start(
        scanlog::Params {
            ledger: ledger.clone(),
            events: log_tx,
            retry: cfg.log.retry,
            hook: cfg.log.hook,
        },
        log_target(&cfg.dirs, &settings, &cfg.system_language),
    );
    let watch = Arc::new(Watch::new(clock.clone()));
    let typist = Typist::spawn(
        cfg.injector,
        ledger.clone(),
        self_focused.clone(),
        typ_tx,
        watch.clone(),
        offset.clone(),
    );
    typist.prepare();

    let mdns_wanted = cfg.mdns.unwrap_or(settings.mdns);
    let mut hub = Hub {
        dirs: cfg.dirs,
        settings,
        devices,
        profiles,
        pending_test: None,
        test_controls: VecDeque::new(),
        profile_test: None,
        key: key.clone(),
        rng: cfg.rng.clone(),
        ledger,
        ledger_hook: cfg.ledger_hook,
        sessions: HashMap::new(),
        queue: VecDeque::new(),
        inflight: None,
        releases: Vec::new(),
        returned: Returned::default(),
        focus: FocusRead::default(),
        focus_pending: false,
        ticks: 0,
        paused: false,
        availability: Err(Unavailable::PermissionMissing),
        backend,
        pairing: None,
        pairing_result: None,
        recent: VecDeque::new(),
        typist,
        port: local_addr.port(),
        events: ev_tx.clone(),
        app_version: cfg.app_version,
        last_state: None,
        clock,
        watch: watch.clone(),
        mdns: None,
        mdns_wanted,
        system_language: cfg.system_language,
        offset,
        log,
        log_stall: cfg.log.stall,
        log_error: None,
        log_recovered: 0,
        log_notified_at: 0,
        log_notice: None,
    };
    hub.update_mdns();

    // Accept loop.
    let allow_public = Arc::new(AtomicBool::new(hub.settings.allow_public));
    let allow = allow_public.clone();
    let next_id = Arc::new(AtomicU64::new(1));
    let conn_hub = conn_tx.clone();
    let rng = cfg.rng.clone();
    tokio::spawn(async move {
        loop {
            let (stream, peer) = match listener.accept().await {
                Ok(x) => x,
                Err(e) => {
                    tracing::warn!("accept failed: {e}");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            };
            if !allow.load(Ordering::Relaxed) && !is_private(peer.ip()) {
                tracing::info!("dropping connection from a non-private address");
                continue;
            }
            let ctx = ConnCtx {
                id: next_id.fetch_add(1, Ordering::Relaxed),
                peer,
                key: key.clone(),
                rng: rng.clone(),
                hub: conn_hub.clone(),
                watch: watch.clone(),
            };
            tokio::spawn(conn::handle(stream, ctx));
        }
    });

    tokio::spawn(async move {
        hub.run(cmd_rx, conn_rx, typ_rx, log_rx, allow_public).await;
    });

    Ok(Handle {
        cmd: cmd_tx,
        events: ev_tx,
        self_focused,
        local_addr,
    })
}

impl Hub {
    async fn run(
        &mut self,
        mut cmd: mpsc::UnboundedReceiver<Command>,
        mut conns: mpsc::UnboundedReceiver<FromConn>,
        mut typist: mpsc::UnboundedReceiver<TypistEvent>,
        mut log: mpsc::UnboundedReceiver<LogReport>,
        allow_public: Arc<AtomicBool>,
    ) {
        let mut tick = tokio::time::interval(TICK);
        let mut purge = tokio::time::interval(PURGE_EVERY);
        purge.tick().await;
        loop {
            // Each branch looks at the clock before anything else: what woke the loop may be
            // older than a sleep of the PC.
            tokio::select! {
                Some(c) = cmd.recv() => {
                    self.look_at_the_clock();
                    if let Command::Shutdown(done) = c {
                        self.shutdown();
                        let _ = done.send(());
                        return;
                    }
                    self.on_command(c);
                    allow_public.store(self.settings.allow_public, Ordering::Relaxed);
                }
                Some(m) = conns.recv() => {
                    self.look_at_the_clock();
                    self.on_conn(m);
                }
                Some(e) = typist.recv() => {
                    self.look_at_the_clock();
                    self.on_typist(e);
                }
                Some(r) = log.recv() => {
                    self.look_at_the_clock();
                    self.on_log(r);
                }
                _ = tick.tick() => {
                    self.look_at_the_clock();
                    self.on_tick();
                }
                _ = purge.tick() => {
                    self.look_at_the_clock();
                    if let Err(e) = self.ledger.lock().unwrap_or_else(|e| e.into_inner()).purge((self.clock)()) {
                        tracing::error!("ledger purge failed: {e}");
                    }
                }
                else => return,
            }
        }
    }

    /// The wall clock jumped: the PC slept, or its clock was set (SPEC §6.6 rule 8). What was
    /// waiting to be typed all goes back, as a window that changed, which the phone never
    /// sends again by itself. The connections are dropped with what they still carry: each
    /// phone connects again and asks what became of its scans.
    fn look_at_the_clock(&mut self) {
        if !self.watch.look() {
            return;
        }
        tracing::warn!("the clock jumped: handing back what was waiting to be typed");
        let reason = Reason::FocusChanged;
        if let Some(inflight) = &self.inflight {
            inflight.control.stop(reason);
        }
        for test in &self.test_controls {
            test.stop(reason);
        }
        if self.pending_test.take().is_some() {
            self.profile_test = Some(ProfileTestView {
                state: "refused",
                reason: Some(reason),
                due: (self.clock)(),
            });
        }
        self.defer_queue(reason);
        for (_, s) in self.sessions.drain() {
            let _ = s.tx.send(ToConn::Close(None));
        }
        self.changed();
    }

    fn changed(&mut self) {
        let _ = self.events.send(Event::Changed);
        self.broadcast_state();
    }

    // ----- state -----------------------------------------------------------------------

    fn state(&self) -> PcState {
        let (typing, reason) = match (self.availability, self.paused) {
            (Err(u), _) => (Typing::Unavailable, Some(typist::unavailable_reason(u))),
            (Ok(()), true) => (Typing::Paused, Some(Reason::Paused)),
            (Ok(()), false) => (Typing::Armed, None),
        };
        PcState {
            typing,
            reason,
            queue: self.pending_total() as u32,
            // While a countdown runs, where the scans would go if it ended now.
            target: if self.releases.is_empty() {
                None
            } else {
                self.focus.title.clone()
            },
            warnings: self
                .log_error
                .iter()
                .map(|_| "scan_log_failing".to_owned())
                .collect(),
        }
    }

    /// Scans accepted and not typed yet: the FIFO, the one being typed and the releases
    /// still counting down.
    fn pending_total(&self) -> usize {
        self.queue.len()
            + usize::from(self.inflight.is_some())
            + self.releases.iter().map(|r| r.scans.len()).sum::<usize>()
    }

    fn broadcast_state(&mut self) {
        let s = self.state();
        if self.last_state.as_ref() == Some(&s) {
            return;
        }
        self.last_state = Some(s.clone());
        for sess in self.sessions.values().filter(|s| s.hello) {
            let _ = sess.tx.send(ToConn::Send(PcMsg::State(s.clone())));
        }
    }

    fn send_to(&self, device: &DeviceId, msg: PcMsg) {
        if let Some(s) = self.sessions.get(device) {
            let _ = s.tx.send(ToConn::Send(msg));
        }
    }

    fn ack(&self, device: &DeviceId, seq: u64, status: Status, reason: Option<Reason>) {
        self.send_to(
            device,
            PcMsg::Ack(Ack {
                seq,
                status,
                reason,
                at: Some(rfc3339_utc((self.clock)())),
            }),
        );
    }

    fn phone_name(&self, device: &DeviceId) -> String {
        self.devices
            .get(device)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| device.fingerprint())
    }

    fn save_devices(&self) {
        if let Err(e) = store::write_json(&self.dirs.devices(), &self.devices) {
            tracing::error!("cannot save devices.json: {e}");
        }
    }

    fn update_mdns(&mut self) {
        if self.mdns_wanted && self.mdns.is_none() {
            self.mdns = crate::mdns::Advertiser::start(
                &self.settings.display_name(),
                self.port,
                &self.key.device_id().short(),
            );
        } else if !self.mdns_wanted {
            self.mdns = None;
        }
    }

    fn shutdown(&mut self) {
        for s in self.sessions.values() {
            let _ = s.tx.send(ToConn::Close(None));
        }
        self.mdns = None;
        self.log.stop();
    }

    // ----- scan log --------------------------------------------------------------------

    fn pending_log_rows(&self) -> usize {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending_log_rows()
            .unwrap_or(0)
    }

    fn notify_log(&mut self, failing: bool, rows: usize) {
        self.log_notified_at = (self.clock)();
        let id = self.log_notice.as_ref().map_or(1, |n| n.id + 1);
        self.log_notice = Some(LogNotice { id, failing, rows });
    }

    /// Takes in whether the log can be written: warnings start and clear here.
    fn set_log_error(&mut self, error: Option<LogError>) {
        match (&self.log_error, &error) {
            (None, Some(_)) => {
                self.log_recovered = 0;
                let pending = self.pending_log_rows();
                self.notify_log(true, pending);
            }
            (Some(_), None) if self.settings.scan_log_enabled => {
                self.notify_log(false, self.log_recovered);
            }
            _ => {}
        }
        self.log_error = error;
    }

    fn on_log(&mut self, r: LogReport) {
        if !self.log.is_current(r.generation) {
            return;
        }
        let failing = self.log_error.is_some();
        self.log_recovered += r.written;
        let error = r.error.filter(|_| self.settings.scan_log_enabled);
        self.set_log_error(error);
        // While it fails, the number of pending rows changes too.
        if failing || self.log_error.is_some() {
            self.changed();
        }
    }

    /// Settings changed: tell the writer, and the ledger whether to keep row data.
    fn apply_log_settings(&mut self) {
        let enabled = self.settings.scan_log_enabled;
        if let Err(e) = self
            .ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_logging(enabled)
        {
            tracing::error!("cannot drop the pending scan log rows: {e}");
        }
        if !enabled {
            self.set_log_error(None);
        }
        let target = log_target(&self.dirs, &self.settings, &self.system_language);
        self.log.configure(target, self.log_stall);
    }

    fn save_settings(&self) {
        if let Err(e) = store::write_json(&self.dirs.settings(), &self.settings) {
            tracing::error!("cannot save settings.json: {e}");
        }
    }

    // ----- UI commands -----------------------------------------------------------------

    fn on_command(&mut self, c: Command) {
        match c {
            Command::Snapshot(reply) => {
                let _ = reply.send(self.snapshot());
                return;
            }
            Command::OpenPairing => {
                let addresses = local_addresses();
                self.pairing = Some(Pairing {
                    code: pair_uri::generate_code(&self.rng),
                    expires_at: (self.clock)() + PAIRING_WINDOW_MS,
                    failures: 0,
                    active_conn: None,
                    addresses,
                });
                self.pairing_result = None;
            }
            Command::ClosePairing => {
                self.pairing = None;
                self.pairing_result = None;
            }
            Command::CancelReleases => {
                self.cancel_releases(None, Reason::ReleaseCancelled);
            }
            Command::SetPaused(p) => {
                self.paused = p;
                if p {
                    if let Some(inflight) = &self.inflight {
                        inflight.control.stop(Reason::Paused);
                    }
                    for test in &self.test_controls {
                        test.stop(Reason::Paused);
                    }
                    self.defer_queue(Reason::Paused);
                } else {
                    self.pump();
                }
            }
            Command::Revoke(id) => {
                if self.devices.remove(&id) {
                    self.save_devices();
                }
                self.queue.retain(|q| q.device != id);
                self.releases.retain(|r| r.device != id);
                self.returned.forget(&id);
                if let Err(e) = self.delete_scans_of(&id, true) {
                    tracing::error!("cannot delete ledger rows of a revoked device: {e}");
                }
                if let Some(s) = self.sessions.remove(&id) {
                    let _ = s.tx.send(ToConn::Close(Some(PcMsg::Error {
                        code: error_code::REVOKED.into(),
                        msg: "this phone was removed on the PC".into(),
                    })));
                }
                self.recent.retain(|r| r.device_id != id.to_hex());
            }
            Command::RenameDevice(id, name) => {
                let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
                if !name.trim().is_empty()
                    && let Some(d) = self.devices.items.iter_mut().find(|d| d.id == id)
                {
                    d.name = name;
                    self.save_devices();
                }
            }
            Command::UpdateSettings(s) => {
                let mut s = *s;
                s.clamp();
                // The restore token is owned by the injector, never by the UI, and the scan
                // log folder is only changed with `SetScanLogDir`: an open form must not
                // undo a folder chosen meanwhile.
                s.portal_restore_token = self.settings.portal_restore_token.clone();
                s.scan_log_dir = self.settings.scan_log_dir.clone();
                let mdns_changed = s.mdns != self.settings.mdns
                    || s.display_name() != self.settings.display_name();
                self.settings = s;
                self.save_settings();
                self.apply_log_settings();
                if mdns_changed {
                    self.mdns = None;
                    self.mdns_wanted = self.settings.mdns;
                    self.update_mdns();
                }
            }
            Command::SaveProfile(p, reply) => {
                let r = self.profiles.save(*p, &self.rng);
                if r.is_ok() {
                    self.push_profiles();
                }
                let _ = reply.send(r);
            }
            Command::DeleteProfile(id, reply) => {
                let r = self.profiles.delete(&id);
                if r.is_ok() {
                    self.push_profiles();
                }
                let _ = reply.send(r);
            }
            Command::ImportProfiles(json, reply) => {
                let r = self.profiles.import(&json, &self.rng);
                if r.is_ok() {
                    self.push_profiles();
                }
                let _ = reply.send(r);
            }
            Command::TestProfile(id, code, reply) => {
                let _ = reply.send(self.start_profile_test(&id, &code));
            }
            Command::PrepareInjector => self.typist.prepare(),
            Command::ResetInjectorPermission => self.typist.reset_permission(),
            Command::SetPortalToken(token) => {
                self.settings.portal_restore_token = token;
                self.save_settings();
            }
            Command::RetryScanLog => self.log.wake(),
            Command::SetScanLogDir(dir) => {
                self.settings.scan_log_dir = dir;
                self.settings.clamp();
                self.save_settings();
                self.apply_log_settings();
            }
            Command::Shutdown(_) => unreachable!("handled in run"),
        }
        self.changed();
    }

    fn snapshot(&self) -> Snapshot {
        let state = self.state();
        let phones = self
            .devices
            .items
            .iter()
            .map(|d| PhoneView {
                id: d.id.to_hex(),
                name: d.name.clone(),
                platform: d.platform.clone(),
                fingerprint: d.id.fingerprint(),
                connected: self.sessions.get(&d.id).is_some_and(|s| s.hello),
                paired_at: d.paired_at,
                last_seen: d.last_seen,
            })
            .collect();
        let name = self.settings.display_name();
        let pairing = self.pairing.as_ref().map(|p| {
            let uri = PairUri {
                addrs: p.addresses.clone(),
                port: self.port,
                code: p.code.clone(),
                name: name.clone(),
            }
            .to_uri();
            PairingView {
                code: p.code.clone(),
                code_display: pair_uri::format_code(&p.code),
                qr_svg: crate::qr::svg(&uri),
                uri,
                addresses: p.addresses.iter().map(|a| a.to_string()).collect(),
                port: self.port,
                name: name.clone(),
                expires_at: p.expires_at,
                failures: p.failures,
            }
        });
        let uncertain = self
            .ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .with_status(Status::Uncertain, 20)
            .unwrap_or_default()
            .into_iter()
            .map(|r| ScanView {
                phone: self.phone_name(&r.device),
                device_id: r.device.to_hex(),
                seq: r.seq,
                status: r.status,
                reason: r.reason,
                code: None,
                at: r.updated_at,
            })
            .collect();
        Snapshot {
            name,
            fingerprint: self.key.device_id().fingerprint(),
            port: self.port,
            addresses: local_addresses().iter().map(|a| a.to_string()).collect(),
            typing: state.typing,
            reason: state.reason,
            queue: state.queue,
            backend: self.backend.as_str(),
            wayland: bb_inject::is_wayland_session(),
            phones,
            pairing,
            pairing_result: self.pairing_result.clone(),
            recent: self.recent.iter().cloned().collect(),
            uncertain,
            settings: self.settings.clone(),
            warnings: state.warnings,
            profiles: self.profiles.set().clone(),
            profile_test: self.profile_test.clone(),
            scan_log: ScanLogView {
                enabled: self.settings.scan_log_enabled,
                folder: log_target(&self.dirs, &self.settings, &self.system_language)
                    .dir
                    .display()
                    .to_string(),
                pending: self.pending_log_rows(),
                error: self.log_error.clone(),
                notice: self.log_notice.clone(),
            },
            releases: self
                .releases
                .iter()
                .map(|r| ReleaseView {
                    phone: self.phone_name(&r.device),
                    count: r.scans.len(),
                    started: r.started,
                    due: r.deadline,
                    target: self.focus.title.clone(),
                })
                .collect(),
        }
    }

    fn profiles_msg(&self) -> PcMsg {
        PcMsg::Profiles {
            rev: self.profiles.rev(),
            items: self.profiles.set().items.clone(),
        }
    }

    /// Sends the full profile set to every phone that has said hello (SPEC §6.2).
    fn push_profiles(&self) {
        let msg = self.profiles_msg();
        for sess in self.sessions.values().filter(|s| s.hello) {
            let _ = sess.tx.send(ToConn::Send(msg.clone()));
        }
    }

    fn start_profile_test(&mut self, id: &str, code: &str) -> Result<(), ProfileError> {
        let profile = self.profiles.set().get(id).ok_or(ProfileError::NotFound)?;
        let rendered = render::render_sample(profile, code)
            .map_err(|r| ProfileError::CannotTest(r.as_str().into()))?;
        if let Some(r) = self.typing_blocked() {
            return Err(ProfileError::CannotTest(r.as_str().into()));
        }
        let due = (self.clock)() + PROFILE_TEST_DELAY_MS;
        self.pending_test = Some(PendingTest { due, rendered });
        self.profile_test = Some(ProfileTestView {
            state: "waiting",
            reason: None,
            due,
        });
        Ok(())
    }

    /// Why the PC will not type right now, if it will not (paused or no injector).
    fn typing_blocked(&self) -> Option<Reason> {
        match (self.availability, self.paused) {
            (Err(u), _) => Some(typist::unavailable_reason(u)),
            (Ok(()), true) => Some(Reason::Paused),
            _ => None,
        }
    }

    fn on_tick(&mut self) {
        let now = (self.clock)();
        self.ticks += 1;
        // While a countdown runs, look at the focused window twice a second, and once more
        // when it ends: that last read is the window the scans are typed into.
        if self.releases.iter().any(|r| now >= r.deadline)
            || (!self.releases.is_empty() && self.ticks.is_multiple_of(2))
        {
            self.request_focus();
        }
        let test_due = self.pending_test.as_ref().is_some_and(|t| now >= t.due);
        if test_due && let Some(t) = self.pending_test.take() {
            if let Some(reason) = self.typing_blocked() {
                self.profile_test = Some(ProfileTestView {
                    state: "refused",
                    reason: Some(reason),
                    due: now,
                });
            } else {
                let control = Arc::new(ScanControl::default());
                self.test_controls.push_back(control.clone());
                self.typist.type_test(
                    t.rendered,
                    self.settings.char_delay_ms,
                    control,
                    self.watch.jumps(),
                );
                self.profile_test = Some(ProfileTestView {
                    state: "typing",
                    reason: None,
                    due: t.due,
                });
            }
            self.changed();
        }
        if let Some(v) = &self.profile_test
            && !matches!(v.state, "waiting" | "typing")
            && now - v.due > PROFILE_TEST_SHOWN_MS
        {
            self.profile_test = None;
            self.changed();
        }
        if self.settings.scan_log_enabled {
            // A drive that hangs gives no error to report: it is noticed here.
            if self.log_error.is_none() && self.log.stalled(self.log_stall) {
                self.set_log_error(Some(LogError::not_responding()));
                self.changed();
            } else if self.log_error.is_some() && now - self.log_notified_at >= LOG_NOTICE_AGAIN_MS
            {
                let pending = self.pending_log_rows();
                self.notify_log(true, pending);
                self.changed();
            }
        }
        if let Some(p) = &self.pairing
            && p.active_conn.is_none()
            && (self.clock)() >= p.expires_at
        {
            self.pairing = None;
            self.pairing_result = Some("expired".into());
            self.changed();
        }
    }

    // ----- connections -----------------------------------------------------------------

    fn on_conn(&mut self, m: FromConn) {
        match m {
            FromConn::PairStart { conn, reply } => {
                let now = (self.clock)();
                let ticket = match &mut self.pairing {
                    Some(p) if p.active_conn.is_none() && now < p.expires_at => {
                        p.active_conn = Some(conn);
                        Some(PairTicket {
                            code: p.code.clone(),
                            info: PeerInfo {
                                name: self.settings.display_name(),
                                platform: std::env::consts::OS.into(),
                                app: self.app_version.clone(),
                            },
                        })
                    }
                    _ => None,
                };
                let _ = reply.send(ticket);
            }
            FromConn::PairDone {
                conn,
                attempted,
                result,
                reply,
            } => {
                let Some(p) = &mut self.pairing else {
                    let _ = reply.send(false);
                    return;
                };
                if p.active_conn != Some(conn) {
                    let _ = reply.send(false);
                    return;
                }
                p.active_conn = None;
                match result {
                    Some((public, info)) if (self.clock)() < p.expires_at + 30_000 => {
                        // The phone starts a new seq space when it pairs, even with a key
                        // the PC already knows: forget the old rows, watermark and queue so
                        // they cannot answer for the new seqs (SPEC §6.5).
                        let id = DeviceId::of(&public);
                        if let Err(e) = self.delete_scans_of(&id, false) {
                            tracing::error!("cannot clear the ledger of a re-paired device: {e}");
                            let _ = reply.send(false);
                            self.changed();
                            return;
                        }
                        self.queue.retain(|q| q.device != id);
                        self.releases.retain(|r| r.device != id);
                        self.returned.forget(&id);
                        self.devices.upsert(&public, &info, (self.clock)());
                        self.save_devices();
                        self.pairing = None;
                        self.pairing_result = Some(format!("paired:{}", info.name));
                        let _ = self.events.send(Event::Paired(info.name.clone()));
                        let _ = reply.send(true);
                    }
                    _ => {
                        if attempted {
                            p.failures += 1;
                        }
                        if p.failures >= PAIRING_MAX_FAILURES {
                            self.pairing = None;
                            self.pairing_result = Some("too_many_attempts".into());
                        }
                        let _ = reply.send(false);
                    }
                }
                self.changed();
            }
            FromConn::IsPaired { public, reply } => {
                let _ = reply.send(self.devices.by_key(&public).is_some());
            }
            FromConn::Attach {
                conn,
                device,
                public,
                tx,
                jumps,
            } => {
                // Attached before a jump and only now heard of: what follows it is as old.
                if jumps != self.watch.jumps() {
                    let _ = tx.send(ToConn::Close(None));
                    return;
                }
                if self.devices.by_key(&public).is_none() {
                    let _ = tx.send(ToConn::Close(Some(PcMsg::Error {
                        code: error_code::NOT_PAIRED.into(),
                        msg: "this phone is not paired with this PC".into(),
                    })));
                    return;
                }
                // The phone that asked for a countdown is being replaced: the new session does
                // not know about it and could not cancel it. Same as a dropped connection, and
                // done first so the answers go to the old session, not before the new welcome.
                if self.sessions.contains_key(&device) {
                    self.cancel_releases(Some(&device), Reason::ReleaseCancelled);
                }
                if let Some(old) = self.sessions.insert(
                    device,
                    Session {
                        conn,
                        tx,
                        hello: false,
                    },
                ) {
                    let _ = old.tx.send(ToConn::Close(Some(PcMsg::Error {
                        code: error_code::REPLACED.into(),
                        msg: "a newer connection from this phone replaced this one".into(),
                    })));
                }
            }
            FromConn::Detach { conn, device } => {
                if self.sessions.get(&device).is_some_and(|s| s.conn == conn) {
                    self.sessions.remove(&device);
                    // A release that has not started typing needs the phone to cancel it.
                    self.cancel_releases(Some(&device), Reason::ReleaseCancelled);
                    self.changed();
                }
            }
            FromConn::Msg { conn, device, msg } => {
                if !self.sessions.get(&device).is_some_and(|s| s.conn == conn) {
                    return;
                }
                if self.devices.get(&device).is_none() {
                    return;
                }
                match msg {
                    PhoneMsg::Hello(h) => self.on_hello(device, h),
                    PhoneMsg::Scan(s) => self.on_scan(device, s),
                    PhoneMsg::Cancel { seq: Some(seq), .. } => self.on_cancel(device, seq),
                    PhoneMsg::Cancel {
                        release: Some(id), ..
                    } => self.cancel_release_of(&device, &id),
                    PhoneMsg::Cancel { .. } => {}
                    PhoneMsg::Rename { name } => {
                        if let Some(d) = self.devices.items.iter_mut().find(|d| d.id == device) {
                            d.name = name;
                            self.save_devices();
                        }
                        self.changed();
                    }
                    PhoneMsg::Ping { .. } => {}
                }
            }
        }
    }

    fn on_hello(&mut self, device: DeviceId, h: Hello) {
        let now = (self.clock)();
        if let Some(d) = self.devices.items.iter_mut().find(|d| d.id == device) {
            d.last_seen = Some(now);
            d.app = h.app.clone();
            d.platform = h.platform.clone();
        }
        self.save_devices();
        let state = self.state();
        self.send_to(
            &device,
            PcMsg::Welcome(Welcome {
                v: PROTOCOL_VERSION,
                app: self.app_version.clone(),
                name: self.settings.display_name(),
                id: self.key.device_id().to_hex(),
                state,
                profiles_rev: self.profiles.rev(),
            }),
        );
        let items = {
            let l = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
            h.unconfirmed
                .iter()
                .map(|&seq| {
                    let e = l
                        .sync_status(&device, seq)
                        .unwrap_or(bb_core::ledger::Entry {
                            status: Status::Uncertain,
                            reason: None,
                        });
                    SyncItem {
                        seq,
                        status: e.status,
                        reason: e.reason,
                        at: None,
                    }
                })
                .collect()
        };
        self.send_to(&device, PcMsg::Sync { items });
        if h.profiles_rev != self.profiles.rev() {
            self.send_to(&device, self.profiles_msg());
        }
        if let Some(s) = self.sessions.get_mut(&device) {
            s.hello = true;
        }
        self.changed();
    }

    fn on_scan(&mut self, device: DeviceId, scan: Scan) {
        let now = (self.clock)();
        let seq = scan.seq;
        let lookup = {
            let l = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
            l.lookup(&device, seq)
        };
        let lookup = match lookup {
            Ok(l) => l,
            Err(e) => {
                // Without the ledger nothing may be typed.
                tracing::error!("ledger lookup failed: {e}");
                self.hand_back_release(
                    device,
                    scan.release.as_deref(),
                    Reason::InjectionUnavailable,
                );
                self.ack(
                    &device,
                    seq,
                    Status::Deferred,
                    Some(Reason::InjectionUnavailable),
                );
                return;
            }
        };
        match lookup {
            Lookup::Known(e) => {
                // Retransmission: answer, never queue again.
                self.ack(&device, seq, e.status, e.reason);
                return;
            }
            Lookup::Purged => {
                self.ack(&device, seq, Status::Uncertain, Some(Reason::Purged));
                return;
            }
            Lookup::Requeue | Lookup::New => {}
        }
        if let Some(hook) = &self.ledger_hook {
            hook();
        }
        // Record it as received (or move it back from deferred).
        let recorded = {
            let mut l = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
            if lookup == Lookup::New {
                l.insert_received(&device, seq, now)
            } else {
                l.set_status(&device, seq, Status::Received, None, now)
            }
        };
        if let Err(e) = recorded {
            tracing::error!("cannot record scan {seq}: {e}");
            self.hand_back_release(
                device,
                scan.release.as_deref(),
                Reason::InjectionUnavailable,
            );
            self.ack(
                &device,
                seq,
                Status::Deferred,
                Some(Reason::InjectionUnavailable),
            );
            return;
        }
        // More of a release already handed back: it goes the same way.
        let returned = scan
            .release
            .as_deref()
            .and_then(|id| self.returned.reason(&device, id));
        if let Some(reason) = returned {
            self.finish_without_typing(&device, seq, Status::Deferred, Some(reason));
            self.changed();
            return;
        }
        let rendered = match render::render(self.profiles.set(), &scan) {
            Ok(r) => r,
            Err(reason) => {
                self.finish_without_typing(&device, seq, Status::Rejected, Some(reason));
                self.push_recent(&device, seq, Status::Rejected, Some(reason), None);
                self.changed();
                return;
            }
        };
        let blocked = match (self.availability, self.paused) {
            (Err(u), _) => Some(typist::unavailable_reason(u)),
            (Ok(()), true) => Some(Reason::Paused),
            _ if self.pending_total() - usize::from(self.inflight.is_some()) >= QUEUE_LIMIT => {
                Some(Reason::QueueFull)
            }
            _ => None,
        };
        if let Some(reason) = blocked {
            // Also the ones that follow: they must not be typed without this one.
            self.hand_back_release(device, scan.release.as_deref(), reason);
            self.finish_without_typing(&device, seq, Status::Deferred, Some(reason));
            self.changed();
            return;
        }
        let row = self.log_row(&device, &scan, &rendered);
        let queued = Queued {
            device,
            seq,
            row,
            rendered,
            code: scan.code,
            release: scan.release,
            expect_focus: None,
        };
        self.ack(&device, seq, Status::Received, None);
        match queued.release.clone() {
            // Backlog released by the phone: wait for the countdown, then type as one block.
            Some(id) => self.join_release(device, id, queued),
            None => {
                self.queue.push_back(queued);
                self.pump();
            }
        }
        self.changed();
    }

    /// What the scan log will say of this scan. Kept in memory until it is typed; whether it
    /// is stored at all depends on the log being on then.
    fn log_row(
        &self,
        device: &DeviceId,
        scan: &Scan,
        rendered: &render::Rendered,
    ) -> Option<String> {
        let profile = self.profiles.set().get(&scan.profile)?;
        let scanned_at = parse_rfc3339(&scan.at)
            .map(|ms| localtime::rfc3339_local(ms, &self.offset))
            .unwrap_or_else(|| scan.at.clone());
        let row = scanlog::Row {
            scanned_at,
            phone: self.phone_name(device),
            device_id: device.to_hex(),
            seq: scan.seq,
            code: scan.code.clone(),
            format: scan.fmt.clone(),
            profile: profile.name.clone(),
            fields: rendered.fields.clone(),
        };
        serde_json::to_string(&row).ok()
    }

    /// Adds a scan to its release, opening the countdown for the first one (SPEC §6.6 rule 5).
    fn join_release(&mut self, device: DeviceId, id: String, q: Queued) {
        if let Some(r) = self
            .releases
            .iter_mut()
            .find(|r| r.device == device && r.id == id)
        {
            r.scans.push(q);
            return;
        }
        let started = (self.clock)();
        let deadline = started + i64::from(self.settings.backlog_countdown_s) * 1000;
        self.releases.push(Release {
            id,
            device,
            started,
            deadline,
            focus_retry_until: None,
            scans: vec![q],
            shown: None,
        });
        // The first focus read shows the target and is the start of the focus watch.
        self.request_focus();
    }

    /// Remembers that the release `id`, if that is one, was handed back.
    fn hand_back_release(&mut self, device: DeviceId, id: Option<&str>, reason: Reason) {
        if let Some(id) = id {
            self.returned.add(device, id, reason);
        }
    }

    fn request_focus(&mut self) {
        if !self.focus_pending {
            self.focus_pending = true;
            self.typist.read_focus();
        }
    }

    /// Hands back the scans of the releases that match, as `deferred` with [`reason`]. `None`
    /// means every device. Scans of a release that already entered the FIFO but are not being
    /// typed are handed back too; the one being typed finishes.
    fn cancel_releases(&mut self, device: Option<&DeviceId>, reason: Reason) {
        let mut back: Vec<(DeviceId, u64)> = Vec::new();
        let mut keep = Vec::new();
        for r in self.releases.drain(..) {
            if device.is_none_or(|d| *d == r.device) {
                self.returned.add(r.device, &r.id, reason);
                back.extend(r.scans.iter().map(|q| (q.device, q.seq)));
            } else {
                keep.push(r);
            }
        }
        self.releases = keep;
        // Only scans that were released by the phone: live scans keep their place.
        if device.is_none() {
            if let Some(inflight) = &self.inflight
                && let Some(id) = &inflight.scan.release
            {
                self.returned.add(inflight.scan.device, id, reason);
                inflight.control.stop(reason);
            }
            self.queue.retain(|q| {
                let Some(id) = &q.release else {
                    return true;
                };
                self.returned.add(q.device, id, reason);
                back.push((q.device, q.seq));
                false
            });
        }
        for (d, seq) in back {
            self.finish_without_typing(&d, seq, Status::Deferred, Some(reason));
        }
    }

    /// The phone cancelled one release (protocol 1.1).
    fn cancel_release_of(&mut self, device: &DeviceId, id: &str) {
        if let Some(inflight) = &self.inflight
            && inflight.scan.device == *device
            && inflight.scan.release.as_deref() == Some(id)
        {
            inflight.control.stop(Reason::ReleaseCancelled);
        }
        self.cancel_release_rest(device, id, Reason::ReleaseCancelled);
        self.changed();
    }

    /// Hands back what is left of one release, as `deferred` with [`reason`].
    fn cancel_release_rest(&mut self, device: &DeviceId, id: &str, reason: Reason) {
        self.returned.add(*device, id, reason);
        let mut back: Vec<u64> = Vec::new();
        self.releases.retain(|r| {
            let hit = r.device == *device && r.id == id;
            if hit {
                back.extend(r.scans.iter().map(|q| q.seq));
            }
            !hit
        });
        self.queue.retain(|q| {
            let hit = q.device == *device && q.release.as_deref() == Some(id);
            if hit {
                back.push(q.seq);
            }
            !hit
        });
        for seq in back {
            self.finish_without_typing(device, seq, Status::Deferred, Some(reason));
        }
    }

    /// Hands back the live scans waiting to be typed, after one of them or a release block
    /// was stopped by the focus: they were meant for the window the user has left. Releases
    /// keep their own expected window.
    fn defer_live_queue(&mut self) {
        let mut back = Vec::new();
        self.queue.retain(|q| {
            let live = q.release.is_none();
            if live {
                back.push((q.device, q.seq));
            }
            !live
        });
        for (device, seq) in back {
            let reason = Some(Reason::FocusChanged);
            self.finish_without_typing(&device, seq, Status::Deferred, reason);
        }
    }

    /// A focus read arrived: launch the releases whose countdown is over (into the window that
    /// has focus now) and tell the phones where the rest would be typed (SPEC §6.6).
    fn on_focus(&mut self, mut read: FocusRead) {
        self.focus_pending = false;
        if let Some(title) = &mut read.title
            && let Some((end, _)) = title.char_indices().nth(MAX_TARGET_CHARS)
        {
            title.truncate(end);
        }
        self.focus = read;
        let now = (self.clock)();
        let received_at = Instant::now();
        let focus_missing = self.backend.watches_focus() && self.focus.id.is_none();
        let mut due: Vec<Release> = Vec::new();
        let mut waiting = Vec::new();
        for r in self.releases.drain(..) {
            if now >= r.deadline {
                due.push(r);
            } else {
                waiting.push(r);
            }
        }
        self.releases = waiting;
        due.sort_by_key(|r| r.deadline);
        for mut r in due {
            let mut reason = self.typing_blocked();
            if reason.is_none() && focus_missing {
                let retry_until = r.focus_retry_until.get_or_insert(received_at + FOCUS_RETRY);
                if received_at < *retry_until {
                    self.releases.push(r);
                    continue;
                }
                reason = Some(Reason::FocusChanged);
            }
            if let Some(reason) = reason {
                self.returned.add(r.device, &r.id, reason);
                for q in r.scans {
                    self.finish_without_typing(&q.device, q.seq, Status::Deferred, Some(reason));
                }
                continue;
            }
            for mut q in r.scans {
                q.expect_focus = self.focus.id.clone();
                self.queue.push_back(q);
            }
        }
        let target = self.focus.title.clone();
        for r in &mut self.releases {
            if now < r.deadline && r.shown.as_ref() != Some(&target) {
                r.shown = Some(target.clone());
                let seconds = ((r.deadline - now).max(0) + 999) / 1000;
                if let Some(s) = self.sessions.get(&r.device) {
                    let _ = s.tx.send(ToConn::Send(PcMsg::Countdown {
                        release: r.id.clone(),
                        seconds: seconds as u32,
                        target: target.clone(),
                    }));
                }
            }
        }
        self.pump();
    }

    /// Moves a `received` entry to a status that does not involve typing, and acks it.
    fn finish_without_typing(
        &mut self,
        device: &DeviceId,
        seq: u64,
        status: Status,
        reason: Option<Reason>,
    ) {
        let r = self
            .ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_status(device, seq, status, reason, (self.clock)());
        if let Err(e) = r {
            tracing::error!("cannot record {status:?} for {seq}: {e}");
        }
        self.ack(device, seq, status, reason);
    }

    fn on_cancel(&mut self, device: DeviceId, seq: u64) {
        let in_release = self.releases.iter_mut().find_map(|r| {
            r.scans
                .iter()
                .position(|q| q.device == device && q.seq == seq)
                .map(|i| r.scans.remove(i))
        });
        if in_release.is_some() {
            self.releases.retain(|r| !r.scans.is_empty());
            self.finish_without_typing(&device, seq, Status::Cancelled, None);
            self.changed();
            return;
        }
        let pos = self
            .queue
            .iter()
            .position(|q| q.device == device && q.seq == seq);
        if let Some(pos) = pos {
            self.queue.remove(pos);
            self.finish_without_typing(&device, seq, Status::Cancelled, None);
            self.changed();
            return;
        }
        if let Some(inflight) = &self.inflight
            && !inflight.control.is_orphan()
            && inflight.scan.device == device
            && inflight.scan.seq == seq
            && inflight.control.stop(Reason::ReleaseCancelled)
        {
            return;
        }
        let entry = self
            .ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&device, seq);
        match entry {
            Ok(Some(e)) if e.status == Status::Deferred => {
                self.finish_without_typing(&device, seq, Status::Cancelled, None);
            }
            Ok(Some(e)) => self.ack(&device, seq, e.status, e.reason),
            _ => {}
        }
    }

    /// Hands every queued scan back as `deferred` (SPEC §6.6 rule 7).
    fn defer_queue(&mut self, reason: Reason) {
        if let Some(inflight) = &self.inflight {
            let (device, release) = (inflight.scan.device, inflight.scan.release.clone());
            self.hand_back_release(device, release.as_deref(), reason);
        }
        let mut queued: Vec<Queued> = self.queue.drain(..).collect();
        for r in self.releases.drain(..) {
            queued.extend(r.scans);
        }
        for q in queued {
            self.hand_back_release(q.device, q.release.as_deref(), reason);
            self.finish_without_typing(&q.device, q.seq, Status::Deferred, Some(reason));
        }
    }

    /// Deletes the ledger rows of a phone that is revoked or pairing again. Its scan being
    /// typed, or about to be, is stopped first and cut loose: it answers for nothing and
    /// leaves the ledger alone. If the rows stay and the phone does too (`revoked` is false),
    /// it keeps its entry and is handed back like any stopped scan.
    fn delete_scans_of(&mut self, device: &DeviceId, revoked: bool) -> Result<(), LedgerError> {
        let control = self
            .inflight
            .as_ref()
            .filter(|i| i.scan.device == *device)
            .map(|i| i.control.clone());
        // Before the ledger is locked: the typing thread holds its control while it takes it.
        if let Some(c) = &control {
            c.stop(Reason::ReleaseCancelled);
        }
        let mut ledger = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = &control {
            c.set_orphan(true);
        }
        let deleted = ledger.delete_device(device);
        if deleted.is_err()
            && !revoked
            && let Some(c) = &control
        {
            c.set_orphan(false);
        }
        deleted.map(|_| ())
    }

    /// The scan of a removed phone is over. Nobody is told, and the other scans stay, except
    /// that a window the user left still hands back the live ones that were meant for it.
    fn on_orphan_done(&mut self, job: Inflight, outcome: Outcome) {
        let live = job.scan.release.is_none();
        match outcome {
            Outcome::Interrupted => self.defer_live_queue(),
            Outcome::Refused(Reason::FocusChanged) if live => self.defer_live_queue(),
            _ => {}
        }
    }

    fn pump(&mut self) {
        if self.inflight.is_some() || self.paused || self.availability.is_err() {
            return;
        }
        let Some(q) = self.queue.pop_front() else {
            return;
        };
        let control = Arc::new(ScanControl::default());
        self.typist.type_scan(Job {
            device: q.device,
            seq: q.seq,
            rendered: q.rendered.clone(),
            char_delay_ms: self.settings.char_delay_ms,
            scan_delay_ms: self.settings.scan_delay_ms,
            expect_focus: q.expect_focus.clone(),
            log_row: q.row.clone(),
            control: control.clone(),
            jumps: self.watch.jumps(),
        });
        self.inflight = Some(Inflight { scan: q, control });
    }

    fn push_recent(
        &mut self,
        device: &DeviceId,
        seq: u64,
        status: Status,
        reason: Option<Reason>,
        code: Option<String>,
    ) {
        self.recent.push_front(ScanView {
            phone: self.phone_name(device),
            device_id: device.to_hex(),
            seq,
            status,
            reason,
            code,
            at: (self.clock)(),
        });
        self.recent.truncate(RECENT_LIMIT);
    }

    // ----- typing thread ---------------------------------------------------------------

    fn on_typist(&mut self, e: TypistEvent) {
        match e {
            TypistEvent::Availability(a) => {
                if a != self.availability {
                    self.availability = a;
                    if let Err(u) = a {
                        self.defer_queue(typist::unavailable_reason(u));
                    }
                }
                self.pump();
            }
            TypistEvent::Focus(read) => self.on_focus(read),
            TypistEvent::TestDone(outcome) => {
                self.test_controls.pop_front();
                let (state, reason) = match outcome {
                    Outcome::Typed => ("typed", None),
                    Outcome::Failed
                    | Outcome::Uncertain
                    | Outcome::Interrupted
                    | Outcome::LockedPartWay => ("failed", None),
                    Outcome::Refused(r) => ("refused", Some(r)),
                };
                self.profile_test = Some(ProfileTestView {
                    state,
                    reason,
                    due: (self.clock)(),
                });
            }
            TypistEvent::Done {
                device,
                seq,
                outcome,
                ..
            } => {
                self.log.wake();
                let inflight = self
                    .inflight
                    .take()
                    .filter(|job| job.scan.device == device && job.scan.seq == seq);
                let inflight = match inflight {
                    Some(job) if job.control.is_orphan() => {
                        self.on_orphan_done(job, outcome);
                        self.pump();
                        self.changed();
                        return;
                    }
                    other => other,
                };
                match outcome {
                    Outcome::Refused(reason) => {
                        let (reason, release) = match inflight {
                            Some(job) => (
                                job.control.stop_reason().unwrap_or(reason),
                                job.scan.release,
                            ),
                            None => (reason, None),
                        };
                        // Nothing was injected.
                        self.finish_without_typing(&device, seq, Status::Deferred, Some(reason));
                        match (reason, release) {
                            // The user moved to another window: the rest of this release goes
                            // back; scans of other phones are checked on their own.
                            (Reason::FocusChanged, Some(id)) => {
                                self.cancel_release_rest(&device, &id, Reason::FocusChanged);
                            }
                            (Reason::FocusChanged, None) => self.defer_live_queue(),
                            // The hub already handed back the matching queued scans.
                            (Reason::Paused | Reason::ReleaseCancelled, _) => {}
                            (_, release) => {
                                self.hand_back_release(device, release.as_deref(), reason);
                                self.defer_queue(reason);
                            }
                        }
                    }
                    _ => {
                        let (status, reason) = outcome.status();
                        self.ack(&device, seq, status, reason);
                        let (code, release) = inflight
                            .map_or((None, None), |job| (Some(job.scan.code), job.scan.release));
                        self.push_recent(&device, seq, status, reason, code);
                        match outcome {
                            Outcome::Interrupted => {
                                if let Some(id) = release {
                                    self.cancel_release_rest(&device, &id, Reason::FocusChanged);
                                }
                                self.defer_live_queue();
                            }
                            // Nothing of what still waits was typed: it goes back saying why,
                            // as when the lock is seen before a scan.
                            Outcome::LockedPartWay => {
                                let reason = Reason::ScreenLocked;
                                self.hand_back_release(device, release.as_deref(), reason);
                                self.defer_queue(reason);
                            }
                            _ => {}
                        }
                    }
                }
                self.pump();
            }
        }
        self.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_so_many_returned_releases_are_remembered_per_phone_the_latest_ones() {
        let (a, b) = (DeviceId::of(&[1; 32]), DeviceId::of(&[2; 32]));
        let mut returned = Returned::default();
        returned.add(b, "other", Reason::Paused);
        for n in 0..=RETURNED_LIMIT {
            returned.add(a, &format!("r-{n}"), Reason::ReleaseCancelled);
        }
        assert_eq!(returned.reason(&a, "r-0"), None, "the oldest is forgotten");
        for n in 1..=RETURNED_LIMIT {
            let id = format!("r-{n}");
            assert_eq!(returned.reason(&a, &id), Some(Reason::ReleaseCancelled));
        }
        // Another phone's are its own, and the first reason of a release stays.
        assert_eq!(returned.reason(&b, "r-1"), None);
        returned.add(b, "other", Reason::ScreenLocked);
        assert_eq!(returned.reason(&b, "other"), Some(Reason::Paused));
        returned.forget(&b);
        assert_eq!(returned.reason(&b, "other"), None);
    }
}
