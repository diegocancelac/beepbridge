# BeepBridge — Specification

Status: v0.6. Phases 1 to 4 are implemented (§16); nothing is released yet. This document is the
source of truth for scope, architecture, protocol and security. Changes to decided items go through a PR that
updates this file first.

## 1. What it is

BeepBridge turns an Android or iOS phone into a wireless barcode and QR scanner for a
computer. The phone reads the code; the computer types it into whatever application has
keyboard focus, exactly as a USB scanner in keyboard mode would.

Everything happens on the local network. There are no accounts, no cloud services, no
telemetry and no ads. The apps never open a connection to anything other than a paired
peer on the LAN.

One known exception comes from a dependency: on Android, ML Kit (the barcode reader) sends
Google usage metrics ([data disclosure](https://developers.google.com/ml-kit/android-data-disclosure)),
never images or decoded codes ([terms](https://developers.google.com/ml-kit/terms#privacy)), and
the app has no switch for it.

Priorities, in order: **reliability** (never type twice, never type in the wrong place,
never claim something was typed when it was not), then **lightness** (small binaries,
low idle CPU and memory, few dependencies), then features.

### 1.1 Non-goals

- Internet relay, remote access across networks, accounts or sync between PCs.
- Reading codes from the PC's own webcam.
- Acting as a Bluetooth HID keyboard.
- Inventory management. BeepBridge types and exports CSV; it does not keep a database
  of products.

### 1.2 Glossary

| Term | Meaning |
|---|---|
| PC / desktop | The computer running the desktop app. It types. |
| Phone | The mobile app. It scans. |
| Scan | One accepted read: code + format + timestamp + field values. |
| Profile | Rules that turn a scan into keystrokes (prefix, suffix, key sequences, fields). Defined on the PC. |
| Field | Extra value attached to a scan, asked on every scan or fixed for the batch. |
| Batch ("tanda") | A scanning session on the phone. Fixed fields live for one batch. |
| Backlog | Scans that could not be delivered live and wait for an explicit release (§6.6). |
| Typed | The PC's input injection API accepted every keystroke of the scan. |

## 2. Decisions

### 2.1 Given (decided by the owner)

- Mobile: Flutter, scanning with `mobile_scanner` (ML Kit on Android, Apple Vision on iOS).
- Desktop: Tauri 2 with a system tray icon.
- Pairing by QR or manually (IP, port, short code). Always encrypted. Manual pairing is
  not less secure than QR.
- Single mode and burst mode with sound and vibration and no accidental duplicates.
- A scan counts as sent only when the PC has typed it.
- Offline queue on the phone.
- Profiles: prefix, suffix, key and text sequences before and after the code.
- Fields after scanning: asked on each scan, or fixed for the batch.
- Scans can be saved as CSV.
- Several phones at once; the PC types from one queue, one scan at a time.
- Spanish and English. Sober design, light and dark themes, logo red as accent.
- Linux input: direct injection on X11, RemoteDesktop portal on Wayland remembering the
  permission, `uinput` only as a manual alternative.
- Releases with GitHub Actions: signed APK, unsigned IPA (AltStore), `.deb`, `.dmg`,
  and for Windows a portable `.exe` and an NSIS installer, both keeping settings in
  `%APPDATA%`.
- License GPL-3.0 with additional permissions (section 7) for Google ML Kit and app
  store distribution: `LICENSE-EXCEPTION`.
- Later: outgoing webhook, signed iOS builds.

Decided in the review of v0.1:

- Shared Rust core (P1) and Svelte 5 + TypeScript for the desktop UI (P10): accepted.
- Application ID everywhere: `cc.diegocancela.beepbridge` (§3.3).
- macOS builds are ad-hoc signed; no Apple Developer ID. Consequences documented in
  §15.2.
- The PC writes a CSV scan log with the scans typed from all phones. On by default,
  can be switched off in Settings. If it cannot be written, the PC warns prominently and
  keeps typing; pending rows are written when it recovers. CSV export from the phone
  stays (§10).
- Backlog countdown: 5 s. The other proposed defaults stand (grace window 10 s, 6-digit
  code valid 5 min with 3 attempts, port 47120).
- Phase 1 desktop targets: Linux Wayland, Linux X11 and Windows. macOS moves to
  phase 2. CI publishes the Windows `.exe` as a downloadable artifact for testing.
- Linux packaging: `.deb` only; Flatpak later.
- Copyright holder: Diego Cancela. No DCO sign-off for contributions.

### 2.2 Proposed here (with rationale)

| # | Proposal | Why |
|---|---|---|
| P1 | **Shared Rust core** (`core/`) for protocol, pairing and crypto, used natively by the desktop and through `flutter_rust_bridge` by the phone. The core is sans-IO: bytes in, bytes and events out; sockets stay in each app. | Security-critical code (PAKE, Noise, framing, state machines) is written and tested once. No usable SPAKE2 exists in Dart; maintained Rust crates do (`spake2`, `snow`; see §5.8 for their limits). Cost: NDK/iOS cross-compilation and ~1 MB per ABI. |
| P2 | **Pairing = SPAKE2 with the short code, then Noise.** QR and manual carry exactly the same data (§5.2). | A PAKE makes a 6-digit code safe: an eavesdropper learns nothing to brute-force offline, and an active attacker gets one guess per attempt. Because the QR carries nothing extra, manual pairing is equally secure by construction. Same pattern as magic-wormhole and HomeKit. |
| P3 | **Profiles live on the PC** and are pushed to phones as a read-only cache (§8). | Key sequences depend on the target application, which is on the PC. One place to edit with a real keyboard, consistent across several phones. Security: the phone can only send text, never arbitrary key combinations (§5.6). |
| P4 | **Backlog is never typed without an explicit release on the phone**, followed by a visible countdown on the PC (§6.6). | Directly answers "do not type a burst into the wrong window". |
| P5 | **At-most-once typing** with a persistent per-device ledger; uncertain cases are flagged, never retried automatically (§6.5). | Typing twice into a form is worse than one visible "uncertain" item the user can resend. |
| P6 | **The PC refuses to type when it is unsafe**: screen locked, BeepBridge itself focused, macOS secure input, injection backend unavailable, physical modifier keys held. Scans are handed back to the phone as deferred. | Typing a barcode into a lock screen password field or into our own window is never what the user wants. |
| P7 | **mDNS** (`_beepbridge._tcp`) as a hint to find a paired PC after its IP changes. Identity is always the pinned key, never the address. | DHCP changes are the most common cause of "it stopped working". |
| P8 | **TCP + length-prefixed frames, JSON payloads inside Noise.** | Lightest stack that is easy to debug; payloads are tiny. |
| P9 | **SQLite** for the phone queue/history and the PC ledger; **JSON files** for settings, profiles and paired devices. | SQLite gives atomic, crash-safe writes for data that must survive a crash; JSON stays human-readable and diffable for configuration. |
| P10 | **Desktop UI in Svelte 5 + TypeScript**, no component library. Closing the window destroys the webview; the tray, server and injector live in Rust. | Small bundle, no runtime framework overhead, and idle memory stays low (a hidden WebKitGTK view costs tens of MB). |
| P11 | **Accept connections only from private/link-local addresses** by default. | Avoids exposure if the PC is on a public network with a routable address. |
| P12 | **Manual code entry** on the phone and an **aim window** in the camera view. | Damaged labels exist; on shelves, several codes are often in frame. |
| P13 | **CI from phase 1** (lint, tests, builds); release workflow in phase 4 creates a **draft** release from a tag the owner pushes. | Catches cross-platform breakage early; publishing stays a human decision. |

## 3. Architecture

```
  Phone (Flutter)                                   PC (Tauri 2)
 ┌───────────────────────────────┐               ┌──────────────────────────────────┐
 │ UI (screens, l10n, themes)    │               │ Tray (Rust)    Window (Svelte)   │
 │ Scanner (mobile_scanner)      │               │      │              │ IPC        │
 │ Dedup / batch / fields        │               │ ┌────┴──────────────┴─────────┐  │
 │ Queue + history (SQLite)      │               │ │ App core (Rust)             │  │
 │ CSV export                    │   TCP + Noise │ │  Server: sessions, pairing  │  │
 │ Connection manager (Dart I/O) │◄─────────────►│ │  Typing queue (global FIFO) │  │
 │        │ FFI                  │     LAN       │ │  Ledger (SQLite)            │  │
 │ bb-core (Rust, sans-IO)       │               │ │  Profiles, settings (JSON)  │  │
 └───────────────────────────────┘               │ │  bb-core (Rust, sans-IO)    │  │
        ▲ mDNS browse                            │ │  Injector backends          │  │
        └──────────── _beepbridge._tcp ──────────│ └─────────────────────────────┘  │
                                                 └──────────────────────────────────┘
```

- The **PC is the server**: it listens on TCP (default port **47120**, configurable; if
  busy, the first free port in 47120–47129, reflected in the QR and mDNS).
- The **phone is the client**: it connects to a paired PC, sends scans, and receives
  acknowledgements, state and profiles.
- `bb-core` implements framing, the pairing handshake, the session handshake, message
  types and their validation. It has no sockets, threads, clocks or storage of its own;
  callers inject time and persistence. This makes it deterministic and unit-testable.
- The desktop app core is a plain Rust library (`bb-desktop`) that the Tauri shell
  wraps, so the server, queue, ledger and injectors are testable without a UI.

### 3.1 Toolchain

Local work needs, with `flutter`, `java` and `cargo` on the `PATH`, the versions at the
time of writing:

- Rust 1.100 through rustup, and Node 24 for the desktop UI. On Debian and Ubuntu, the
  packages listed in the README.
- For the phone app: Flutter 3.50 (stable) / Dart 3.14, JDK 17, and the Android SDK with NDK
  28.2.13676358 (Flutter's default for this release).

cargokit builds `bb_ffi` for the phone with the `stable` Rust toolchain and adds the targets
it needs to it. iOS builds need macOS with Xcode and are done in CI. CI pins the same
versions, except for that `stable` toolchain.

### 3.2 Platform support

| Platform | Minimum | Notes |
|---|---|---|
| Android | 7.0 (API 24) | ML Kit bundled model (works without Google Play services). |
| iOS | 15 | Apple Vision via `mobile_scanner`. Built in CI; not yet tried on a device. |
| Windows | 10 (1809+), x64 | Needs WebView2 (present on current Windows 10/11). |
| macOS | 12, universal (arm64 + x64) | From phase 2. Needs Accessibility permission. Ad-hoc signed (§15.2). |
| Linux | Debian 12 / Ubuntu 22.04, x64 | X11 or Wayland (GNOME, KDE). Tray needs AppIndicator support. |

### 3.3 Identifiers

`cc.diegocancela.beepbridge` is the Android `applicationId`, the iOS bundle identifier,
the Tauri `identifier` and the macOS bundle identifier. The settings directories use the
display name `BeepBridge` instead (§12). The mDNS service type is `_beepbridge._tcp`.

## 4. Repository layout

```
/
├── LICENSE                     GPL-3.0
├── LICENSE-EXCEPTION           Section 7 additional permissions
├── README.md
├── Cargo.toml                  Rust workspace (core + desktop)
├── docs/
│   ├── SPEC.md                 This file
│   ├── protocol.md             Wire format reference, generated from core tests (phase 1)
│   ├── testing/                Manual test checklists
│   ├── releasing.md            Signing key, secrets and release steps
│   └── adr/                    Short decision records for changes to this spec (created when one is needed)
├── core/
│   ├── bb-core/                Protocol, pairing, Noise, messages (sans-IO)
│   └── bb-ffi/                 flutter_rust_bridge API surface for the phone
├── desktop/
│   ├── bb-desktop/             Server, queue, ledger, profiles, settings (lib)
│   ├── bb-inject/              Input injection: windows, macos, x11, portal, uinput
│   ├── src-tauri/              Tauri shell: tray, window, IPC commands, bundling
│   └── ui/                     Svelte 5 + TypeScript window
├── mobile/                     Flutter app (lib/, android/, ios/, l10n ARB files)
│   ├── assets/sounds/          Feedback sounds, generated by tool/gen_sounds.dart (ours)
│   └── tool/                   Small generators (sounds)
├── assets/
│   └── icon/icon.png           The logo: single source of every icon (desktop, tray,
│                               Android, iOS); sizes are generated from it, never drawn
└── .github/
    ├── workflows/
    │   ├── ci.yml              Lint, test, build on PRs
    │   └── release.yml         Build and attach artifacts to a draft release
    ├── scripts/                Checks and APK signing used by the workflows
    └── release-notes.md        Text of the draft release
```

## 5. Security model

### 5.1 Assets and threats

Keystroke injection into the focused window is powerful: whoever can make the PC type
can, with the wrong window focused, run commands. The design therefore treats "can send
a scan" as a high privilege.

| Threat | Mitigation |
|---|---|
| Passive attacker on the LAN reads scans | All traffic is encrypted with Noise (ChaCha20-Poly1305). |
| Active attacker on the LAN injects or replays scans | Only paired keys can open a session (Noise IK with pinned static keys). Noise nonces prevent replay within a session; fresh ephemeral keys per session prevent cross-session replay. Scan IDs prevent duplicate typing (§6.5). |
| Attacker tries to pair during the pairing window | Pairing must be opened on the PC by a person at the PC. SPAKE2 allows one guess per attempt; code valid 5 min, single use, invalidated after 3 failed attempts in total. Success probability ≤ 3 × 10⁻⁶. |
| Offline brute force of a captured pairing exchange | Impossible with a PAKE: the transcript does not let an attacker test code guesses. |
| Paired phone is lost, stolen or compromised | Revoke it on the PC (device list). It can only send text through PC-defined profiles; no arbitrary keys (§5.6). Per-profile character allowlist limits damage further. |
| Malicious QR/barcode content (control characters, huge payloads) | Control characters stripped or replaced by default, max length per profile, binary payloads rejected. |
| Typing into the wrong place | Refuse when the screen is locked, BeepBridge is focused, secure input is on, or modifiers are held (P6). Where the OS exposes focus, typing stops as soon as the focused window changes (§7.1). Backlog needs explicit release plus countdown (§6.6). |
| Exposure on a public network | Accept only private, link-local and loopback source addresses by default (P11). |
| Local malware on the PC | Out of scope: it can already inject keystrokes itself. The PC identity key is a file readable only by the user. |
| Protocol downgrade | Protocol version is negotiated inside the encrypted channel; the Noise prologue binds the protocol name and version. |

### 5.2 Pairing

1. On the PC, the user opens **Pair a phone**. The PC generates a **6-digit code**
   (shown as `482 913`), valid for 5 minutes or until one success or 3 failures.
   Only one pairing attempt is processed at a time.
2. The PC shows a QR and, next to it, the same data in plain text:
   `beepbridge://pair?v=1&a=192.168.1.20,10.0.0.5&p=47120&c=482913&n=Office-PC`
   (`a`: candidate addresses, `p`: port, `c`: code, `n`: display name).
   The QR contains nothing that manual entry does not; both paths run the same handshake.
3. The phone connects and sends `Intro{magic:"BBR1", mode:"pair"}` in clear.
4. Both sides run **SPAKE2** using the RustCrypto `spake2` crate (§5.8): Ed25519
   group, asymmetric roles (phone = A, PC = B), identities `beepbridge-phone` /
   `beepbridge-pc`, password = code. Both derive `K`. This is the crate's SPAKE2
   construction, **not RFC 9382**; see §5.8.
5. They run **`Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s`** with
   `psk = HKDF-SHA256(K, info="beepbridge pair psk v1")`. This exchanges and
   authenticates both long-term static keys and confirms the code. A wrong code makes
   the handshake fail; the PC counts it as a failed attempt.
6. Handshake payloads carry device name, platform and app version. Each side stores the
   other's static public key. The connection continues as a normal session.
7. Device ID = first 16 bytes of BLAKE2s(static public key), shown as a short
   fingerprint in both apps for optional visual comparison.

### 5.3 Sessions

- Every later connection: `Intro{magic:"BBR1", mode:"session"}` then
  **`Noise_IK_25519_ChaChaPoly_BLAKE2s`**. The phone knows the PC's static key from
  pairing; the PC learns the phone's static key from message 1 and accepts only keys in
  its paired list. Prologue: `"beepbridge/1"`.
- No application data in handshake payloads. The first transport message is `hello`.

### 5.4 Keys and storage

- PC: X25519 static key in `identity.key` in the settings directory, mode 0600 on
  Unix. Not in the OS keyring: the Linux Secret Service is not reliably available, and
  a local attacker able to read the file can already inject keystrokes.
- Phone: static key in Android Keystore-backed / iOS Keychain storage
  (`flutter_secure_storage`).
- Revoking a device on the PC deletes its key and closes its session. Forgetting a PC on
  the phone deletes the PC key and its scans locally. Protocol 1.0 has no message for
  the phone to ask the PC to revoke it, so the user also removes the phone in the PC
  window (a `forget` message can be added as a minor version later).

### 5.5 Network exposure

- Bind to all interfaces but drop connections from non-private sources (setting to
  allow, off by default).
- mDNS advertises `_beepbridge._tcp` with TXT `v=1` and `id=<short PC device ID>`. It
  reveals that BeepBridge runs on this host; acceptable on a LAN. A setting disables it.
- First listen triggers the OS firewall prompt on Windows and macOS. The NSIS installer
  offers to add a firewall rule (private profile, its own executable only; §15.1); the
  portable `.exe` relies on the prompt.

### 5.6 What a phone can make the PC type

The phone sends: code text, format, timestamp, profile ID and field values. The PC
renders keystrokes from **its own** copy of the profile. Consequently:

- Key presses (Enter, Tab, shortcuts) come only from profiles defined on the PC.
- Code and field values are typed as **text only**. Control characters (U+0000–U+001F,
  U+007F–U+009F) are handled per profile: `strip` (default), `space`, or `map` (e.g. GS
  → configurable text, CR/LF → Enter, HT → Tab). `map` must be chosen on the PC.
- **A field value never presses a key.** It goes through the same control policy as the
  code, except that under `map` a character mapped to a key is removed (only text mappings
  apply, without control characters of their own), so a line break in a field can never
  become Enter. The line and paragraph separators (U+2028, U+2029) count as control
  characters in field values.
- Per-profile `charset`: `digits`, `alnum`, `ascii-printable`, `unicode` (default:
  `unicode` without control characters). Violations fail the scan with `rejected`.
- Per-profile `max_len` (default 512 characters, hard cap 4096). `charset` and `max_len`
  are about the code; a field value has its own limit of 256 characters.

### 5.7 Privacy

- Diagnostic logs never contain scanned values or field values, only IDs, lengths and
  statuses. The CSV scan log on the PC (§10.1) and the phone history contain them by
  design; both stay local.
- Logs rotate (1 MB × 3 files) and stay local.
- No analytics, crash reporting or update checks. The About screen has two links (the author's site and the repository), opened in the system browser only when tapped.

### 5.8 Cryptographic dependencies

| Crate | Version | Role | Status |
|---|---|---|---|
| `spake2` (RustCrypto PAKEs) | `=0.4.0`, exact pin | Pairing PAKE | **Not audited** (stated by its maintainers). Implements SPAKE2 after Abdalla–Pointcheval with the transcript hashing used by python-spake2 / magic-wormhole. It is **not** RFC 9382 and does not interoperate with RFC 9382 implementations. 0.5.0-pre.0 exists but is a pre-release; not used. |
| `snow` | `=0.10.3`, exact pin | Noise handshakes and transport | Pinned exactly; upgrades reviewed like any crypto change. Features: `use-curve25519`, `use-chacha20poly1305`, `use-blake2`, `use-getrandom`; the RNG is injected so test vectors are deterministic. |
| `x25519-dalek`, `chacha20poly1305`, `blake2`, `hkdf`, `sha2` | via the crates above | Primitives | Locked in `Cargo.lock`. |

Because `spake2` is unaudited, the design limits what a flaw in it could expose:

- The PAKE output is only used as the PSK of `Noise_XXpsk3`. Long-term session security
  rests on Noise IK with pinned static keys, which never touches `spake2`.
- Pairing is only possible during a 5-minute window opened by a person at the PC, with
  at most 3 failed attempts.
- `bb-core` keeps fixed test vectors for the pairing handshake (fixed RNG), so any
  change in the crate's output fails CI instead of shipping silently.
- Upgrading any crate in this table requires reading its changelog and diff and updating
  this section in the same PR.
- If an audited, maintained SPAKE2 or CPace implementation appears, switching is a
  protocol major change (pairing only; existing pairings stay valid).

## 6. Protocol

### 6.1 Transport and framing

- TCP. Each frame: 2-byte big-endian length + payload (≤ 65535 bytes, Noise limit).
- Before the handshake, frames carry `Intro` and handshake messages. After it, each
  frame is one Noise transport message containing one UTF-8 JSON object.
- Every message has `"t"` (type). Unknown types are ignored if the sender's protocol
  minor version is higher, otherwise they close the session with `error`.

### 6.2 Messages

Phone → PC:

| Type | Fields | Meaning |
|---|---|---|
| `hello` | `v` (protocol `[major,minor]`), `app` (version), `name`, `platform`, `next_seq`, `unconfirmed` (list of `seq`), `profiles_rev` | First message after handshake. |
| `scan` | `seq`, `code`, `fmt`, `at` (RFC 3339 with offset), `profile`, `fields` (map id→string), `release` (optional backlog release ID) | One scan. |
| `cancel` | `seq` **or** `release` (exactly one) | Withdraw a scan not yet typed, or (protocol 1.1) every scan of a backlog release that is not typed yet. |
| `rename` | `name` | Phone display name changed. |
| `ping` | `n` | Keepalive. |

PC → phone:

| Type | Fields | Meaning |
|---|---|---|
| `welcome` | `v`, `app`, `name`, `id`, `state`, `profiles_rev` | Reply to `hello`. |
| `sync` | `items`: list of `{seq, status, reason?, at?}` | Status of every `unconfirmed` seq from `hello`. |
| `profiles` | `rev`, `items` | Full profile set (sent when the phone's rev differs, and on every change). |
| `ack` | `seq`, `status`, `reason?`, `at?` | Status change of a scan. |
| `state` | `typing` (`armed`/`paused`/`unavailable`), `reason?`, `queue`, `target?`, `warnings` | PC state changed. `queue` counts scans accepted and not typed yet, including releases still counting down. `target` is the title of the focused window while a release counts down, where the OS exposes it. `warnings` lists non-blocking problems (e.g. `scan_log_failing`). |
| `countdown` | `release`, `seconds` (left), `target?` | A backlog release is about to be typed. Sent when the countdown starts and again whenever the focused window (`target`) changes during it. |
| `pong` | `n` | Keepalive reply. |
| `error` | `code`, `msg` | Fatal; the PC closes the connection. |

`error.msg` and the diagnostic logs of both apps say which message or field was wrong and
what kind of mistake it was, never a text or a value that was received.

The PC caps `target` in `state` and `countdown` at 1,024 Unicode characters. Receivers
reject a longer `countdown.target`. On macOS, the Accessibility title is capped at 256
Unicode characters at the source.

Scan statuses: `received` (in the PC queue, persisted), `typing`, `typed` (final),
`deferred` (PC handed it back; phone holds it), `rejected` (final, invalid for the
profile), `failed` (final, injection error), `uncertain` (final: the PC cannot tell
whether it was typed, §6.5), `cancelled` (final), `unknown` (only in `sync`: the PC
never received it).

Reasons: `paused`, `injection_unavailable`, `permission_missing`, `screen_locked`,
`self_focused`, `secure_input`, `modifiers_held` (a physical modifier stayed pressed
past the 2 s wait), `profile_missing`, `missing_field`,
`charset`, `too_long`, `binary`, `queue_full`, `crashed` and `purged` (both only with
`uncertain`). Protocol 1.1 adds `focus_changed` (the focused window changed or could not
be verified where focus is watched) and `release_cancelled`, both with `deferred`.
`focus_changed` with `deferred` also covers a PC that slept or whose clock jumped (§6.6
rule 8). `focus_changed` also comes with `uncertain`: typing stopped part way through the scan,
for a change of window (§7.1) or, on a backend without a focus watch, a locked screen
(§7.2). `missing_field` means a field of the profile has no value that fits it (§8);
`too_long` also covers a field value over its limit. A peer that does not know a reason reads it as `other`.

### 6.3 Protocol versioning

`v = [1, 1]`. Same major: compatible; the higher side does not send types the lower
side does not know. Minor 1 only added `cancel` by `release` and the two reasons above:
a phone sends `cancel{release}` only if `welcome.v` is at least `[1, 1]`; to an older PC
it has nothing to send, because the PC types whatever it has already accepted. Different major: the PC replies `error{code:"version"}` and both
apps tell the user which one to update.

### 6.4 Keepalive and reconnection

- `ping` every 5 s when idle; the connection is dead after 15 s without any frame.
- The PC counts those 15 s on the wall clock too, because the timer may stand still while it
  sleeps and, on waking, can hand over a frame that was waiting before it expires. A frame
  that arrives more than 15 s after the one before it, or with the clock set back, is not
  processed and the connection is closed (§6.6 rule 8).
- The phone reconnects while in the foreground: last working address first, then the
  other addresses from pairing, then mDNS lookup by PC ID. Backoff 0.5, 1, 2, 4, 8 s,
  then every 10 s, with ±20 % jitter. Returning to the foreground retries immediately.
- If a `scan` gets no `received` within 3 s, the phone marks the connection suspect
  and stops sending more scans until the next `received` or a reconnect. A release is
  written at once and answered one scan at a time, so the 3 s count from the last answer
  that arrived about any scan still waiting, and an answer stops the wait when it arrives,
  not when the phone gets to processing it.

### 6.5 Scan IDs and exactly-once-or-flagged typing

- `seq` is a per-phone, per-PC monotonic integer persisted on the phone before the scan
  is shown as captured. The PC identifies a scan by `(device_id, seq)`.
- The PC keeps a **ledger** (SQLite) of every `(device_id, seq)` it has received, with
  status and timestamps.
- Before typing a scan, the PC writes `typing` and syncs to disk; after the injector
  returns, it writes `typed` (or `failed`) and sends the `ack`. The CSV scan log
  (§10.1) is written from the ledger afterwards and never delays the `ack`.
- A `scan` whose `(device_id, seq)` is already in the ledger is never queued again; the
  PC re-sends its current status. Retransmissions are therefore harmless.
- On start, any ledger entry left in `typing` becomes `uncertain/crashed`. It is
  reported, not retried.
- `hello.unconfirmed` lists the seqs the phone sent without a final status, at most 500
  (so that the `sync` fits in one message): with more, the oldest 500, and the rest stay
  sent-unconfirmed and are resolved in later connections. The PC answers with `sync`.
  `unknown` items go back to the phone queue and follow the backlog rule (§6.6).
- `cancel` succeeds only for items not yet `typing`; otherwise the PC answers with the
  real status.
- An entry leaves `typing` untyped in one case only: the running PC knows that no key was
  sent (§7.1). It goes back to `received` and is handed back as `deferred`. No other path
  leads back to `typing`, and on start an entry left in `typing` is never treated so.
- A `deferred` ledger entry was never typed and is no longer queued; the PC accepts the
  same `seq` again (it is queued anew), which is how a backlog release resends it.
- **Discarding on the phone.** Only scans the PC cannot have typed may be discarded:
  *unsent* ones (never written to a connection, or answered `deferred`/`unknown`). A scan
  written to a connection without a final status is *sent-unconfirmed*: it cannot be
  discarded until `sync` resolves it; the only way out without `sync` is forgetting the
  PC, after a warning that those scans may already have been typed (§9.2).

**Purging the ledger.** Entries with a final status older than 30 days are purged daily.
In the same transaction, the PC updates a per-device **watermark**
`purged_through = max(purged_through, highest seq purged for that device)`, stored in
the ledger and never decreased or deleted while the device stays paired. A scan is then
looked up as follows:

1. If `(device_id, seq)` is in the ledger, answer with its status (never retype).
2. Else, if `seq ≤ purged_through`, **never type it**: answer `uncertain/purged`.
3. Else it is new and is queued.

Entries that are not final are never purged, so step 1 always finds them first. Revoking
a device deletes its ledger rows and watermark together. A phone keeps its key when it
pairs again, so the PC sees the same device ID: completing a pairing also deletes that
device's ledger rows, watermark and queued scans, so old entries cannot answer for new
scans. The phone keeps its `seq` counter and marks the scans it had sent without a final
status as `uncertain`, since the PC can no longer say whether they were typed.

A scan of that device that is being typed, or waiting to be, when it is revoked or pairs
again is stopped if it is not yet `typing`, and cut loose in any case: it is confirmed to
nobody, it writes nothing to the ledger's entries (its `seq` may already belong to a new
scan), it is not listed among the recent scans and it does not hand back anybody else's
scans, except that a change of window still hands back the live ones waiting behind it
(§7.1). What was typed of it is still written to the scan log. If the ledger rows of a
pairing device cannot be deleted, the pairing is refused and the stopped scan is handed
back as `deferred`.

**Resending.** "Resend" on an `uncertain` scan creates a **new** scan with a new `seq`
(linked to the original in the phone history); it never reuses the old `seq`. "Mark as
typed" only changes the phone's record. An `uncertain` scan is dealt with once: after one
of the two, neither applies to it again.

The phone excludes its database and keys from OS backups, so a restore cannot bring back
old `seq` counters under a key the PC still knows. On iOS the database, with SQLite's
auxiliary files, lives in a folder of its own inside Application Support that is marked
`isExcludedFromBackup` before it is opened.

Result: a scan is typed at most once. A crash in the window between injecting and
recording, or a retransmission older than the ledger's memory, is surfaced as
`uncertain` instead of silently retyped or silently lost.

### 6.6 Queue and reconnection rule (no surprise typing)

The phone is the only place where undelivered scans wait. The PC queue only holds scans
it can type now, which bounds how stale anything it types can be.

1. **Live**: while connected and the PC is `armed`, scans are sent immediately and
   typed in order.
2. **Brief drop**: on reconnect (or when a paused PC is armed again), if every scan the
   phone holds is younger than the **grace window** (default 10 s, setting 0–60 s, age
   counted from capture), they are resent automatically, in `seq` order, as live scans.
   This covers Wi-Fi roaming hiccups during a burst. 0 turns it off. A scan the PC handed
   back as `release_cancelled` or `focus_changed` is never resent by this rule: someone
   stopped it on purpose, or the PC cannot vouch for the window, so it is backlog whatever
   its age.
   - **Two clocks have to agree** that a scan is that young: the phone's own, with an age
     that is not negative, and a monotonic one counted from when the code was read. The
     first can be set back, which would make an old queue look recent; the second stands
     still while an Android phone sleeps.
   - A scan from before the app was last started has no monotonic mark: it waits in the
     backlog until it is sent by hand. So does one of a PC the user switched away from and
     back to.
3. **Backlog**: otherwise the pending scans become backlog. Nothing is typed. The phone
   shows a banner: "12 pending scans for Office-PC — Review / Send / Discard".
4. While a backlog exists, **new scans join the end of the backlog** instead of being
   typed live, so the order on the PC always matches the scanning order.
5. **Release**: "Send" on the phone (all or a selection) sends the items with a common
   `release` ID (at most 200 per release; the queue limit of §6.7 counts them). The first
   scan of a new ID opens a **countdown** (default 5 s, setting 3–15 s) and the PC answers
   `countdown`; scans that arrive with the same ID while it runs join it, and the phone
   uses that: a scan captured while its own countdown still has time left carries the same
   release ID, so it is typed after the ones it follows, not before them. The phone times
   that on its monotonic clock, so that setting its clock does not make a release that is
   over take new scans. The PC shows a
   notice, a banner in its window and a tray menu entry "Cancel scheduled typing", and the
   phone shows its own with "Cancel": "Typing 12 scans in 5 s into: *window title*". When
   it ends, the scans enter the global FIFO as one contiguous block and are typed one
   after another with the profile's inter-scan delay. Several releases (from one or
   several phones) count down independently and enter the FIFO in the order their
   countdowns end. Live scans are never held by a countdown.
   - **Saved once, then written.** The phone stores every scan of the release as `sent` in
     one transaction and then writes them all without waiting in between. Saving them one at
     a time could outlast the countdown, and the PC, which forgets a release that has been
     typed, would open a new countdown for the rest and type it into whatever window is
     in front by then. If the connection is lost or replaced during the save, none is
     written and all go back to the backlog. If a write fails, that scan stays `sent` and the
     ones after it go back to the backlog. If the app dies between the save and the writes,
     `sync` gives them back as `unknown`.
   - **The target is live.** Scans are typed into the window in focus when the countdown
     ends, so while it runs the PC reads the focused window about twice a second and
     sends `countdown` again (and refreshes its own notice, banner and tray) whenever
     the title changes. A final read when the countdown ends is the window the scans are
     typed into. Titles are shown to the user and sent to the paired phone only; they are
     never written to logs.
   - **Cancel** (phone, tray, banner, or the PC pausing): every scan of the release that
     is not typing yet goes back as `deferred` / `release_cancelled` (or the pause
     reason), keeps its `seq` and returns to the phone's backlog. The scan being typed
     finishes. A scan waiting for physical modifiers is still eligible to be handed
     back, including when it is cancelled by `seq`. A scan captured after the phone
     cancelled, which would have joined the release, stays in the backlog as
     `release_cancelled` without being sent.
   - **A release handed back is not opened again.** Scans can still be on their way when
     it happens (the PC records them one by one, and a disk can be slow), and the phone may
     add one to a release it does not yet know is over. Whatever arrives with its ID is
     `deferred` for the same reason, with no countdown and nothing typed: cancelled on the
     PC or the phone, a change of window, a pause, the lock, the queue limit. The PC
     remembers the last 32 such releases of each phone, by number and not by time, until it
     stops. A release that was typed to the end is not among them.
   - **The phone drops** during the countdown: the release is cancelled the same way. A
     drop after the countdown ended changes nothing: the scans were released, and `sync`
     says what happened when the phone returns.
6. During a release the PC watches the focused window where the OS gives a stable window
   identity (Windows window handle, X11 window ID; on macOS the process and its focused
   window element, not the title, which changes as the user types). If the PC cannot read
   the identity when the countdown ends, it retries briefly and hands back the whole
   block as `deferred` / `focus_changed` if it still cannot read it. The identity read at
   the end of the countdown is attached to every scan of the block, and the PC checks it
   still has focus before each scan **and while typing it** (§7.1). If it does not (the
   user, or the application, moved to another window) and it does not come back within the
   short wait of §7.1, typing stops and the rest of that release is handed back as `deferred` / `focus_changed`; the phone shows it as backlog
   again. The scan that was stopped goes back the same way if nothing of it was typed, and
   is `uncertain` / `focus_changed` otherwise. Releases of other phones are checked on
   their own.
7. If the PC becomes `paused` or `unavailable`, or at the end of a countdown is locked,
   has BeepBridge focused, secure input on or a modifier held, any queued scans are handed
   back as `deferred` with the reason. When the PC is armed again, rule 2 or 3 applies by
   age. A restart of the PC hands back everything that was waiting (`received` becomes
   `deferred` on start, §6.5).

8. **The PC slept, or its clock jumped.** What was waiting by then may have been meant for
   a window of long ago. The PC watches its wall clock, which counts the time asleep on
   every platform: before acting on anything, and at least four times a second, it checks
   that the clock has not moved on by more than 15 s, or back at all, since it last looked.
   If it has:
   - every release, every queued scan and a profile test still counting down are handed
     back, as `deferred` / `focus_changed`, which the phone never resends by itself;
   - a scan that has not typed its first key is stopped the same way, also if its `typing`
     is already written (§6.5): the typing thread looks at the clock again before that key.
     A scan already being typed is not interrupted by this rule; the focus watch and the
     lock checks of §7 still apply to it;
   - the connections are closed, and what they still carried is not processed. The phones
     connect again and `sync` says what became of each scan: the ones never processed come
     back `unknown` and follow rules 2 and 3.

   A clock stepped by NTP at worst does the same: it closes connections and hands the queue
   back, and never makes the PC type.

The Wayland portal and uinput backends give no focused-window information. They use the
countdown without a focus watch.

### 6.7 Several phones

- Each phone has its own session and its own seq space.
- The PC has one global FIFO. A scan's full keystroke sequence is typed atomically:
  scans from different phones never interleave.
- Per-phone order is preserved. Queue limit: 200 scans for all phones together, counting
  the scans of releases still counting down (then `deferred/queue_full`).
- Seq spaces and release IDs belong to a phone: two phones may use the same `seq` or the
  same release ID without any effect on each other. Each phone's release has its own
  countdown; blocks enter the FIFO in the order the countdowns end. Live scans of other
  phones are never held by someone else's countdown.
- Cancelling, a focus change, a drop, a replaced session (the same phone connecting again
  before the old connection died) or revoking a phone affects only that phone's scans. The
  last two hand back or drop its countdown: a newer session does not know about it. A scan
  of a revoked phone that is being typed does not count against the others (§6.5).
- The desktop window shows which phone sent each scan and, in the banner of each countdown,
  which phone it belongs to; the tray says how many phones are connected.

## 7. Input injection (PC)

A scan is rendered into a list of actions (`text`, `key` with modifiers, `delay`) and
handed to one backend. Before each scan, the PC checks the safety conditions of P6 and
waits up to 2 s for physical modifier keys to be released. Whenever something was waited
for before the first key (the modifiers, the focused window, a delay at the start of the
profile), the screen lock, secure input and BeepBridge's own focus are checked again; with
nothing to wait for they are checked once. Where the backend watches focus, the PC also
checks the focused window while it types (§7.1); where it does not, the screen lock
(§7.2).

| OS | Backend | Notes |
|---|---|---|
| Windows | `SendInput`, `KEYEVENTF_UNICODE` for text, virtual keys for special keys | Layout-independent. Cannot type into elevated windows (UIPI) unless BeepBridge runs elevated; documented, not worked around. Lock detection: the input desktop is not `Default` (locked or UAC secure desktop). |
| macOS | `CGEventPost` (HID tap) with `CGEventKeyboardSetUnicodeString`, in pieces of at most 20 UTF-16 units that never split a character; special keys use fixed virtual key codes (`kVK_*`) with modifiers as event flags | Layout-independent. Needs Accessibility permission: `AXIsProcessTrusted` is checked on start and before every scan, and the system prompt is shown once per run (first-run card with the exact steps, §15.2). Secure input: `IsSecureEventInputEnabled` → `deferred/secure_input`. Lock: `CGSSessionScreenIsLocked` of `CGSessionCopyCurrentDictionary`. Held modifiers: `CGEventSourceFlagsState`. **Focus** comes from the Accessibility API only (`AXFocusedApplication` → `AXFocusedWindow`; never window lists, so it never asks for Screen Recording): the identity is the process id plus the hash of the window element (not the title, which changes as the user types), or the process id alone when the application reports no window; a query that fails gives no identity (§7.1); the title shown is the window's `AXTitle`, or the application's name when the window has none. A key a Mac keyboard does not have (F21–F24) fails the scan before anything is typed; `Insert` types the Help key. |
| Linux X11 | XTest via `x11rb` | Characters missing from the keymap are typed by temporarily remapping a spare keycode (as `xdotool` does). Not used in a Wayland session, where it would only reach XWayland windows. |
| Linux Wayland | xdg-desktop-portal **RemoteDesktop** via `ashpd`: keyboard device, `persist_mode = 2`, `restore_token` stored in settings | First use shows the system dialog; later starts reuse the token without a prompt. If the portal lacks persistence (older portals), the dialog appears once per app start; the UI says so. Text is sent with `NotifyKeyboardKeysym` using Unicode keysyms. Wayland exposes neither the focused window nor the physical modifier state to clients, so those two checks are not possible there (BeepBridge's own window focus is still detected through its own window events). |
| Linux (manual) | `uinput` virtual keyboard through `/dev/uinput` (`libc` ioctls) | Opt-in in Settings, never chosen by `Auto`; takes effect after a restart. Works in any session, which is why it exists (wlroots compositors without RemoteDesktop, consoles). It sends keys, not characters: the table character → key (with Shift and/or AltGr) is built at start from the system's own layouts with libxkbcommon, by pressing the modifier keys found in the layout on a real xkb state, so there is no table of ours. Layout: Settings, preselected from `org.freedesktop.locale1` (`X11Layout`, `X11Variant`), then `XKB_DEFAULT_LAYOUT`, then `us`; the user can change it. Dead keys are not used: a character the layout cannot type (or that needs a dead key) makes the scan `failed` **before the first key goes out**, because all of the scan is resolved first. Named keys use fixed evdev codes. Screen lock comes from logind, as for the portal; there is no focus information. |

**Access to `/dev/uinput`.** It is root-only by default. BeepBridge documents (Settings, the
first-run card and the manual checklist) one way to grant it: a udev rule that tags the
device `uaccess`, so the logged-in user gets an ACL on it:

```
# /etc/udev/rules.d/70-beepbridge.rules
KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"
```

followed by `udevadm control --reload`, `modprobe uinput` and `udevadm trigger
--name-match=uinput` (and `uinput` in `/etc/modules-load.d/` to load the module at every
start). The file name must sort **before `73-seat-late.rules`**, where `uaccess` is acted
on; `70-` does. BeepBridge never recommends adding the user to the `input` group: that
group can also read every key typed on the computer, which is exactly what a keyboard
injector must not hand out.

Common settings: delay between characters (up to 50 ms, for remote desktops, slow web
apps and editors that lose input; default 15 ms on Windows, 0 ms on macOS and Linux),
delay between scans (default 0 ms). The delay applied between characters is the larger of
this setting and the profile's, which defaults to 0 ms on every platform.

The Windows default is not 0 because the new Notepad of Windows 11 loses or corrupts
characters typed without a pause (measured by hand: 5 ms fails; 10, 15 and 30 ms work).
15 ms leaves a margin over 10 ms and takes about 0.2 s for a 13-digit code. It applies
only while `settings.json` holds no value: a saved value is kept as it is, and the user
can lower it.

"Typed" means **keys delivered to the system** (the OS accepted all injected events), not
**text confirmed on screen**. BeepBridge cannot know whether the target application
processed them: an application can lose or corrupt characters of a scan reported as
`typed`. This limit is stated in the docs.

Lock detection on Linux uses the logind `LockedHint` property of the session.

### 7.1 Focus watch while typing

On the backends that report the focused window (Windows, macOS, X11), a scan stays in one
window.

- **Expected window.** For a released scan, the one in focus when its countdown ended
  (§6.6 rule 6). For a direct scan, the one in focus when it starts being typed, after the
  checks of P6. The test of the profile editor follows the same rule.
- **When it is read.** Before every character and every key, including the keys and text
  of the profile's `before` and `after`.
- **A read that is not the expected window** (another window, or no answer) is not yet a
  change: a window can read as none while another is being activated, and an application
  can be slow to answer. Nothing is sent, and the focus is read again every 5 ms for about
  150 ms. If it is the expected window again, typing goes on where it was; if not, it is a
  change. A direct scan whose first read fails waits the same way for a read that succeeds,
  and then makes the checks of P6 again. With the expected window at the first read, nothing
  is added. The limit does not cut short a read that blocks (on macOS a query can take
  0.5 s), and there is always at least one more read.
- **On a change.** Typing stops: nothing of the rest of the code and none of the
  `after` keys is sent. If nothing had been typed, the scan is `deferred` /
  `focus_changed`; otherwise it is `uncertain` / `focus_changed` and is never typed again
  by itself (§6.5). The rest of its release goes back as `deferred` / `focus_changed`.
  Direct scans waiting behind a stopped direct scan, or behind a release stopped part way
  through a scan, go back the same way: they were meant for the window the user left. A
  direct scan that reaches the PC afterwards is a new one and goes to the window then in
  focus.
- **Profiles that change window.** A profile whose keys open another window or dialog and
  then keep typing is stopped there too: the PC cannot tell this from the user switching
  window.

**macOS.** A query that fails (above all, no answer in time) is a failed read: it is never
taken for another window, nor as the window to type into. An application that answers that
it has no focused window, or does not implement the query, is identified by its process
alone, so direct scans and releases are typed into it.

**What it guarantees.** The read and the keystroke are two calls to the OS, not one. A
window that takes the focus between them receives that one character or key, and no more.
On X11 and macOS the focus is what the window manager or the Accessibility API reports,
which can lag the real change by a moment. On macOS with a character delay of 0, text is
sent in events of up to 20 UTF-16 units and the focus is read before each event, so up to
20 units can reach the new window; the `after` keys are still checked one by one.

**Cost.** One read per character. Measured on X11 (XWayland, a development laptop): about
50 µs a read, so about 4 ms for an 80-character code. Windows (`GetForegroundWindow`) and
macOS (Accessibility queries) have not been measured.

The Wayland portal and uinput backends report no focus, so none of this applies to them.

### 7.2 Screen lock while typing

On the backends without a focus watch (Wayland portal, `uinput`) a scan is typed in pieces
of one character or key, and the screen lock is looked at again between them.

- **When.** Before a character or key that comes 100 ms or more after the last look, and
  before the first one after a pause of the profile. A short code typed without a delay
  asks nothing more than before.
- **If it is locked.** Typing stops: nothing of the rest of the code and none of the
  `after` keys is sent. If nothing had been typed, the scan is `deferred` /
  `screen_locked`; otherwise it is `uncertain` / `focus_changed` (the protocol's one reason
  for a scan cut off) and is never typed again by itself. Both apps say that the window
  changed or the screen locked. Every scan still waiting, of any phone, goes back as
  `deferred` / `screen_locked`.
- **Before the first piece** the backend is asked whether it can type the whole scan, so
  that a character without a key in the `uinput` layout still fails with nothing typed.

**What it guarantees.** Up to 100 ms of typing can follow the lock, as far as logind knows
of it: with no delay between characters that can be many of them, or the whole of a short
code.

**Cost.** One logind query per 100 ms of typing. Measured on GNOME Wayland (a development
laptop, release build): median 1.2 ms, 95th percentile 1.3 ms, so about 1 % of the time
typing takes.

## 8. Profiles

Stored on the PC in `profiles.json`; pushed to phones with a global revision number.
Phones cache them read-only for offline scanning and pick the **active profile per
PC**.

```json
{
  "rev": 7,
  "items": [{
    "id": "3f0c…",
    "name": "Inventory",
    "before": [{"text": "LOT-"}, {"field": "lot"}, {"key": "Tab"}],
    "after":  [{"key": "Tab"}, {"field": "qty"}, {"key": "Enter"}],
    "fields": [
      {"id": "lot", "label": "Lot", "type": "text", "mode": "batch", "required": true},
      {"id": "qty", "label": "Quantity", "type": "number", "mode": "each", "default": "1"}
    ],
    "code": {"control": "strip", "charset": "unicode", "max_len": 512, "trim": true},
    "char_delay_ms": 0,
    "scan_delay_ms": 0
  }]
}
```

- Tokens: `{"text": "…"}`, `{"key": "Enter", "mods": ["ctrl"]}`, `{"field": "id"}`,
  `{"delay_ms": 200}`. Prefix and suffix are simply text tokens in `before` / `after`.
- Keys: Enter, Tab, Escape, Backspace, Delete, Insert, Home, End, PageUp, PageDown,
  arrows, F1–F24, Space; modifiers ctrl, alt, shift, meta.
- Field types: `text`, `number`, `choice` (list of options). Modes: `each` (asked after
  every scan) and `batch` (asked at batch start, fixed until changed or the batch ends).
- A field not referenced by any token is still asked, recorded and exported to CSV.
- **Definitions.** A field has an `id` (1–64 bytes, unique in the profile), a `label`
  (1–64 printable characters), a `type`, a `mode`, `required` (default false) and an
  optional `default` that must fit the field. A `choice` has 1–50 different options of up
  to 64 characters; `options` means nothing for other types. A number is
  `-?digits([.,]digits)?` and is typed as entered. At most 16 fields per profile and 256
  characters per value. A token that names a field the profile does not have, or any
  broken definition, makes the profile invalid: it is not saved, not imported and not
  loaded. The editor gives each new field a random ID, so a field added later never takes
  over the values of a deleted one. Labels, options and defaults are one line: no control
  characters and no U+2028 or U+2029.
- The PC always renders with its current profile, and it is the PC that decides whether
  the values of a scan can be typed. Every field is checked before anything is typed, also
  the ones no token uses:
  - A required field that is absent, blank or left with only control characters:
    `rejected/missing_field`. A default never fills in a required field on the PC.
  - A value that no longer fits its field (type or options changed):
    `rejected/missing_field`. A value over 256 characters: `rejected/too_long`.
  - An optional field the scan does not carry (a field added since the phone took the
    scan) is typed with its default, or as nothing. An optional field sent empty was left
    empty by the user and stays empty.
  - Values of fields the profile no longer has are ignored.
- If the profile no longer exists: `rejected/profile_missing`.
- Built-in profile "Default": code followed by Enter. Cannot be deleted.
- Import/export of `profiles.json` from the desktop window. Import accepts a whole
  export, a list of profiles or a single profile; items with the same ID are replaced
  and nothing is imported if any item is invalid. Import never deletes a profile.
- Limits: name ≤ 64 characters, ≤ 64 tokens per list, text tokens ≤ 256 characters; no
  control characters in names or text tokens (a key press is a `key` token). The whole set
  must fit in one `profiles` message (§6.1): a change that would make it larger is refused.
  An invalid save is refused whole and `rev` does not change. `rev` grows by one for every change
  that is written. A `profiles.json` that cannot be parsed is kept aside as
  `profiles.json.corrupt` and the built-in profile is used; invalid or duplicate items
  are dropped on load (and the revision grows, so phones fetch the repaired set). A U+2028
  or U+2029 saved in a label, option or default by an earlier version becomes a space on
  load instead.
- A phone lists a profile as not selectable only if it has a kind of field that app
  version does not know. A phone whose active profile disappears or becomes unselectable
  goes back to "Default" and tells the user once.
- **Preview and Test in 5 s** give every field a sample value: its default, else the
  first option, `1` for a number, or its label.
- **Test in 5 s** types a sample code with a saved profile after five seconds, through
  the same refusals as a real scan (§7). It is not a scan: it writes no ledger entry and
  appears neither in the recent scans nor in the scan log. Pausing stops it at any point
  before its first key, also while it waits.

## 9. Phone behaviour

### 9.1 Scanning

- Modes: **single** (one scan, show result, camera pauses) and **burst** (continuous).
  The scanner opens in the mode chosen in Settings and a button in the top bar switches
  it for the session; the mode is written on the camera view, not only shown by an icon.
  In both modes the camera reports every frame and the app decides what is a new scan.
- **Aim window**: only codes whose bounding box centre is inside the central rectangle
  are accepted; if several qualify, the one closest to the centre wins (a code without
  corner data, on a platform that gives none, cannot be judged and is accepted). Corners
  are mapped to the preview the way `BoxFit.cover` shows the image.
- **Duplicate guard** (setting): `after-leaving-frame` (default: the same value is
  accepted again only after it has been out of frame for ≥ 1 s), `never-in-batch`, or
  `cooldown` (N seconds, counted from the accepted scan). Only the code that won the
  aim window is judged. Modes where a refusal is not just the label staying in view
  (`never-in-batch`, `cooldown`) tell the user "Already scanned", at most every 3 s.
- A **batch** is a number per PC plus the values of its batch fields (§9.5): every scan
  records the batch it was captured in, "New batch" in the scanner menu starts the next
  one, and `never-in-batch` looks at the scans of the current batch (discarded ones do not
  count).
- Enabled formats are configurable (default: QR, EAN-13, EAN-8, UPC-A, UPC-E, Code 128,
  Code 39, ITF, DataMatrix; Code 93, Codabar, PDF417 and Aztec can be switched on). Fewer
  formats mean fewer misreads; at least one stays enabled.
- Binary-only codes (no text value) are rejected with a message.
- Feedback (§9.2) tells apart a scan that was typed, one left pending, and one that
  failed.
- The screen stays on while the scanner is open (setting).
- Manual entry: type a code when a label is unreadable; it goes through the same
  pipeline.

### 9.2 Scan states on the phone

`captured` → `sending` → `in PC queue` → **`typed`** (only now shown as sent)
Other ends: `pending` (offline/deferred/backlog), `rejected`, `failed`, `uncertain`,
`discarded`. Each row shows an icon, the code, time and reason when relevant.

Pending scans come in two classes, kept apart in storage, UI and rules:

- **Unsent** (`unsent`): never written to a connection (offline, PC paused or
  unavailable, behind a backlog, connection suspect), or the PC said it does not have it
  or will not type it (`deferred`, `unknown` in `sync`). Held only by the phone; it can be
  discarded. Icon: clock; label "Not sent".
- **Sent, unconfirmed** (`sent`, `queued`): written to a connection without a final
  status. The state is stored *before* the bytes are written, so a crash can never turn
  it back into unsent. It is listed in `hello.unconfirmed` and **cannot be discarded**
  until `sync` says what happened (`typed`, `uncertain`, `rejected`… or back to unsent on
  `unknown`/`deferred`). While disconnected it reads "Sent, not confirmed" with its own
  icon. The only way out without `sync` is **forgetting the PC**, whose dialog warns that
  N scans may already have been typed.

Feedback is given per outcome, never only at capture, so the user can tell by ear and
by eye whether a scan reached the PC:

| Outcome | When | Sound | Vibration | Visible notice |
|---|---|---|---|---|
| Captured | Code accepted by the scanner | none | one medium pulse | aim frame flashes |
| **Sent** | `typed` ack received | short high beep | none | row turns to the "typed" icon |
| **Pending** | Stored as pending at capture (offline, PC paused/unavailable, backlog exists), or a sent scan comes back `deferred`/`unknown`, or no `received` within 3 s | distinct two-tone falling chime | two short pulses | amber snackbar "Saved as pending — not typed" with the reason and pending count; amber badge on the scanner |
| Failed | `rejected`, `failed` or `uncertain` | low double buzz | long pulse | red snackbar with the reason, persistent until dismissed |

- `uncertain` with `focus_changed` is not a doubt: **part of the scan was typed**. Phone
  and PC say so ("Typed only in part") and tell the user to delete what was written before
  choosing Resend, which types the whole scan again.

- The pending and failed sounds are never the same as the sent sound, and the visible
  notice is shown even with sound and vibration off.
- Sound and vibration switches are global: it is not possible to silence pending or
  failed feedback while keeping the sent beep.
- In burst mode, consecutive pending notices merge into one ("5 pending"); each scan
  still plays its sound.
- When a backlog release finishes, one summary notice ("12 typed") with one sent beep,
  not twelve. The same goes for a `sync` that reports many scans typed at once. Scans
  handed back by a cancelled release or a focus change give one pending notice for the
  lot. So does a PC that stops answering in the middle of a release.
- Sounds are bundled short WAV files with distinct pitch and rhythm (not only volume).
- Vibration on Android drives the system vibrator (a channel to `MainActivity`), not
  `HapticFeedback`, which obeys the touch vibration setting: one 80 ms pulse, two of 80 ms
  or one of 500 ms. A new vibration replaces the running one and *pending* comes right after
  *captured*, so *pending* starts at once with a full pulse: two are felt even so. The usage
  is hardware feedback from API 33 and communication request before, neither of which touch
  vibration, silent mode or battery saver silences. iOS uses `HapticFeedback`.

### 9.3 Background

No foreground service. The connection lives while the app is in the foreground.
Scanning only happens in the foreground anyway, and the backlog rule makes delivery after
returning safe.

### 9.4 Local storage

SQLite: scans (all states, with field values, PC, profile, batch), the batch counter, the
values of the batch fields and the last value of each field (per PC), `seq` counters,
paired PCs (name, addresses, port, public key, active profile), cached profiles, and
settings in a key-value table (one store, one fewer dependency than shared
preferences). Secure storage: the phone's private key (device-only keychain item on
iOS). All of it is excluded from OS backups: on iOS as in §6.5, on Android with
`allowBackup=false` and data extraction rules that exclude every domain.

Each scan also keeps the **profile name and field labels** it was taken with, so that
history and exports still name them after the profile is changed or deleted on the PC; a
resend copies them from its original. Scans stored before this was recorded are given what
the PC's cached profiles say at upgrade, and keep the IDs where nothing is known.

**Deleting history** (clearing by hand, and retention) only removes settled scans: a final
state, and not an `uncertain` scan that nobody has resent or marked as typed. Pending and
sent-unconfirmed scans are never touched, and `next_seq` is never reset.

- A scan and everything resent from it form one chain, which is deleted whole or kept
  whole, and only if all of it can be deleted: an `uncertain` scan counts as dealt with
  only while the scan that resent it exists, so deleting that one alone would offer the
  original for "Resend" again and type it twice.
- **Retention** (30 or 90 days; by default history is kept until cleared) removes chains
  whose scans are all older than the limit and outside the current batch of their PC. It
  runs at start, when the app returns to the foreground, when the setting changes and when
  a batch ends.
- **Clearing by hand** removes a batch or everything. It may remove the current batch: it
  says so first, because `never-in-batch` then accepts its codes again. It also forgets
  the last values suggested for the fields of the PCs cleared (not the values of the
  current batch fields, which the next scans need).

### 9.5 Fields

The phone asks for the fields of the active profile; it keeps the values with each scan
and sends them all, an empty one for an optional field left blank.

- **`each` fields**: a bottom sheet after every code read, with the code on top. Numbers
  get a numeric keyboard, choices are chips, the default is filled in and the last value
  given is offered to be tapped, never filled in by itself.
- **`batch` fields**: asked in a sheet when the scanner opens with a batch that has not
  answered them and when a new batch starts; shown as chips on the scanner, each opening
  the sheet for that field. They last for the batch, app restarts included. A change
  applies to the scans taken afterwards only. If that sheet was dismissed, the next code
  asks for them first.
- **A scan is stored only once it is complete.** Until then it has no `seq`, is in no
  queue and nothing of it is sent. Cancel, or the back gesture, discards it and says so; a
  touch outside the sheet or a swipe does nothing. An app closed with the sheet open loses
  that code, which was never shown as pending or sent. Its age for the grace window
  (§6.6) counts from when it was read, not from when the sheet was confirmed.
- **While a sheet is open nothing else is captured.** The label that opened it is not read
  again until it has left the frame.
- The phone checks required, number, choice and length so that the user can fix the value
  at once; the PC checks again and decides (§8).
- **Values belong to the scan.** They survive restarts and the offline queue, "Resend"
  copies those of the original, and nothing changes them afterwards. They are shown with
  the scan in its detail and in Pending.
- **The profile changes on the PC.** With a sheet open: if its field definitions changed,
  or the profile is gone or can no longer be used, the sheet closes, the scan is discarded
  and a dialog says to scan it again. With scans already queued: the phone sends them as
  they are and the PC applies the rules of §8, so a scan is typed with the current tokens
  or rejected, never typed incomplete. Batch values that no longer fit are asked again.

## 10. CSV

### 10.1 Scan log on the PC

The PC records every scan it types, from all phones, in CSV files. The log is **on by
default** and can be switched off in Settings.

- Folder: `Documents/BeepBridge/` in the user's documents directory (Windows
  `%USERPROFILE%\Documents`, macOS `~/Documents`, Linux `$XDG_DOCUMENTS_DIR`, falling
  back to `~/Documents`). Another folder can be chosen with the system's folder dialog.
  The default folder is created when missing; a chosen one is not: if it is gone (a drive
  that is not plugged in), that is a failure, not a reason to write somewhere else.
- While the log is off, no row data is kept anywhere on the PC for it; switching it back
  on logs from the next typed scan. Scans typed while it was off are never logged.
- One file per day and profile: `YYYY-MM-DD_<profile-slug>.csv`, the day being that of
  `typed_at`. The slug holds the letters and digits of the profile name in lower case,
  with anything else as a single `-`, at most 40 characters, `profile` if nothing is left,
  and a `-profile` suffix for names Windows reserves (`CON`, `NUL`, `COM1`…), so that no
  name can leave the folder.
- A row goes to the highest numbered file of its day and profile that has the same header
  and formula guard and can be written; otherwise the next one is started, `_2`, `_3`, …
  So a changed field list, separator or guard, and a file locked by another program
  (typically Excel on Windows), all continue in a new file, and a header never lies about
  its rows. The PC records the guard each file was started with and never appends to a
  non-empty file it has no record of. A program that does not lock the file (LibreOffice
  on Linux, for instance) does not make the PC move on: saving from it overwrites what was
  appended meanwhile.
  The files are found by listing the folder and by asking for each name by its path, as
  some file systems list accented names decomposed.
- Columns: `typed_at`, `scanned_at`, `status`, `phone`, `device_id`, `seq`, `code` (as
  scanned), `format`, `profile`, then one column per field of the profile (label as
  header, and the value the profile was typed with).
- `status` is `typed`, or `uncertain` for scans whose typing was interrupted by a crash
  or a focus change (they may have been typed, whole or in part). Failed, refused and
  cancelled scans leave no row.
- **Durability.** The row's data is stored in the ledger database in the same transaction
  as `typing`, as a **pending log row** in a table of its own whose increasing ID is the
  order of typing: the rows of a phone that is removed or paired again stay. The final
  state and the row's status are written in one transaction, and the `ack` goes out then:
  **it does not wait for the CSV**, because the row is already safe. A separate thread
  appends the pending rows, oldest first, fsyncs, and removes them. It never holds the
  ledger lock while it touches the folder, so a slow or dead drive delays neither typing
  nor the answers to the phones.
- **After a crash.** On start, the row of an entry left in `typing` becomes `uncertain`.
  A row pending at start may already be in a file (the run ended between the append and
  the removal), so before appending it the PC looks for a complete record with the same
  `typed_at`, `device_id` and `seq` among the files of its day and profile, and cuts off a
  record left half written. `device_id` + `seq` alone does not name a row for ever: a
  phone that forgets the PC and pairs again starts at `seq` 1. Rows typed by the running
  app are never skipped.
- **If no file can be written** (folder removed, disk full, no permission, or no answer
  for 10 s), the PC **keeps typing** and warns prominently until the log recovers:
  - the tray icon switches to the attention state and its menu's first line reads
    "Scan log not saved: N rows pending" ("The scan log folder cannot be written" while
    nothing is pending); if typing itself is unavailable, that is shown instead;
  - one system notification when the failure starts (not one per scan), repeated only
    if it is still failing after 15 minutes;
  - a persistent red banner at the top of every window section, with the reason, the
    pending row count, "Retry now", "Choose another folder" and "Open folder". For a folder
    that does not answer, the reason on macOS also names an unanswered Documents permission
    dialog;
  - `state.warnings` includes `scan_log_failing`, so every connected phone shows a
    persistent banner "PC is not saving the scan log".
- The folder is also tried at start and when the settings change, so that a problem shows
  before the first scan.
- Pending rows are retried every 5 s, on "Retry now" and whenever a log setting changes.
  When writing works again they are appended in order, the warnings clear, and one
  notification says "Scan log recovered: N rows written". Ledger entries with pending rows
  are never purged.
- If another folder is chosen while the old one does not answer, writing moves on to the
  new one at once. A write that was stuck may still finish in the old folder, so that row
  can end up in both.
- Closing the app waits at most 2 s for pending rows; the rest are written at the next
  start.
- Switching the log off while rows are pending asks for confirmation ("Pending rows that
  will not be written: N") and, if confirmed, deletes them.
- BeepBridge never deletes or rotates these files; they belong to the user.
- The Status screen has "Open scan log folder".

### 10.2 Export from the phone

- Exported from the phone via the system share sheet: one batch (from its menu in
  History, whole whatever the filter) or a range of dates (local days, both included).
- Includes every state (`unsent`, `sent`, `queued`, `typed`, `rejected`, `failed`,
  `uncertain`, `discarded`), unlike the PC log.
- Columns: `scanned_at` (RFC 3339 local with offset), `code`, `format`, `pc` (the name the
  phone shows), `profile` (its name when scanned), `status`, `batch`, then one column per
  field label (union across profiles, in order of first appearance; a label a profile uses
  twice gets two columns).
- The file holds scanned codes. It is written to the app's cache directory and deleted at
  once if the share sheet is closed without picking anything; otherwise after 10 minutes,
  before the next export, at the next start or when history is cleared, whichever comes
  first.
- History retention: until the user clears it (setting: keep 30 days, 90 days, forever;
  default forever). A shorter time is asked about before it deletes (§9.4).

### 10.3 Common format rules

- RFC 4180 quoting, UTF-8 with BOM (Excel compatibility), CRLF line ends. Values with a
  comma, semicolon, tab, quote or line break are quoted whichever separator is in use, so
  that no spreadsheet splits one into a new cell. Separator setting on each app: by
  language (comma in English, semicolon in Spanish, matching Excel's locale; the default),
  comma or semicolon.
- Timestamps in RFC 3339, local time with offset.
- Formula-injection guard (default on): values starting with `=`, `+`, `-`, `@`, tab, CR,
  LF or one of the full-width signs `＝`, `＋`, `－`, `＠` get a leading `'`, headers and names
  included. Can be switched off for purely numeric
  workflows. On the PC a change starts a new file, so one file never mixes both styles.

## 11. Screens

### 11.1 Phone

1. **Welcome** (first run): what it does, camera permission rationale, language follows
   the system.
2. **PCs**: paired PCs with live status; "Add PC". Shown first when none is paired.
3. **Add PC**: scan the pairing QR, or "Enter manually" (address, port, 6-digit code).
   Shows the fingerprint after success.
4. **Scanner** (main): camera with aim window; top bar with PC name and connection
   state, active profile, single/burst toggle, torch; batch field chips (tap to edit);
   persistent banner for PC warnings (e.g. scan log failing);
   pending badge and backlog banner; last scans list with state icons; manual entry
   button.
5. **Field prompt**: bottom sheet after a scan for `each` fields; numeric keypad for
   numbers; remembers the last value as a suggestion. Batch start sheet for `batch`
   fields.
6. **Pending**: three lists. *Held by this phone* (backlog, with age and reason, tick boxes):
   Send all / Send selected (at most 200 per release) / Discard unsent; "Send" is refused
   with the reason while the PC is offline, paused or unavailable. *Waiting for the PC*
   (sent, unconfirmed): listed with the reason they cannot be discarded (§9.2). *May or may
   not be typed* (`uncertain`): "Resend" makes a new scan with a new `seq` (stored with
   `resent_of`; the old one is never sent again) and releases it with the countdown, or
   "Mark as typed" when the user checked the target. During an action that moves rows or
   changes buttons, and for half a second after it, this screen ignores taps, so a double
   tap never acts on what took their place. "Cancel" on a countdown banner does not wait
   for the action to end: it answers half a second after the tap that started it, even
   if the send is not over yet. The scanner shows a banner with
   Review / Send / Discard for the backlog, one for uncertain scans, and a countdown banner
   with Cancel while a release counts down; the pending badge opens this screen.
7. **History** (from the scanner's menu): the batches of each PC and their scans, newest
   first; filter by text (code or field value), state and PC; export a batch or a date
   range (§10.2); delete a batch or everything (§9.4).
8. **PC detail**: rename locally, choose profile (one active profile per PC; the choice
   is kept when the PC is paired again), fingerprint, forget (warns with the
   number of sent-unconfirmed scans that may already have been typed).
9. **Settings**: language, theme (system/light/dark), sound, vibration, keep screen on,
   duplicate guard, formats, grace window, CSV separator and formula guard, retention,
   and the entry to the About screen (§18).

### 11.2 Desktop

Tray icon reflects state: idle (no phones), connected, paused, attention needed
(missing permission, uncertain scans, scan log not writable). Tray menu: status line,
Pause/Resume typing,
Cancel scheduled typing (enabled while a countdown runs, when the icon also shows
the attention dot), Pair a phone…, Open BeepBridge, Quit. Closing the window keeps the app in the tray. The
tray icon is the logo, greyed when paused and with an amber dot when attention is needed.
Without a tray (GNOME without AppIndicator) closing the window minimizes it instead, so
the app stays reachable.

Window sections:

1. **Status**: a banner for every release counting down (phone, number of scans, seconds
   left, the window in focus, and Cancel); connected phones, typing state and reason, queue
   length, recent typed
   scans (phone, profile, time, status; code values masked by default, reveal on click),
   uncertain scans, scan log state and "Open scan log folder".
2. **Phones**: pair (QR + manual data + countdown), paired devices with fingerprint,
   last seen, rename, revoke.
3. **Profiles**: list; editor with token builder (text, key, field, delay), fields (add,
   edit, reorder, delete), code rules; live preview of the rendered sequence; "Test in 5 s"
   types a sample code. Deleting a field that a token uses asks first and removes its
   tokens too.
4. **Settings**: language, theme, PC name, port, mDNS, accept non-private networks,
   typing delays, backlog countdown (default 5 s), scan log on/off (default on) and folder,
   CSV separator and formula guard, Linux backend (auto/X11/portal/uinput) and "reset
   Wayland permission". The About screen is a discreet entry at the bottom of the
   navigation (§18).
5. **First-run checks**: Wayland permission, tray availability (GNOME without
   AppIndicator: explain and keep the window as the fallback UI), scan log folder
   writable; from phase 2, macOS Accessibility (with the ad-hoc signing note, §15.2).

Single instance (second launch focuses the window).

Not implemented: start at login, and a shortcut to the diagnostic log folder (§12 says
where it is).

### 11.3 Visual design

- Accent: logo red `#B02C1F`; amber `#FBAF37` only for warnings/attention.
- Neutral greys for surfaces; red is used for primary actions and the active state, not
  for large backgrounds. Error states use a distinct darker red plus an icon, never color
  alone.
- Light and dark themes following the system, with manual override. WCAG AA contrast.
- One typeface per platform (system font). Material 3 on the phone with a custom color
  scheme; on iOS, Material widgets are acceptable (sober, consistent with Android).

## 12. Settings locations

| OS | Directory |
|---|---|
| Windows (installer and portable) | `%APPDATA%\BeepBridge\` |
| macOS | `~/Library/Application Support/BeepBridge/` |
| Linux | `$XDG_CONFIG_HOME/beepbridge/` (config), `$XDG_DATA_HOME/beepbridge/` (ledger, logs) |

Files: `settings.json`, `profiles.json`, `devices.json`, `identity.key`, `ledger.db`,
`logs/` (diagnostic logs). JSON files are written atomically (temp file + fsync +
rename).

The CSV scan log is not settings and lives in the user's documents folder (§10.1).

## 13. Internationalisation

- Spanish and English from phase 1. Language follows the system; manual override.
- Phone: Flutter `gen-l10n` with ARB files. Desktop: one JSON dictionary per language,
  shared keys for messages that come from the Rust side (reasons, states).
- No string is shown to the user without a translation key.

## 14. Performance targets

| Metric | Target |
|---|---|
| Scan accepted → typed on PC (13-digit code, default settings, same LAN, idle queue) | < 300 ms p95 |
| Phone cold start → camera ready (mid-range Android) | < 1.5 s |
| Desktop idle with window closed, Linux | ~0 % CPU. Memory has no target: 164 MB resident, 38 MB of its own, as measured |
| Desktop installer / `.deb` | < 12 MB |
| Android APK per ABI | < 30 MB |

The memory figures are what a release build takes on Linux once the window has been closed
and the webview renderer is gone: `VmRSS` (resident, shared libraries included) and `RssAnon`
(the process's own) in `/proc/<pid>/status` of the `beepbridge` process. The WebKit network
process that stays beside it is not counted. `docs/testing/window-memory.md` shows how to see
what closing the window gives back.

The typing target covers a 13-digit code only. With longer codes the time grows with the
delay between characters (15 ms by default on Windows).

## 15. Releases (phase 4)

Owner pushes a tag `vX.Y.Z`; `release.yml` builds everything and attaches it to a
**draft** GitHub release with `SHA256SUMS`. The owner reviews and publishes; the workflow
never does. Run by hand (`workflow_dispatch`), it builds the same files and only uploads them
as workflow artifacts, kept 30 days, for the checklist in `docs/testing/v1.md`. Steps,
signing key and secrets: `docs/releasing.md`.

| Artifact | Build | Signing |
|---|---|---|
| Android APK (arm64-v8a, armeabi-v7a, universal = both) | `flutter build apk --split-per-abi` + universal | Release keystore from GitHub secrets |
| iOS IPA | `flutter build ios --release --no-codesign`, packaged as `Payload/Runner.app` zip | Unsigned (AltStore re-signs) |
| Linux `.deb` | Tauri bundler, in a Debian 12 container, repacked without Tauri's unused GStreamer plugin | — |
| macOS `.dmg` (universal) | Tauri bundler, `signingIdentity: "-"` | Ad-hoc, not notarized (§15.2) |
| Windows NSIS installer | Tauri bundler, current-user install, optional firewall rule | Unsigned |
| Windows portable `.exe` | Tauri binary, same `%APPDATA%` settings | Unsigned |

**One version** (SemVer) for all apps; the protocol version is independent. The workflow
fails when the manifests disagree, or when the tag is not `v` + that version. The number
after `+` in `mobile/pubspec.yaml` is Android's `versionCode` and iOS's build number: it is
raised in every release. All APKs of a version carry the same `versionCode`
(`force-version-code-ignoring-abi`; otherwise `--split-per-abi` offsets it per ABI, and the
universal APK would be a lower version than the installed one). Release APKs contain ARM
libraries only.

**Android signing.** One job builds unsigned APKs; a second one, the only job with the
secrets `ANDROID_RELEASE_KEYSTORE_B64`, `ANDROID_RELEASE_KEYSTORE_PASSWORD` and
`ANDROID_RELEASE_KEY_ALIAS`, signs them with `apksigner` and checks the certificate of each.
A tag without them fails: a release is never signed with the test or a debug key. A run by
hand without them uses the test key, and the file names end in `-testkey`.

**Workflow hardening.** Read-only token except in the job that creates the draft; actions
pinned by commit; no caches, so nothing built for a pull request reaches a release.

**Checks in the workflow.** No personal paths in any binary and no Apple developer team in
the Xcode project; the macOS checks of CI on the app, also inside the `.dmg`; the `.deb`
needs no newer glibc than 2.35 and installs, starts and is removed cleanly on Debian 12,
Ubuntu 22.04 and Ubuntu 24.04; the portable `.exe` imports no Visual C++ runtime; the
installer's firewall rule is added only when asked, survives an update and is removed.

From phase 2 the CI `macos` job already builds the universal (`universal-apple-darwin`) `.app`
with the ad-hoc signature, checks it (both architectures, `Signature=adhoc`, no team
identity, `NSLocalNetworkUsageDescription`, `NSDocumentsFolderUsageDescription`,
`NSBonjourServices`, minimum macOS 12, no home paths but the runner's in the binary) and uploads `beepbridge-macos-universal-<hash7>.zip`
as a workflow artifact for 3 days on every pull request and push to `main`.

Linux ships only as `.deb`; Flatpak comes later (it fits the portal model well).

### 15.1 Windows builds

Unsigned: SmartScreen shows "Windows protected your PC" on first run of both the installer
and the portable `.exe`; the user chooses "More info" → "Run anyway". The README and the
release notes say so, together with the `SHA256SUMS` to verify the download.

The Visual C++ runtime is linked into the `.exe`. WebView2 is required (part of current
Windows 10 and 11); where it is missing, the NSIS installer downloads Microsoft's bootstrapper,
and users of the portable `.exe` install it themselves.

The installer is per user and needs no elevation. Its last step **offers** a firewall rule,
which does need it (UAC): inbound, private profile only, for the installed `beepbridge.exe`
only, named after the install folder. Declining it, in the question or in UAC, leaves the
installation complete, and Windows asks when the app first listens. A silent installation
adds no rule unless run with `/FIREWALL`. The uninstaller removes the rule (UAC) and keeps
`%APPDATA%\BeepBridge\` unless the user ticks "Delete the application data".

### 15.2 Ad-hoc signed macOS builds

There is no Apple Developer ID. The app is ad-hoc signed and not notarized. Effects,
documented in the README, the release notes and the first-run check:

- **First launch**: Gatekeeper refuses to open it ("cannot be verified"). Recent macOS
  versions no longer offer right-click → Open for this; the user opens System Settings
  → Privacy & Security → "Open Anyway", or runs
  `xattr -dr com.apple.quarantine /Applications/BeepBridge.app`.
- **Accessibility permission after every update**: macOS ties the permission to the code
  signature, and an ad-hoc signature changes with every build. After each update the old
  entry may still look enabled but no longer works. The user must remove BeepBridge from
  System Settings → Privacy & Security → Accessibility and add it again. The app checks
  `AXIsProcessTrusted()` on start and, if false, shows these exact steps instead of
  failing silently; the phone sees `unavailable/permission_missing`.
- **Local network prompt**: macOS may ask for local network access (mDNS, LAN
  connections); refusing it breaks discovery and connections, and the first-run check
  says so.
- No auto-update is planned, so these steps happen only when the user installs a new
  version by hand.

## 16. Phases

Each phase ends with a usable build and updated docs.

### Phase 1 — Pair, scan, type, confirm

- `bb-core`: framing, SPAKE2 + Noise XXpsk3 pairing, Noise IK sessions, messages,
  ledger semantics; test vectors.
- Desktop targets: **Linux Wayland (portal), Linux X11 and Windows**. Server, pairing
  UI (QR + manual), paired devices, ledger with purge watermark, injectors for those
  three, tray with pause, Default profile only.
- Phone: pairing (QR + manual), single-mode scanning, send, state list up to `typed`,
  reconnection, mDNS, and per-outcome feedback (sent / pending / failed sounds and
  notices, §9.2), since scans can already end up pending after a dropped connection.
- Safety refusals (P6). Spanish and English, light and dark.
- Backlog in phase 1 can only be **discarded**: no grace window, release or countdown
  yet. After a drop, unsent scans stay on the phone and new scans queue behind them until
  they are discarded (rule 4 of §6.6 holds). Sent-unconfirmed scans are resolved by
  `sync` (§9.2).
- CI (`ci.yml`, on every PR and every push to `main`): `cargo fmt --check`,
  `clippy -D warnings` and tests for the Rust workspace on Linux; the desktop UI type
  check and build; `flutter analyze` and `flutter test`; a release-mode Android build
  uploaded as `beepbridge-android-<short-sha>.apk` (3-day retention), signed with a
  fixed **test** key kept in GitHub secrets (never in the repo) so each test APK updates
  the previous one without uninstalling (forks without the secrets get a debug-signed
  APK; the release key is separate and arrives in phase 4); and a Windows job that builds the desktop app with `tauri build --no-bundle` and uploads
  `beepbridge-windows-x64-<short-sha>.exe` as a workflow artifact (3-day retention,
  unsigned test build) so it can be downloaded and tried.
- Done when: pairing works both ways on the three desktop targets; killing the PC or
  the Wi-Fi mid-scan never types twice and never shows "typed" for an untyped scan.

### Phase 2 — Burst, queue, profiles, several phones, macOS

Status: implemented. Protocol 1.1 (additive over 1.0: `cancel{release}`, the reasons
`focus_changed` and `release_cancelled`) is described in §6 and `docs/protocol.md`; manual
checks are in `docs/testing/v1.md`. iOS was not tested in this phase (phase 4).

- Burst mode, aim window, duplicate guard.
- Offline queue, grace window, backlog with release and 5 s countdown, focus watch
  (protocol 1.1).
- Profiles editor on the PC (text, key and delay tokens, code rules, live preview, test,
  import/export), sync to phones, active profile per PC.
- Several phones with the global FIFO. `uinput` manual backend.
- **macOS**: injector, Accessibility first-run check with the ad-hoc signing steps
  (§15.2), secure input detection, and a macOS CI job.

### Phase 3 — Fields and CSV

Status: implemented; manual checks in `docs/testing/v1.md`.

- Field definitions, `each`/`batch` modes, batch lifecycle on the phone.
- CSV scan log on the PC, on by default (§10.1), with the failure warnings and
  recovery of pending rows.
- History screen on the phone, CSV export, retention.

### Phase 4 — Releases

Status: implemented; manual checks in `docs/testing/v1.md`. The iOS app builds in CI and has
not been tried on a device.

- `release.yml`, signing secrets, packaging, NSIS firewall rule, README install guides
  (AltStore, SmartScreen, Gatekeeper and Accessibility after updates, Wayland
  permission, AppIndicator).

### Later

- Flatpak for Linux.

- Outgoing webhook per profile (POST JSON to a LAN URL in addition to or instead of
  typing).
- Signed iOS builds (App Store or TestFlight), enabled by the license exception.

## 17. Testing

- `bb-core`: unit tests, handshake test vectors, property tests for framing and message
  parsing, fuzzing of the decoder.
- `bb-desktop`: integration tests with a fake phone client and a recording injector:
  duplicates, crash between `typing` and `typed`, reconnect with `unconfirmed`, backlog
  release, multi-phone ordering, purge watermark (a retransmitted `seq` at or below
  `purged_through` is never typed), scan log recovery after a crash at each step
  (no lost and no duplicated row), locked log file rollover, unwritable folder (typing
  continues, warnings raised, pending rows written in order on recovery), log switched
  off (no row data kept), a folder that does not answer (typing and `ack` go on), rows
  kept when a phone is removed, upgrade from the previous ledger schema, a release handed
  back while its scans are still arriving (slow ledger), a PC that slept or whose clock was
  set (fake clock: nothing is typed).
- Phone: feedback mapping (each scan outcome plays the right sound and notice; pending
  and failed never use the sent sound), and the grace window with the phone's clock set
  back or forward, and across a restart of the app.
- Injectors: manual test checklist per OS (no CI display server for all of them).
- Phone: widget tests for state rendering and dedup logic; integration test against a
  desktop core running in CI; history deletion and retention (nothing open is removed,
  resend chains stay whole), CSV export and its temporary file, database upgrades.

## 18. Licensing and dependencies

- `LICENSE` (GPL-3.0) plus `LICENSE-EXCEPTION` (section 7 additional permissions for
  ML Kit and app store distribution).
- Contributions are accepted under the same terms (GPL-3.0 with the same additional
  permissions); stated in `CONTRIBUTING.md`. Without that, the exception would not cover
  contributed code. No DCO sign-off is required; opening a PR implies acceptance.
- Copyright holder: Diego Cancela.
- Third-party dependencies must be under licenses compatible with GPL-3.0 *and* with
  app store distribution: MIT, BSD, Apache-2.0, ISC, Zlib, MPL-2.0. No third-party
  GPL/LGPL/AGPL code in the mobile app, since its authors have not granted our exception.
- Every dependency added must be justified against the lightness goal.
- The About screen of each app shows the version, "GPL-3.0", "Created by diegocancela.cc"
  (link to https://diegocancela.cc) and a link to the repository. Below them, as a
  secondary entry, the third-party licences: Rust crates (from `cargo metadata`), the npm
  packages Vite bundles and, on the phone, Dart packages (Flutter's own registry). The
  Rust and npm data is generated by `desktop/scripts/licenses.mjs` and committed; CI
  fails when it is stale, when a dependency has no licence text or when its licence is not
  on the allow list. Besides the licences above, the script accepts Unicode-3.0 (the
  Unicode data tables behind `unicode-ident` and ICU) and 0BSD, MIT-0, CC0-1.0 and
  Unlicense as one alternative of a dual licence.
- F-Droid is not a target while ML Kit is used (proprietary).
