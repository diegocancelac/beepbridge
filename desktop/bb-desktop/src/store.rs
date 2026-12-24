//! Settings locations (SPEC §12), atomic JSON files, the identity key, settings and the
//! paired device list.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use bb_core::ident::{DeviceId, StaticKey, from_hex, to_hex};
use bb_core::msg::error_class;
use bb_core::rng::SharedRng;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Where the PC keeps its files.
#[derive(Debug, Clone)]
pub struct Dirs {
    /// `settings.json`, `profiles.json`, `devices.json`, `identity.key`.
    pub config: PathBuf,
    /// `ledger.db`, `logs/`.
    pub data: PathBuf,
    /// The user's documents folder: the scan log goes to `BeepBridge/` inside it.
    pub documents: PathBuf,
}

impl Dirs {
    /// Platform locations. `BEEPBRIDGE_HOME` overrides both (development and tests).
    pub fn platform() -> io::Result<Self> {
        if let Some(home) = std::env::var_os("BEEPBRIDGE_HOME") {
            let p = PathBuf::from(home);
            return Ok(Self {
                config: p.clone(),
                documents: p.join("Documents"),
                data: p,
            });
        }
        let missing = || io::Error::new(io::ErrorKind::NotFound, "no home directory");
        #[cfg(target_os = "linux")]
        let (config, data) = (
            dirs::config_dir().ok_or_else(missing)?.join("beepbridge"),
            dirs::data_dir().ok_or_else(missing)?.join("beepbridge"),
        );
        #[cfg(not(target_os = "linux"))]
        let (config, data) = {
            // Windows: %APPDATA%\BeepBridge (installer and portable alike).
            // macOS: ~/Library/Application Support/BeepBridge.
            let d = dirs::config_dir().ok_or_else(missing)?.join("BeepBridge");
            (d.clone(), d)
        };
        // On Linux the XDG user directory, which may not be configured.
        let documents = std::env::var_os("XDG_DOCUMENTS_DIR")
            .map(PathBuf::from)
            .filter(|p| cfg!(target_os = "linux") && p.is_absolute())
            .or_else(dirs::document_dir)
            .or_else(|| dirs::home_dir().map(|h| h.join("Documents")))
            .ok_or_else(missing)?;
        Ok(Self {
            config,
            data,
            documents,
        })
    }

    pub fn in_dir(dir: &Path) -> Self {
        Self {
            config: dir.to_owned(),
            data: dir.to_owned(),
            documents: dir.join("Documents"),
        }
    }

    pub fn create(&self) -> io::Result<()> {
        fs::create_dir_all(&self.config)?;
        fs::create_dir_all(&self.data)?;
        fs::create_dir_all(self.logs())
    }

    pub fn settings(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    pub fn profiles(&self) -> PathBuf {
        self.config.join("profiles.json")
    }

    pub fn devices(&self) -> PathBuf {
        self.config.join("devices.json")
    }

    pub fn identity(&self) -> PathBuf {
        self.config.join("identity.key")
    }

    pub fn ledger(&self) -> PathBuf {
        self.data.join("ledger.db")
    }

    pub fn logs(&self) -> PathBuf {
        self.data.join("logs")
    }

    /// Where the scan log goes unless the user chose another folder.
    pub fn default_scan_log(&self) -> PathBuf {
        self.documents.join("BeepBridge")
    }
}

/// Writes a file atomically: temp file, fsync, rename, fsync of the directory.
pub fn write_atomic(path: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(
        ".{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file")
    ));
    {
        let mut opts = OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    write_atomic(path, &bytes, false)
}

/// Reads JSON, or the default if the file does not exist. A corrupt file is kept aside as
/// `<name>.corrupt` and replaced by the default, so the app still starts.
pub fn read_json<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(v) => Ok(v),
            Err(e) => {
                // Not the error's own text: it quotes the file, which holds the names of
                // the paired phones.
                tracing::error!(
                    "{} is not valid ({} at line {} column {}); starting from defaults",
                    path.display(),
                    error_class(&e),
                    e.line(),
                    e.column()
                );
                let _ = fs::rename(path, path.with_extension("json.corrupt"));
                Ok(T::default())
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}

/// Loads `identity.key` (32 raw bytes, mode 0600) or creates it.
pub fn load_or_create_identity(path: &Path, rng: &SharedRng) -> io::Result<StaticKey> {
    match File::open(path) {
        Ok(mut f) => {
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            StaticKey::from_secret_slice(&buf)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let key = StaticKey::generate(rng);
            write_atomic(path, key.secret(), true)?;
            Ok(key)
        }
        Err(e) => Err(e),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LinuxBackend {
    #[default]
    Auto,
    X11,
    Portal,
    /// A virtual keyboard through `/dev/uinput`; only when chosen, never by `Auto`.
    Uinput,
}

/// Default delay between characters in Settings. Without it the Windows 11 Notepad loses or
/// corrupts characters (SPEC §7).
const DEFAULT_CHAR_DELAY_MS: u32 = if cfg!(windows) { 15 } else { 0 };

/// `settings.json`. Unknown fields are ignored and missing ones take defaults, so files
/// written by newer or older versions still load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `system`, `en` or `es`.
    pub language: String,
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// Display name shown to phones; the host name when empty.
    pub pc_name: String,
    pub port: u16,
    pub mdns: bool,
    /// Accept connections from non-private addresses (off by default, SPEC P11).
    pub allow_public: bool,
    pub char_delay_ms: u32,
    pub scan_delay_ms: u32,
    pub backlog_countdown_s: u32,
    pub scan_log_enabled: bool,
    /// Folder of the scan log; empty means `Documents/BeepBridge`.
    pub scan_log_dir: String,
    /// `system` (by language), `comma` or `semicolon`.
    pub csv_separator: String,
    /// Keep a spreadsheet from reading a value of the scan log as a formula.
    pub csv_formula_guard: bool,
    pub linux_backend: LinuxBackend,
    /// Keyboard layout (xkb name, e.g. `es`) the `uinput` backend types with; empty means
    /// the system's.
    pub uinput_layout: String,
    pub uinput_variant: String,
    pub portal_restore_token: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "system".into(),
            theme: "system".into(),
            pc_name: String::new(),
            port: bb_core::pair_uri::DEFAULT_PORT,
            mdns: true,
            allow_public: false,
            char_delay_ms: DEFAULT_CHAR_DELAY_MS,
            scan_delay_ms: 0,
            backlog_countdown_s: 5,
            scan_log_enabled: true,
            scan_log_dir: String::new(),
            csv_separator: "system".into(),
            csv_formula_guard: true,
            linux_backend: LinuxBackend::Auto,
            uinput_layout: String::new(),
            uinput_variant: String::new(),
            portal_restore_token: None,
        }
    }
}

impl Settings {
    pub fn clamp(&mut self) {
        self.char_delay_ms = self.char_delay_ms.min(50);
        self.scan_delay_ms = self.scan_delay_ms.min(5000);
        self.backlog_countdown_s = self.backlog_countdown_s.clamp(3, 15);
        if self.port == 0 {
            self.port = bb_core::pair_uri::DEFAULT_PORT;
        }
        if !matches!(self.language.as_str(), "system" | "en" | "es") {
            self.language = "system".into();
        }
        if !matches!(self.theme.as_str(), "system" | "light" | "dark") {
            self.theme = "system".into();
        }
        if !matches!(
            self.csv_separator.as_str(),
            "system" | "comma" | "semicolon"
        ) {
            self.csv_separator = "system".into();
        }
        if !Path::new(&self.scan_log_dir).is_absolute() {
            self.scan_log_dir.clear();
        }
        // xkb layout and variant names are short ASCII words; anything else is not one.
        for name in [&mut self.uinput_layout, &mut self.uinput_variant] {
            *name = name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                .take(32)
                .collect();
        }
        self.pc_name = self
            .pc_name
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
    }

    /// The separator of the scan log: the one set, or the usual one of the language, which
    /// `system_language` (`en` or `es`) gives when the setting follows the system.
    pub fn separator(&self, system_language: &str) -> char {
        let language = match self.language.as_str() {
            "system" => system_language,
            set => set,
        };
        match self.csv_separator.as_str() {
            "comma" => ',',
            "semicolon" => ';',
            _ if language == "es" => ';',
            _ => ',',
        }
    }

    /// The name phones see.
    pub fn display_name(&self) -> String {
        let n = self.pc_name.trim();
        if !n.is_empty() {
            return n.to_owned();
        }
        let host = gethostname::gethostname().to_string_lossy().into_owned();
        let host: String = host.chars().filter(|c| !c.is_control()).take(64).collect();
        if host.trim().is_empty() {
            "BeepBridge PC".into()
        } else {
            host
        }
    }
}

/// A paired phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    /// Static public key, hex.
    pub public_key: String,
    pub name: String,
    pub platform: String,
    pub app: String,
    pub paired_at: i64,
    pub last_seen: Option<i64>,
}

impl Device {
    pub fn public_bytes(&self) -> Option<[u8; 32]> {
        from_hex(&self.public_key).ok()?.try_into().ok()
    }
}

/// `devices.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Devices {
    pub items: Vec<Device>,
}

impl Devices {
    pub fn get(&self, id: &DeviceId) -> Option<&Device> {
        self.items.iter().find(|d| d.id == *id)
    }

    /// The device whose pinned key is exactly `public`.
    pub fn by_key(&self, public: &[u8; 32]) -> Option<&Device> {
        let id = DeviceId::of(public);
        self.get(&id)
            .filter(|d| d.public_bytes().as_ref() == Some(public))
    }

    /// Adds or replaces the device with this key.
    pub fn upsert(&mut self, public: &[u8; 32], info: &bb_core::noise::PeerInfo, now: i64) {
        let id = DeviceId::of(public);
        self.items.retain(|d| d.id != id);
        self.items.push(Device {
            id,
            public_key: to_hex(public),
            name: info.name.clone(),
            platform: info.platform.clone(),
            app: info.app.clone(),
            paired_at: now,
            last_seen: Some(now),
        });
    }

    pub fn remove(&mut self, id: &DeviceId) -> bool {
        let before = self.items.len();
        self.items.retain(|d| d.id != *id);
        self.items.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_created_once_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("identity.key");
        let rng = SharedRng::os();
        let a = load_or_create_identity(&p, &rng).unwrap();
        let b = load_or_create_identity(&p, &rng).unwrap();
        assert_eq!(a, b);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn settings_tolerate_unknown_and_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        fs::write(&p, br#"{"port": 47125, "future_option": true}"#).unwrap();
        let s: Settings = read_json(&p).unwrap();
        assert_eq!(s.port, 47125);
        assert!(s.mdns);
        assert!(s.scan_log_enabled);
        write_json(&p, &s).unwrap();
        assert_eq!(read_json::<Settings>(&p).unwrap(), s);
    }

    #[cfg(windows)]
    #[test]
    fn the_default_character_delay_is_15_ms_on_windows() {
        assert_eq!(Settings::default().char_delay_ms, 15);
    }

    #[cfg(not(windows))]
    #[test]
    fn there_is_no_default_character_delay_outside_windows() {
        assert_eq!(Settings::default().char_delay_ms, 0);
    }

    #[test]
    fn the_separator_follows_the_language_unless_set() {
        let mut s = Settings::default();
        assert_eq!((s.separator("en"), s.separator("es")), (',', ';'));
        s.language = "es".into();
        assert_eq!(s.separator("en"), ';');
        s.language = "en".into();
        assert_eq!(s.separator("es"), ',');
        s.csv_separator = "semicolon".into();
        assert_eq!(s.separator("es"), ';');
        s.csv_separator = "tab".into();
        s.scan_log_dir = "relative/folder".into();
        s.clamp();
        assert_eq!(
            (s.csv_separator.as_str(), s.scan_log_dir.as_str()),
            ("system", "")
        );
    }

    #[test]
    fn a_saved_character_delay_is_kept_and_a_missing_one_takes_the_default() {
        let mut missing: Settings = serde_json::from_str("{}").unwrap();
        missing.clamp();
        assert_eq!(missing.char_delay_ms, Settings::default().char_delay_ms);
        let mut saved: Settings = serde_json::from_str(r#"{"char_delay_ms":0}"#).unwrap();
        saved.clamp();
        assert_eq!(saved.char_delay_ms, 0);
    }

    #[test]
    fn the_uinput_backend_and_its_layout_round_trip_and_are_cleaned() {
        let s: Settings = serde_json::from_str(
            r#"{"linux_backend":"uinput","uinput_layout":" es/../x ","uinput_variant":"no dead!keys"}"#,
        )
        .unwrap();
        assert_eq!(s.linux_backend, LinuxBackend::Uinput);
        let mut s = s;
        s.clamp();
        assert_eq!(
            s.uinput_layout, "esx",
            "only letters, digits, - and _ survive"
        );
        assert_eq!(s.uinput_variant, "nodeadkeys");
        let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(again, s);
        // An old file without the fields means "the system's layout".
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(
            (old.uinput_layout.as_str(), old.linux_backend),
            ("", LinuxBackend::Auto)
        );
    }

    #[test]
    fn corrupt_json_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("devices.json");
        fs::write(&p, b"{not json").unwrap();
        let d: Devices = read_json(&p).unwrap();
        assert!(d.items.is_empty());
        assert!(p.with_extension("json.corrupt").exists());
    }

    #[test]
    fn devices_match_exact_key() {
        let rng = SharedRng::os();
        let k = StaticKey::generate(&rng);
        let info = bb_core::noise::PeerInfo {
            name: "Pixel".into(),
            platform: "android".into(),
            app: "0.1.0".into(),
        };
        let mut d = Devices::default();
        d.upsert(k.public(), &info, 1);
        assert!(d.by_key(k.public()).is_some());
        let other = StaticKey::generate(&rng);
        assert!(d.by_key(other.public()).is_none());
        assert!(d.remove(&k.device_id()));
        assert!(d.by_key(k.public()).is_none());
    }
}
