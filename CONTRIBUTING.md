# Contributing

Thanks for helping. A few rules keep BeepBridge reliable and light.

## Licence of contributions

BeepBridge is GPL-3.0 with the additional permissions in `LICENSE-EXCEPTION` (ML Kit and
app store distribution). By opening a pull request you agree that your contribution is
licensed under the same terms, including those additional permissions; otherwise the
exception would not cover your code. No DCO sign-off is required.

## Before you change behaviour

`docs/SPEC.md` is the source of truth. Read the relevant section first. If your change
contradicts it, update the spec in the same pull request (or add a short record in
`docs/adr/`).

Priorities, in order: reliability, lightness, features.

## Development

The [README](README.md#building-from-source) lists what to install. `mobile/README.md` covers
the phone app.

```sh
(cd desktop && npm ci && npx tauri dev)   # the desktop app, reloading as you edit
```

Without a phone, two command-line tools stand in for either end:

```sh
cargo run -p bb-desktop --example fake_phone -- pair 'beepbridge://pair?…'   # link from the window
cargo run -p bb-desktop --example fake_phone -- scan 8412345678905 'Ñandú €5'
cargo run -p bb-desktop --example headless_pc
```

`fake_phone release A B C` sends a queue with its countdown, and `release --cancel-after 2 A B C`
cancels it after 2 s.

Icons are generated from `assets/icon/icon.png`, never drawn: `npx tauri icon
../assets/icon/icon.png -o src-tauri/icons` in `desktop/`, and `dart run flutter_launcher_icons`
in `mobile/`.

Manual checks on real devices are in [`docs/testing/v1.md`](docs/testing/v1.md), and releases are
described in [`docs/releasing.md`](docs/releasing.md).

## Test builds

Every pull request and every push to `main` builds artifacts in GitHub Actions (CI workflow →
run → Artifacts, kept 3 days):

- `beepbridge-android-<sha>.apk`, signed with a fixed **test** key: a newer test APK installs
  over the previous one. It is not the release key, so uninstall a test build before installing
  a release, which deletes pairings and pending scans.
- `beepbridge-windows-x64-<sha>.exe`, portable and unsigned.
- `beepbridge-macos-universal-<sha>.zip`, with `BeepBridge.app` signed ad hoc.

The warnings and permissions of the [installation steps](README.md#installation) apply to them
too. There is no Linux artifact: build it. A phone in a virtual machine needs bridged
networking.

## Code

- Protocol, pairing, crypto, framing and message validation live only in
  `core/bb-core` (Rust, no I/O). Never reimplement them in Dart or TypeScript.
- Desktop logic lives in `desktop/bb-desktop` and `desktop/bb-inject` and is tested
  without Tauri. `desktop/src-tauri` stays thin; `desktop/ui` is Svelte 5 + TypeScript
  without a component library.
- Every user-visible string exists in Spanish and English (ARB files on the phone, JSON
  dictionaries on the desktop).
- Never log scanned codes or field values in diagnostic logs.
- Everything in the repository is written in English.

## Dependencies

Every new dependency must be justified (what it saves us, its size, its maintenance)
and use one of these licences: MIT, BSD, Apache-2.0, ISC, Zlib, MPL-2.0 (plus
Unicode-3.0 for Unicode data tables; see SPEC §18). No third-party
GPL, LGPL or AGPL code in the mobile app. Crypto crates are pinned exactly; upgrading one
means reading its changelog and diff, keeping the pairing test vectors passing and
updating SPEC §5.8 in the same pull request.

The third-party licence texts shown by the About screens are generated, never edited by
hand: after changing a Rust or npm dependency run `npm run licenses` in `desktop/` and
commit `desktop/ui/src/generated/third-party.json` and `mobile/assets/licenses/rust.json`
(CI fails when they are stale, or when a dependency has a disallowed licence or no
licence text). Dart packages are covered by Flutter's own licence registry.

Desktop dependencies added after the first release of the window, and why:

| Crate | Why |
|---|---|
| `tauri-plugin-dialog` | The system's folder dialog for "Choose another folder" of the scan log (Apache-2.0/MIT, Tauri team). Called from Rust only, so the window gets no dialog or file permission. Brings `rfd` (MIT) and `tauri-plugin-fs` (Apache-2.0/MIT). |
| `libc`, `windows-sys` | Already in the tree; the scan log needs the local time offset, and a time crate would be a new dependency. |
| `tracing-subscriber` (tests of `bb-desktop`) | Already used by the app; a test captures the diagnostic log to prove that scanned values are not in it. |

Phone app dependencies and why:

| Package | Why |
|---|---|
| `flutter_rust_bridge` | Calls `bb-core` from Dart (the only protocol implementation). |
| `mobile_scanner` | Camera barcode reading (ML Kit on Android, bundled model: no download). |
| `sqflite` | Scans, `seq` counters, paired PCs and settings, written durably. |
| `flutter_secure_storage` | The phone's private key in Keystore/Keychain-backed storage. |
| `audioplayers` | The three feedback sounds (sent, pending, failed). |
| `wakelock_plus` | Keep the screen on while scanning (setting). |
| `nsd` | Find a paired PC by mDNS when its address changed. |
| `intl`, `flutter_localizations` | Spanish and English. |
| `path` | Database path. |
| `share_plus` | The system share sheet for the CSV export (BSD-3-Clause, Flutter Community Plus). The platform has no Flutter API for it. |
| `path_provider` | The cache directory the exported file lives in until it has been shared (BSD-3-Clause, Flutter team; already in the tree through `audioplayers`). |
| `url_launcher` | Opens the author and source links of the About screen in the system browser (BSD-3-Clause, Flutter team). |

## Checks

CI runs on every pull request and every push to `main`; make sure these pass locally:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
(cd desktop && npm run check && npm run build)
(cd mobile && flutter analyze && flutter test)
```

Commits follow Conventional Commits (`feat(core): …`, `fix(mobile): …`), small and in
English.
