# Phase 4 manual checklist: install, update, uninstall

The release workflow checks what a machine can check (signatures, versions, contents, the
`.deb` on three systems, the Windows installer run silently). This list is what a person
checks, with the artifacts of a run of the Release workflow by hand.

**Update** means: install the older build, pair, leave a few scans pending, then install the
newer one over it. Afterwards the pairing, profiles, settings and pending scans are still
there, and a new scan is typed once. For the first release there is no older release: use the
build of the previous pull request where the signature allows it.

On every system, after installing: pair, scan, see it typed, and check that *About* shows the
version of the release.

## Android

APKs: `arm64-v8a` (most phones), `armeabi-v7a` (32-bit), `universal`.

- **Install**: open the APK, allow installs from that app when asked. Or
  `adb install <file>.apk`.
- **Update**: install the newer APK over it; no uninstall is asked for.
- **Change of file**: with the per-ABI APK installed, install the `universal` of the same
  version, and back. Both install.
- A build signed with another key (a CI test APK, or `-testkey`, against a release) is
  refused: "App not installed". Uninstalling first **loses pairings, pending scans and
  history**: send or export them before.
- **Uninstall**: long press → Uninstall. Reinstalling starts empty; pair again, and remove
  the old phone on the PC.

## iOS

No iOS build has been run on a device before this checklist: treat every item as untested.

- **Install**: install [AltStore](https://altstore.io) (AltServer on a Mac or Windows PC),
  then open the `.ipa` with AltStore on the phone. Trust your developer profile in Settings →
  General → VPN & Device Management, and turn on Developer Mode (Settings → Privacy &
  Security) when asked.
- First run: the camera and local network prompts appear, in the phone's language. Allow both.
- Pair by QR and manually. Scan in single and burst mode, with fields. The sent, pending and
  failed sounds and vibrations differ. Change the PC's IP address: the phone finds it again
  (Bonjour). Export the history (the share sheet; on an iPad it opens next to the button).
- Lock the phone or leave the app with a scan pending, come back: it is sent once.
- **Update**: in AltStore, install the newer `.ipa`: data is kept.
- A free Apple ID expires the app after 7 days: refresh it in AltStore. Data is kept.
- **Uninstall**: delete the app. The private key may stay in the iOS keychain, but the list of
  paired PCs does not: reinstalling starts unpaired.

## Linux (`.deb`)

On Debian 12 or Ubuntu 22.04 and on a current release; GNOME Wayland and an X11 session.

- **Install**: `sudo apt install ./beepbridge-X.Y.Z-linux-amd64.deb`. BeepBridge appears in the
  applications menu with its icon; in Spanish, its description is in Spanish.
- GNOME: with the AppIndicator extension the tray icon appears; without it, closing the
  window minimizes it. Wayland: allow keyboard control once; after logging in again it is not
  asked for.
- A firewall (ufw, firewalld), if on, must allow TCP 47120–47129 and UDP 5353 from the LAN.
- **Update**: `sudo apt install ./<newer>.deb` with the app closed (tray → Quit), then start it.
- **Uninstall**: `sudo apt remove beep-bridge` (`apt list --installed 'beep*'` shows the
  name). Settings stay in `~/.config/beepbridge` and `~/.local/share/beepbridge`; delete them
  by hand if wanted. The CSV log stays in Documents.

## macOS

On Apple silicon and, if possible, Intel.

- **Install**: open the `.dmg`, drag BeepBridge to Applications. First launch: "cannot be
  verified" → System Settings → Privacy & Security → "Open Anyway" (or
  `xattr -dr com.apple.quarantine /Applications/BeepBridge.app`).
- Grant Accessibility when the app asks; allow local network access.
- **Update**: quit, replace the app in Applications, pass Gatekeeper again, then **remove
  BeepBridge from System Settings → Privacy & Security → Accessibility and add it again**.
  Before that, the app shows these steps and the phone shows that the PC cannot type.
- **Uninstall**: quit, move the app to the Trash, remove it from Accessibility. Settings stay
  in `~/Library/Application Support/BeepBridge`; the CSV log in Documents.

## Windows installer

On Windows 10 or 11, with the network set as **Private**, from an account without a firewall
rule for BeepBridge (check in *Windows Defender Firewall → Inbound Rules*; delete leftovers
of test builds, above all block rules left by a "Cancel" in the firewall prompt).

- **Install**: run the setup; SmartScreen → "More info" → "Run anyway". No administrator
  password is asked to install.
- At the end it asks to allow phones on private networks (in Spanish on a Spanish Windows):
  - **Yes** → UAC prompt → one rule "BeepBridge - <folder>", Private profile only, for
    `beepbridge.exe`. Opening the app shows no firewall prompt, and a phone connects.
  - **No** (repeat from a clean state) → the installation finishes; Windows asks when the app
    opens.
  - **Yes, then No in UAC** → a note says the rule was not added; the installation finishes.
- **Update** over it choosing "do not uninstall": no firewall question, still one rule.
  Choosing "uninstall before installing": the old uninstaller removes the rule (UAC) and the
  new installer offers it again. Data is kept either way.
- **Uninstall** (Settings → Apps): a note, then UAC, and the rule is gone.
  `%APPDATA%\BeepBridge` stays.
- Uninstall with "Delete the application data" ticked: `%APPDATA%\BeepBridge` is removed too
  (the portable `.exe` shares it). The CSV log in Documents stays.

## Windows portable

- **Install**: none. On a Windows **without** the Visual C++ Redistributable (a fresh VM),
  run the `.exe`: it starts. It needs WebView2, part of current Windows 10 and 11; where it is
  missing, install Microsoft's *Evergreen WebView2 Runtime*.
- SmartScreen → "Run anyway"; firewall prompt → allow on private networks.
- **Update**: quit (tray → Quit), replace the file. Settings are kept. Windows asks about the
  firewall again if the file's path changed.
- **Uninstall**: quit and delete the file; delete `%APPDATA%\BeepBridge` to remove settings,
  and its inbound rules in Windows Defender Firewall.

## Release run

- [ ] All artifacts of the run are present; the summary of *Android (sign APKs)* lists the
      certificate you expect.
- [ ] On the tag: the draft has the eight files and `SHA256SUMS`, and one download verifies.
