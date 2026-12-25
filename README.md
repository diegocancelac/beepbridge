<p align="center">
  <img src="docs/icon.png" width="128" height="128" alt="BeepBridge icon">
</p>

<h1 align="center">BeepBridge</h1>

<p align="center">Your phone as a wireless barcode scanner: scan a code and your computer types it wherever the cursor is.</p>

<p align="center">
  <a href="https://github.com/diegocancelac/beepbridge/releases/latest"><img src="https://img.shields.io/github/v/release/diegocancelac/beepbridge" alt="Latest release"></a>
  <a href="https://github.com/diegocancelac/beepbridge/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/diegocancelac/beepbridge/ci.yml?branch=main&label=CI" alt="CI status"></a>
  <a href="https://github.com/diegocancelac/beepbridge/releases"><img src="https://img.shields.io/github/downloads/diegocancelac/beepbridge/total" alt="Downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="License: GPL-3.0"></a>
  <img src="https://img.shields.io/badge/platforms-Android%20%7C%20iOS%20%7C%20Windows%20%7C%20macOS%20%7C%20Linux-lightgrey" alt="Android, iOS, Windows, macOS and Linux">
  <img src="https://img.shields.io/badge/Flutter-3.50-02569B?logo=flutter&logoColor=white" alt="Flutter 3.50">
  <img src="https://img.shields.io/badge/Tauri-2-24C8D8?logo=tauri&logoColor=white" alt="Tauri 2">
  <img src="https://img.shields.io/badge/Rust-1.100%2B-000000?logo=rust" alt="Rust 1.100 or later">
</p>

<p align="center"><a href="README.es.md">Leer en español</a></p>

BeepBridge has two parts: an app on the phone that reads codes with the camera, and an app on
the computer that receives them and types them, as a USB scanner in keyboard mode would. It is
meant for anyone who enters codes into a spreadsheet, a stock program or a web form and has a
phone at hand.

## Features

- **Types into the focused application.** Nothing to integrate: if you can type there, a scan can
  go there.
- **Tells you what happened.** The phone shows a scan as sent only when the computer reports it
  **typed**, and pending or failed scans look and sound different.
- **At most once.** The computer records each scan before typing it. When it cannot know whether
  one went through, it says so instead of typing it again.
- **Keeps what it could not send.** Scans taken offline wait on the phone. Older ones are only
  typed when you send them, after a countdown you can cancel.
- **Profiles.** Choose what is typed around each code: text, keys such as Tab or Enter, pauses
  and fields.
- **Fields.** Ask on the phone for a quantity, a lot or a choice, and type it with the code.
- **CSV log and history.** The computer keeps a CSV log of typed scans, which you can switch off.
  The phone keeps a history you can export.
- **Several phones** can send to the same computer.
- **Over your own network.** Phone and computer talk directly and encrypted, with no account and
  no server. [Privacy](#privacy) explains what Google's scanning library sends on Android.
- **English and Spanish**, light and dark.

<!--
## Screenshots

<p align="center">
  <img src="docs/screenshots/desktop-status.png" width="640" alt="The BeepBridge window: status, connected phones and recent scans">
  <img src="docs/screenshots/desktop-profiles.png" width="640" alt="The profile editor on the computer">
  <img src="docs/screenshots/phone-scanner.png" width="260" alt="The scanner on the phone">
  <img src="docs/screenshots/phone-pending.png" width="260" alt="Pending scans on the phone">
</p>
-->

## Requirements

- A computer with one of:
  - Windows 10 1809 or later, x64.
  - macOS 12 or later, on Apple silicon or Intel.
  - Debian 12 or later, or Ubuntu 22.04 or later, x64, on Wayland or X11.
- A phone with Android 7.0 or later (ARM), or an iPhone with iOS 15 or later (see
  [Known limitations](#known-limitations)).
- Both on the same local network.

## Installation

Install the app on the computer and on the phone. Every file is attached to the
[latest release](https://github.com/diegocancelac/beepbridge/releases/latest), with a
`SHA256SUMS` file to check them: `sha256sum -c --ignore-missing SHA256SUMS` on Linux,
`shasum -a 256 <file>` on macOS, `Get-FileHash <file>` in PowerShell.

### Android

1. Download `beepbridge-<version>-android-arm64-v8a.apk`, which suits most phones.
   `armeabi-v7a` is for 32-bit ones; `universal` works on both.
2. Open it and, when Android asks, allow that app to install others.

A newer APK installs over the old one and keeps your data. Uninstalling deletes pairings and
pending scans.

### iPhone, with AltStore

The `.ipa` is not signed, so it is installed with [AltStore](https://altstore.io).

1. Install AltStore on the iPhone with AltServer on a Mac or Windows PC.
2. Open `beepbridge-<version>-ios-unsigned.ipa` with AltStore.
3. Trust your developer profile in **Settings › General › VPN & Device Management**, and turn on
   Developer Mode if asked.
4. Allow camera and local network access.

With a free Apple ID the app stops opening after 7 days until AltStore refreshes it.

### Windows

Run `beepbridge-<version>-windows-x64-setup.exe`, which installs for your user without an
administrator, or run `…-windows-x64-portable.exe` as it is.

- **SmartScreen.** Both files are unsigned, so Windows shows "Windows protected your PC". Choose
  **More info**, then **Run anyway**.
- **Firewall.** The installer offers to add a rule for private networks; that step alone asks for
  an administrator. Without it, allow BeepBridge on **private** networks when Windows asks.
- **WebView2.** Current Windows 10 and 11 include it. Where it is missing, the installer downloads
  it from Microsoft; for the portable file, install the *Evergreen WebView2 Runtime* yourself.

### macOS

Open `beepbridge-<version>-macos-universal.dmg` and drag BeepBridge to **Applications**.

The app is signed ad hoc and not notarized by Apple, so Gatekeeper stops the first launch.
Close the warning without moving the app to the Trash, then:

- **macOS 15 or later:** **System Settings › Privacy & Security › Open Anyway**.
- **macOS 12 to 14:** right-click BeepBridge in Applications and choose **Open**.
- **Any version, from Terminal:**

  ```sh
  xattr -dr com.apple.quarantine /Applications/BeepBridge.app
  ```

macOS then asks for some permissions:

- **Accessibility**, needed to type: **System Settings › Privacy & Security › Accessibility**.
- **Local network**, needed for the phone to connect.
- **Documents folder**, where the CSV log is saved.

**After every update**, remove BeepBridge from the Accessibility list with **−** and add it again.
macOS ties the permission to the exact build: the old entry still looks enabled but no longer
works.

### Linux

```sh
sudo apt install ./beepbridge-<version>-linux-amd64.deb
```

- **Wayland permission.** The system asks once for permission to control the keyboard. Allow it
  and keep "Remember" on.
- **Tray icon.** GNOME needs the AppIndicator extension. Without it, closing the window minimizes
  it and BeepBridge keeps running.
- **Firewall.** If you use one, allow TCP 47120–47129 and UDP 5353 from your local network.
- **Without a desktop portal.** **Settings** offers a virtual keyboard (`uinput`). It needs a udev
  rule, and the app shows the steps.

To remove it: `sudo apt remove beepbridge`. Your settings stay in your home folder.

## Usage

### Pairing

1. On the computer, open **Phones › Pair a phone**. It shows a QR code, and next to it the
   address, port and a 6-digit code.
2. On the phone, tap **Add PC** and scan the QR, or choose **Enter manually** and type the three
   values. Both ways are equally secure.
3. Check that the fingerprint on the phone matches **This PC** on the computer's **Status**
   screen.

The pairing window closes after five minutes or three wrong codes. A phone can be paired with
several computers, and sends to the one you choose.

### Scanning

Click where you want the code on the computer, then point the phone at it.

- **Single** pauses after each scan, until you tap to go on. **Burst** keeps scanning.
- A label that stays in view is not read again. **Settings** offers other duplicate rules and
  which barcode formats to read.
- **Type a code** enters one by hand, and there is a torch button.

| On the phone | What it means |
| --- | --- |
| Typed | The computer handed the keys to the system. |
| Pending | Not typed. It waits, with the reason shown. |
| Rejected, Failed | Not typed, or typing went wrong. The reason is shown. |
| Uncertain | The computer cannot know whether it was typed. |
| Typed only in part | The focused window changed, or the screen locked, while typing. |

**Typed** means the keys were delivered to the operating system, not that the text was checked on
screen. An application that ignores keys, or a cursor that is not in a text box, still counts as
typed.

The computer does not type while its screen is locked, while the BeepBridge window has the focus,
while typing is paused from the tray, during macOS secure input (a password field), or, on
Windows, macOS and X11, while a modifier key is held down. Those scans come back to the phone as
pending.

### Queue and sending

Without a connection, or while typing is paused, scans stay on the phone. After a short
interruption, by default up to 10 seconds, they are sent again by themselves. Older ones wait in
**Pending scans**, and new scans queue behind them so the order never changes.

1. On **Pending scans**, choose **Send all** or tick some and send those.
2. The computer counts down, 5 seconds by default. Click the window you want during that time.
3. **Cancel** on the phone, in the BeepBridge window or in the tray menu stops it.

For an **uncertain** scan, look at the target application: choose **Mark as typed** if the text is
there, or **Resend** to send it as a new scan. If only part of it is there, delete that first.

### Profiles

Profiles are edited on the computer, in **Profiles**, and chosen on the phone, on the screen of
the paired PC. The default one types the code followed by Enter.

A profile says what goes before and after the code, and which characters are accepted. **Test in
5 s** types a sample where you click. Profiles can be exported and imported as JSON.

Whatever the phone sends is typed as text. Only the profile, on the computer, presses keys.

### Fields

A profile can ask for values: text, a number or one of a list, optionally with a default. Each
field is asked either after every scan or once per batch (**New batch** starts another one), and
typed where the profile places it.

### CSV log and history

On the computer, typed and uncertain scans are saved to `Documents/BeepBridge`, one CSV file per
day and profile. It is on by default; **Settings** changes the folder and separator or switches it
off. If a file is open in another program, the next rows go to a new one (`_2`). If the folder
cannot be written, typing goes on, a warning appears and the rows are written later.

On the phone, **History** lists every scan with its state. You can search it, export it as CSV by
batch or by dates, and choose how long to keep it.

## Troubleshooting

- **The phone cannot reach the computer.** Check that both are on the same network (guest Wi-Fi
  often keeps devices apart), that BeepBridge is running and that the firewall lets it through.
  If your network uses public addresses, turn on **Accept connections from non-private
  networks**.
- **Scans stay pending.** The phone shows why. Unlock the computer, leave the BeepBridge window,
  resume typing or grant the permission it names.
- **macOS stopped typing after an update.** Remove BeepBridge from the Accessibility list and add
  it again.
- **Wayland keeps refusing.** Use **Settings › Reset Wayland permission** and allow it again.
- **Nothing appears in one window on Windows.** A window running as administrator does not accept
  keys from a program that is not.
- **An application loses characters.** Raise **Delay between characters** in **Settings** or in
  the profile.
- **Wrong characters with `uinput`.** Set the keyboard layout in **Settings**.
- **The scan log warning stays.** Use **Retry now** or **Choose another folder**.

Diagnostic logs, which hold no scanned values, are in the `logs` folder of `%APPDATA%\BeepBridge\`
(Windows), `~/Library/Application Support/BeepBridge/` (macOS) or `~/.local/share/beepbridge/`
(Linux).

## Known limitations

- **Typed is not verified on screen.** See [Scanning](#scanning).
- **Modifier keys are checked only before typing starts.** One pressed halfway through a scan is
  not noticed and can turn the rest into shortcuts. On Wayland and `uinput` they are not checked
  at all.
- **On Wayland and `uinput` a change of window is not noticed.** Keys go to whatever has the focus
  at that moment, so the countdown is the only guard.
- **On Windows, macOS and X11 only a change of window is noticed**, not a move to another field or
  browser tab inside it.
- **A screen locked mid-scan is not noticed at once.** On Wayland and `uinput` the lock is looked
  at every tenth of a second, so what is typed in that time, which can be a whole short code, can
  still follow it. On Windows, macOS and X11 typing stops only if the lock changes the focused
  window, which has not been tried with X11 screen lockers.
- **On a Mac, an application that does not answer Accessibility** leaves scans in Pending.
- **macOS may ask for the Documents folder again** after an update.
- **The iPhone app has not been tried on a device.** It is only built.
- **X11 has not been tried on a real session.**
- **The phone app sends only while it is open** on screen.
- **Codes that hold no text** cannot be typed.
- **BeepBridge does not start with the computer** by itself.

## Privacy

BeepBridge has no accounts, no server, no analytics of its own and no update checks. Its own code
connects only the phone and the computers you pair, on your local network. Every session is
encrypted and authenticated with keys exchanged when pairing. Pairing uses the RustCrypto
`spake2` crate, which has not been independently audited.

**Android uses Google's ML Kit to read codes, and ML Kit sends Google usage metrics.** Google says
it collects data such as the device model, the OS and app versions and performance figures (see
its [ML Kit data disclosure](https://developers.google.com/ml-kit/android-data-disclosure)).
Images and results are processed on the phone and ML Kit does not send them to Google, say the
[ML Kit terms](https://developers.google.com/ml-kit/terms#privacy). BeepBridge has no switch for
the metrics. The iPhone app uses Apple's own scanner instead.

On Windows the window is drawn by Microsoft's WebView2, which follows Microsoft's own settings.

What is stored, and where:

- **Computer:** settings, paired phones, profiles and the record of typed scans in
  `%APPDATA%\BeepBridge\` (Windows), `~/Library/Application Support/BeepBridge/` (macOS) or
  `~/.config/beepbridge/` and `~/.local/share/beepbridge/` (Linux).
- **CSV log:** the scanned codes and field values, as plain text, in the folder you choose. With
  the log off, the computer keeps none of them.
- **Phone:** scans, history and paired computers inside the app, left out of the system's backups
  on Android and iOS.

## Building from source

You need Rust 1.100 or later (through rustup), Node 24 or later, and for the phone app Flutter
3.50 with JDK 17 and the Android SDK with NDK 28.2.13676358. iOS and macOS builds need a Mac with
Xcode.

On Debian or Ubuntu the desktop app also needs:

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libssl-dev libxkbcommon-dev
```

Then:

```sh
# Desktop app
cd desktop
npm ci
npx tauri build

# Android app
cd ../mobile
flutter build apk --release --target-platform android-arm64
```

Tests and development tools are described in [CONTRIBUTING.md](CONTRIBUTING.md). The
specification is [`docs/SPEC.md`](docs/SPEC.md) and the wire format
[`docs/protocol.md`](docs/protocol.md).

## License

BeepBridge is free software under the [GNU General Public License v3.0](LICENSE) with
[additional permissions](LICENSE-EXCEPTION). Copyright Diego Cancela.
