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
