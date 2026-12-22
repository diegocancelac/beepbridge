# BeepBridge

Use your phone as a wireless barcode and QR scanner. Scan with the phone camera and
BeepBridge types the code into the focused application on your PC, as a keyboard
would. Local network only: no accounts, no cloud, no telemetry.

- **Phone app** (`mobile/`, Flutter): pairing, scanning, sending, per-outcome feedback.
- **Desktop app** (`desktop/`, Tauri 2 + Svelte 5): tray, window, server, typing.
- **Core** (`core/bb-core`, Rust): protocol, pairing (SPAKE2 + Noise), sessions
  (Noise IK), framing and message validation, shared by both apps.

The specification is [`docs/SPEC.md`](docs/SPEC.md); the wire format is
[`docs/protocol.md`](docs/protocol.md) (generated from the core's tests).

## Status

Phases 1 and 2: pair, scan, type, confirm on Linux (Wayland portal, X11 and an opt-in
`uinput` backend), Windows and macOS, with an Android app. Phase 2 adds burst scanning,
the offline queue with a grace window, backlog release with a countdown, profiles edited on
the PC and several phones at once. Phase 3 adds fields (quantity, lot…) asked on the phone
and typed with each scan, a CSV scan log on the PC (on by default, can be switched off) and
a history on the phone with CSV export. Not released yet; test builds come from CI.

A scan is shown as sent on the phone only when the PC reports it **typed**. The PC
keeps a ledger so a scan is typed at most once; when it cannot tell (a crash in the
middle of typing), the scan is reported as uncertain instead of being typed again.

## Try a test build

Every pull request and every push to `main` builds artifacts in GitHub Actions (CI
workflow → run → Artifacts, kept 3 days):

- `beepbridge-android-<sha>.apk`: Android 7.0+. Signed with a fixed **test** key, so a
  newer test APK installs over the previous one. Not the release key.
- `beepbridge-windows-x64-<sha>.exe`: portable, unsigned. SmartScreen warns about
  unknown publishers: "More info" → "Run anyway". Allow it on **private** networks when
  the firewall asks.
- `beepbridge-macos-universal-<sha>.zip`: `BeepBridge.app` for Apple silicon and Intel,
  signed ad hoc and not notarized. Gatekeeper refuses it at first: System Settings →
  Privacy & Security → "Open Anyway" (or `xattr -dr com.apple.quarantine
  /Applications/BeepBridge.app`). Grant it Accessibility in Privacy & Security; after
  installing a newer build, remove it from that list and add it again, because macOS ties
  the permission to the exact build. Allow local network access when asked.

Linux: build it (below). On GNOME, tray icons need the AppIndicator extension; without
it, closing the window minimizes it instead. On Wayland the system asks once for
permission to control the keyboard: choose Allow and keep "Remember" on.

The phone and the PC must be on the same network (a VM needs bridged networking).

## Build

Requirements: Rust 1.100, Node 24+, Flutter 3.50 with the Android NDK 28.2 and JDK 17.
On Debian/Ubuntu the desktop app also needs `libwebkit2gtk-4.1-dev`,
`libayatana-appindicator3-dev` and `librsvg2-dev`.

```sh
# Rust workspace: core, desktop logic, injectors, Tauri shell, FFI
cargo test --workspace

# Desktop app
cd desktop
npm ci
npx tauri dev                # or: npx tauri build (Linux .deb, Windows .exe)

# Phone app (see mobile/README.md)
cd mobile
flutter test
flutter build apk --release --target-platform android-arm64
```

Manual checks for each keyboard backend are in
[`docs/testing/manual-injectors.md`](docs/testing/manual-injectors.md), and the phase 2
checklist per block and system is in [`docs/testing/phase-2.md`](docs/testing/phase-2.md),
and the checks for phase 3 in [`docs/testing/phase-3.md`](docs/testing/phase-3.md). For protocol work
without a phone: `cargo run -p bb-desktop --example fake_phone` and
`--example headless_pc`.

Icons are generated from `assets/icon/icon.png` (desktop: `npx tauri icon
../assets/icon/icon.png -o src-tauri/icons` in `desktop/`; phone: `dart run
flutter_launcher_icons` in `mobile/`).

## License

GPL-3.0 with additional permissions (see [`LICENSE`](LICENSE) and
[`LICENSE-EXCEPTION`](LICENSE-EXCEPTION)). Copyright Diego Cancela.
