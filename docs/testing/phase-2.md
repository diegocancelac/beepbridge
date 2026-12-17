# Phase 2 manual checklist

Automated tests cover the logic; this list is what a person checks on real systems.
Systems: **Linux** (GNOME Wayland), **Windows** (the `.exe` artifact of the CI job),
**Android** (the APK artifact), **macOS** (the `.app` artifact). Each block adds its own
section below as it lands.

## B1 — Profiles

Needs the PC app and the Android app (artifacts of the PR).

**Linux (Wayland) + Android**

1. Open the app, section *Profiles*. Create "Inventory": before = text `LOT-` then key
   `Tab`; after = key `Enter`. The preview for `12345` shows `LOT-`, Tab, `12345`, Enter.
   Save. Changing a field enables *Save* again; *Test in 5 s* stays disabled until saved.
2. Click *Test in 5 s*, then click a text editor within 5 s: it types the sample exactly.
   Repeat leaving the BeepBridge window focused: nothing is typed and the notice says the
   BeepBridge window had focus. Pause typing and test again: refused (paused).
3. On the phone, open the PC (detail): "Inventory" is listed with no reload. Select it;
   the scanner bar shows the name. Scan a code: the PC types `LOT-<Tab>code<Enter>`.
4. With the phone connected, edit the profile (change `LOT-` to `SKU-`) and save. Scan
   again without reconnecting: the new text is typed.
5. Duplicate the profile, then delete the one the phone has selected. Scan: the phone
   shows a notice that the profile is gone and uses "Default".
6. *Export*, then delete a profile and *Import* the exported text: it comes back.
   Import `{"nope": 1}`: an error is shown and nothing changes.

**Windows + Android** (the `.exe` artifact)

Same steps, typing into Notepad and into a browser text field. Check that choosing a
`.json` file in *Import* opens the file dialog and that *Save as file* downloads the
export (if the WebView refuses the download, *Copy* must still work). Restart the app:
profiles are still there.

## B2 — Burst, aim window, duplicate guard

Android only (the APK artifact). Needs any PC connected, or none (scans stay pending, which
also shows the merged notice).

1. The scanner top bar has a mode button; the camera view says *Single* or *Burst*.
   In *Single*, one scan pauses the camera until you tap it. Switching to *Burst* resumes it.
2. *Burst*: pass a shelf of 10 different labels in front of the camera. Each is sent once
   and the PC types ten lines. Each result gives its own sound (typed beep, or the pending
   chime if the PC is paused); with the PC paused there is one amber notice "N pending",
   not ten.
3. Aim window: point the camera so two labels are in the frame, one in the white frame and
   one outside it: only the one inside is scanned. With two inside, the one closer to the
   centre is scanned first.
4. Duplicate guard, Settings → Scanning:
   - *Same code again only after it left the frame* (default): hold one label in view for
     5 s: sent once. Take it away for a second and bring it back: sent again.
   - *Each code once per batch*: scan a label, scan it again: "Already scanned" and nothing
     is sent. Menu → *New batch*, scan it again: sent.
   - *Same code again after a pause* (5 s): the same label is sent again only after 5 s.
5. Settings → Barcode formats: switch off all but EAN-13: a QR is ignored; the last
   enabled format cannot be switched off. Restart the app: the choice is kept.
6. Aim-window coordinates depend on how the plugin reports the corners on each phone. If a
   label in the middle of the frame is ignored (or one at the edge is accepted), note the
   phone model and orientation: the rule has a rotation parameter to fix it.

## B3 — Release engine on the PC

No phone app support yet (that is B4): drive it with the command-line phone. Pair it once
(`cargo run -p bb-desktop --example fake_phone -- pair '<link from the Phones section>'`);
`release A B C` sends a release, `release --cancel-after 2 A B C` cancels it after 2 s.
The Windows build can use the same tool from another machine pointed at its address
(copy `fake-phone.json` and change `addr`), or wait for B4 and use the phone.

**Linux (Wayland) + fake phone**

1. Open a text editor, run `release A B C`, click the editor before the 5 s end. The PC
   shows a system notice and the Status banner "Typing 3 scans … into: the window in
   focus" (Wayland gives no title) and the tray icon has the amber dot. After 5 s the
   editor gets `A`, `B`, `C`, each followed by Enter.
2. `release A B C` and press *Cancel* in the banner: nothing is typed, the tool prints
   the three scans as `Deferred Some(ReleaseCancelled)`. Repeat cancelling from the tray
   menu ("Cancel scheduled typing"), and with `--cancel-after 2`.
3. `release A B C` and press *Pause typing* during the countdown: the scans are handed
   back as deferred (paused). Lock the screen during the countdown: deferred
   (screen locked).
4. Settings → countdown: change to 3 s and repeat: the countdown message says 3.
5. Close the BeepBridge window (it lives in the tray) and repeat step 1: the notice still
   appears.

**Windows + fake phone**

1. Notepad focused: `release A B C` shows the title ("Untitled - Notepad") in the notice
   and banner. During the countdown click a browser text field: within a second the
   banner changes to that window's title. At the end the text goes to the browser, not
   Notepad.
2. Start a long release (`release` with 15–20 codes, with "delay between characters"
   raised in Settings so it takes a while) and click another window while it types: it
   stops, the rest are handed back as `Deferred Some(FocusChanged)`, and nothing is typed
   in the new window.
3. Win+L during the countdown: nothing is typed, deferred (screen locked).
4. Cancel from the tray menu and from the banner.
5. Check that the toast appears and that its text names the window; the buttons are not
   expected on this system.

## Pending

- **iOS**: not tested in phase 2. Scanner behaviour (aim window corner coordinates) and the
  whole phone app on iOS are checked in phase 4, when the IPA is built.
- **X11 (pure session)**: covered by tests with the recording injector only; see
  `manual-injectors.md` for the manual list when an X11 machine is available.
