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

## Pending

- **iOS**: not tested in phase 2. Scanner behaviour (aim window corner coordinates) and the
  whole phone app on iOS are checked in phase 4, when the IPA is built.
- **X11 (pure session)**: covered by tests with the recording injector only; see
  `manual-injectors.md` for the manual list when an X11 machine is available.
