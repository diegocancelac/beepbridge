// Typed wrappers around the Tauri commands of desktop/src-tauri.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Typing = "armed" | "paused" | "unavailable";
export type Status =
  | "received"
  | "typing"
  | "typed"
  | "deferred"
  | "rejected"
  | "failed"
  | "uncertain"
  | "cancelled"
  | "unknown";

export interface Settings {
  language: "system" | "en" | "es";
  theme: "system" | "light" | "dark";
  pc_name: string;
  port: number;
  mdns: boolean;
  allow_public: boolean;
  char_delay_ms: number;
  scan_delay_ms: number;
  backlog_countdown_s: number;
  scan_log_enabled: boolean;
  /** Empty for the default folder; only changed by the folder dialog. */
  scan_log_dir: string;
  csv_separator: "system" | "comma" | "semicolon";
  csv_formula_guard: boolean;
  linux_backend: "auto" | "x11" | "portal" | "uinput";
  uinput_layout: string;
  uinput_variant: string;
  portal_restore_token: string | null;
}

/** A backlog release counting down (SPEC §6.6). */
export interface ReleaseView {
  phone: string;
  count: number;
  started: number;
  due: number;
  /** Title of the window in focus now; null where the system gives none (Wayland). */
  target: string | null;
}

export interface PhoneView {
  id: string;
  name: string;
  platform: string;
  fingerprint: string;
  connected: boolean;
  paired_at: number;
  last_seen: number | null;
}

export interface PairingView {
  code: string;
  code_display: string;
  uri: string;
  qr_svg: string;
  addresses: string[];
  port: number;
  name: string;
  expires_at: number;
  failures: number;
}

export interface ScanView {
  phone: string;
  device_id: string;
  seq: number;
  status: Status;
  reason: string | null;
  code: string | null;
  at: number;
}

/** The CSV scan log on this PC (SPEC §10.1). */
export interface ScanLogView {
  enabled: boolean;
  folder: string;
  /** Rows typed and not written yet. */
  pending: number;
  error: {
    kind: "folder_missing" | "no_permission" | "disk_full" | "not_responding" | "io";
    detail: string;
  } | null;
}

export interface Snapshot {
  name: string;
  fingerprint: string;
  port: number;
  addresses: string[];
  typing: Typing;
  reason: string | null;
  queue: number;
  backend: string;
  wayland: boolean;
  phones: PhoneView[];
  pairing: PairingView | null;
  pairing_result: string | null;
  recent: ScanView[];
  uncertain: ScanView[];
  settings: Settings;
  warnings: string[];
  profiles: ProfileSet;
  profile_test: ProfileTest | null;
  releases: ReleaseView[];
  scan_log: ScanLogView;
}

export type Modifier = "ctrl" | "alt" | "shift" | "meta";
export type Token =
  | { text: string }
  | { key: string; mods?: Modifier[] }
  | { field: string }
  | { delay_ms: number };

export type FieldType = "text" | "number" | "choice";
export type FieldMode = "each" | "batch";

export interface FieldDef {
  id: string;
  label: string;
  type: FieldType;
  mode: FieldMode;
  required?: boolean;
  default?: string;
  options?: string[];
}

/** Most fields of one profile (SPEC §8). */
export const MAX_FIELDS = 16;

export type ControlPolicy = "strip" | "space" | "map";
export type Charset = "digits" | "alnum" | "ascii-printable" | "unicode";

export interface CodeRules {
  control: ControlPolicy;
  map?: Record<string, { key: string } | { text: string }>;
  charset: Charset;
  max_len: number;
  trim: boolean;
}

export interface Profile {
  id: string;
  name: string;
  before: Token[];
  after: Token[];
  fields: FieldDef[];
  code: CodeRules;
  char_delay_ms: number;
  scan_delay_ms: number;
}

export interface ProfileSet {
  rev: number;
  items: Profile[];
}

export interface ProfileTest {
  state: "waiting" | "typing" | "typed" | "failed" | "refused";
  reason: string | null;
  due: number;
}

export type PreviewStep =
  | { kind: "text"; value: string }
  | { kind: "key"; value: string }
  | { kind: "delay"; value: number };

/** Error of a profile operation; `code` is translated as `profiles.error.<code>`. */
export interface ProfileError {
  code:
    | "invalid"
    | "field"
    | "too_large"
    | "default_undeletable"
    | "not_found"
    | "io"
    | "import_format"
    | "cannot_test";
  /** Text, or for `field` which field (from 1) breaks which rule. */
  detail?: string | { problem: string; number: number };
}

/** Keys a profile can press (SPEC §8). */
export const PROFILE_KEYS = [
  "Enter", "Tab", "Escape", "Backspace", "Delete", "Insert", "Home", "End", "PageUp", "PageDown",
  "Up", "Down", "Left", "Right", "Space",
  ...Array.from({ length: 24 }, (_, i) => `F${i + 1}`),
];

export interface AppInfo {
  version: string;
  tray_available: boolean;
  site: string;
  repo: string;
}

export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  appInfo: () => invoke<AppInfo>("app_info"),
  openPairing: () => invoke<void>("open_pairing"),
  closePairing: () => invoke<void>("close_pairing"),
  setPaused: (paused: boolean) => invoke<void>("set_paused", { paused }),
  revoke: (id: string) => invoke<void>("revoke_device", { id }),
  rename: (id: string, name: string) => invoke<void>("rename_device", { id, name }),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  prepareInjector: () => invoke<void>("prepare_injector"),
  resetPortalPermission: () => invoke<void>("reset_portal_permission"),
  detectedLayout: () => invoke<string>("detected_layout"),
  cancelReleases: () => invoke<void>("cancel_releases"),
  saveProfile: (profile: Profile) => invoke<string>("save_profile", { profile }),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  importProfiles: (json: string) => invoke<number>("import_profiles", { json }),
  testProfile: (id: string, code: string) => invoke<void>("test_profile", { id, code }),
  previewProfile: (profile: Profile, code: string) =>
    invoke<PreviewStep[]>("preview_profile", { profile, code }),
  retryScanLog: () => invoke<void>("retry_scan_log"),
  chooseScanLogFolder: () => invoke<void>("choose_scan_log_folder"),
  defaultScanLogFolder: () => invoke<void>("default_scan_log_folder"),
  openScanLogFolder: () => invoke<void>("open_scan_log_folder"),
  openLink: (target: "site" | "repo") => invoke<void>("open_link", { target }),
  onChanged: (f: () => void): Promise<UnlistenFn> => listen("bb://changed", () => f()),
  onNavigate: (f: (section: string) => void): Promise<UnlistenFn> =>
    listen<string>("bb://navigate", (e) => f(e.payload)),
};
