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
  linux_backend: "auto" | "x11" | "portal";
  portal_restore_token: string | null;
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
}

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
  openLink: (target: "site" | "repo") => invoke<void>("open_link", { target }),
  onChanged: (f: () => void): Promise<UnlistenFn> => listen("bb://changed", () => f()),
  onNavigate: (f: (section: string) => void): Promise<UnlistenFn> =>
    listen<string>("bb://navigate", (e) => f(e.payload)),
};
