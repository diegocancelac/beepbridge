## Downloads

| System | File |
|---|---|
| Android 7.0+ | `…-android-arm64-v8a.apk` (most phones), `…-armeabi-v7a.apk` (32-bit), `…-universal.apk` (either) |
| iOS 15+ | `…-ios-unsigned.ipa` (sideload with AltStore) |
| Linux x64 (Debian 12+, Ubuntu 22.04+) | `…-linux-amd64.deb` |
| macOS 12+ (Apple silicon and Intel) | `…-macos-universal.dmg` |
| Windows 10 1809+ x64 | `…-windows-x64-setup.exe` or `…-windows-x64-portable.exe` |

Check a download against `SHA256SUMS`: `sha256sum -c --ignore-missing SHA256SUMS` on Linux,
`shasum -a 256 <file>` on macOS, `Get-FileHash <file>` in PowerShell.

## First run

- **Windows**: the files are unsigned, so SmartScreen says "Windows protected your PC":
  choose "More info" → "Run anyway". WebView2 is needed (part of current Windows 10 and 11).
- **macOS**: the app is ad-hoc signed and not notarized. If Gatekeeper refuses it, use System
  Settings → Privacy & Security → "Open Anyway", or
  `xattr -dr com.apple.quarantine /Applications/BeepBridge.app`. Grant it Accessibility.
  **After every update** remove BeepBridge from System Settings → Privacy & Security →
  Accessibility and add it again.
- **Linux**: `sudo apt install ./<file>.deb`. On GNOME the tray icon needs the AppIndicator
  extension. On Wayland, allow keyboard control when the system asks and keep "Remember" on.
- **iOS**: AltStore signs the app with your own Apple ID and has to refresh it every 7 days
  with a free account.

Full guides: [README](https://github.com/diegocancelac/beepbridge#installation).
