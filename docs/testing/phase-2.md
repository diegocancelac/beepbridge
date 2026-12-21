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
   stops at once, the code being typed is `Uncertain Some(FocusChanged)` (or deferred, if
   none of it had gone out), the rest are handed back as `Deferred Some(FocusChanged)`,
   and nothing is typed in the new window (B9 step 1 looks at a single code).
3. Win+L during the countdown: nothing is typed, deferred (screen locked).
4. Cancel from the tray menu and from the banner.
5. Check that the toast appears and that its text names the window; the buttons are not
   expected on this system.

## B4 — Grace window, backlog and release on the phone

Needs the PC app and the Android app. Raise the PC's backlog countdown to 10 s in Settings
to have time to look. In the phone's Settings the *Grace window* is 10 s.

**Linux (Wayland) + Android** (and the same on **Windows + Android**: use Notepad, and look
at the title shown in both countdowns)

1. Scan in burst mode, turn the phone's Wi-Fi off for about 3 s and on again. Scans taken
   meanwhile are sent by themselves when it returns, once each, in order, with no pending
   banner left behind.
2. Turn Wi-Fi off, scan 5 codes, wait over 15 s (more than the grace window), turn it on.
   Nothing is typed. The scanner shows "5 scans not sent" with Review / Send / Discard,
   and the badge says 5. New scans taken now join the end of the backlog.
3. Tap *Review*: the five are listed with age and reason. Tick two and press *Send 2
   selected*: the PC shows its countdown (notice, banner, tray) and the phone shows
   "Typing 2 scans in N s into: …" with *Cancel*. After the countdown the two are typed in
   order and the phone shows one "2 typed" notice and one beep.
4. Press *Send all* for the rest, then *Cancel* on the phone during the countdown:
   nothing is typed and all go back to the list, as "typing was cancelled". Send again and
   this time cancel from the PC (banner button, tray): the same. Neither is ever resent by
   itself, even if you reconnect within 10 s.
5. During a countdown scan one more code: it is typed after the others, not before.
6. During a countdown click another window on the PC: the target in the PC's notice and
   in the phone's banner changes within about a second (Windows and X11; on Wayland the
   text says "the window in focus"). The scans are typed into the new window.
7. Send a long release (20 codes) and click another window while it types: the typing
   stops and the rest return to the list as "the window in focus changed". (Windows.)
8. Send a release and kill the PC app (Task Manager on Windows, `kill` on Linux) during
   the countdown or typing. Restart the PC and let the phone reconnect: scans that were
   being typed show under *May or may not be typed*; press *Resend* on one: it is sent as
   a new scan with the countdown. Press *Mark as typed* on another: it just disappears.
9. Set the grace window to 0 in Settings and repeat step 1: now the scans are backlog.

## B5 — Several phones

Needs the PC app, the Android app and a second phone: the command-line phone
(`fake_phone`, see B3) on Linux, or a second Android device. Rename both phones in the
*Phones* section (e.g. "Alpha" and "Beta") so they can be told apart.

**Linux (Wayland) + Android** and **Windows + Android**

1. Scan in burst mode on the phone while `fake_phone scan 111 222 333` runs over and over
   from the second one. Every code is typed whole, never mixed with another, and each
   phone's codes keep their order. The *Status* table names the phone of every row.
2. From the second phone run `fake_phone release a b c`; while it counts down, scan live on
   the Android phone: the live scans are typed at once, the block follows after the
   countdown. The banner in the window says "Beta" (the second phone's name) and the tray
   shows "2 phone(s) connected".
3. Send a release from the Android phone too, at the same time as the second phone's:
   two banners, each with its own Cancel; cancelling one leaves the other counting.
4. Revoke the second phone in *Phones* while its countdown runs: nothing of it is typed
   and the Android phone is unaffected.
5. With the Android app on a countdown, turn its Wi-Fi off and on quickly: the countdown
   disappears from the PC, and the scans return to the phone's list.

## B6 — `uinput` manual backend (Linux)

Needs the PC app on Linux with a Spanish keyboard layout (or say which one you use).

1. Settings → *Linux input method* → *Virtual keyboard (uinput, manual)*. The *Keyboard
   layout* field shows the system layout (e.g. `es`) as its placeholder; leave it empty.
   Save and restart BeepBridge.
2. After the restart the *Status* page shows a card "Allow BeepBridge to use the virtual
   keyboard" and the state is *cannot type: permission to type not granted*. Follow the
   card exactly: create `/etc/udev/rules.d/70-beepbridge.rules` with the rule shown, run the
   three commands, press *Check again*. The card disappears and the state is *armed*.
   Check `getfacl /dev/uinput`: your user has an ACL (`user:<you>:rw-`), and you did **not**
   join the `input` group.
   (If you name the file `99-…` instead, `uaccess` is not applied: that is why it is `70-`.)
3. Start a text editor under Wayland, and use the Profiles section's *Test in 5 s* with
   the sample `Ñandú €5 a@b.es`: the editor shows exactly that. Repeat with a plain code
   from the phone: `8412345678905` followed by Enter.
4. In Settings set the layout to `us` and restart: the same test types something
   different (`ñ`, `@`, `€` come out as other keys) — the layout must match the keyboard.
   Set it back to the right one (or empty).
5. Scan a code with a character the layout cannot type (e.g. a Chinese character from the
   phone's manual entry): the scan ends as *failed* on the phone, and **nothing** of it
   (not even the key presses before it) appears in the editor.
6. Remove the rule (`sudo rm`, reload, trigger) and restart: the card returns with the
   steps; the phone shows the PC as unavailable.
7. Lock the screen: scans are deferred (screen locked), as with the portal.

## B7 — macOS

Needs a Mac (macOS 12 or later) and the `beepbridge-macos-universal-<hash>.zip` artifact of
the PR's CI run (3 days). The CI job already checked the bundle (both architectures,
ad-hoc signature, Info.plist keys); this is what only a person can check.

1. Unzip it, move `BeepBridge.app` to Applications and open it. Gatekeeper refuses
   ("cannot be verified"): System Settings → Privacy & Security → *Open Anyway*, or
   `xattr -dr com.apple.quarantine /Applications/BeepBridge.app`.
2. macOS asks about local network access: allow it. The window shows the card "Allow
   BeepBridge to control the keyboard" and the system dialog for Accessibility appears
   once. Switch BeepBridge on in Privacy & Security → Accessibility and press *Check
   again*: the card disappears, the state is *armed*.
3. Pair the Android phone (the Phones section) and scan: TextEdit gets the code and Enter.
   Test *Test in 5 s* with `Ñandú €5 a@b.es` in TextEdit and in a browser field: exact text.
4. **Only Accessibility is needed**: System Settings → Privacy & Security → Screen
   Recording must not list BeepBridge and macOS must never have asked for it, also after
   using the countdown below.
5. Release a backlog from the phone (B4 steps) with TextEdit focused: the notice, banner and
   the phone's countdown show "Untitled" or the document title; during the countdown
   click Safari: the target changes to its window title (or "Safari" if it has none)
   within about a second. While it types a long release, click another window: it stops
   and the rest come back as "the window in focus changed".
6. Secure input: click a password field (Safari login page) and scan: the scan is deferred
   (*secure input*); click away and the next scan types. (Terminal's *Secure Keyboard
   Entry* has the same effect: it is working as intended.)
7. Lock the screen (Ctrl+Cmd+Q) with the phone connected and scan: deferred (screen locked);
   hold Shift while scanning: it waits up to 2 s and defers (modifiers held).
8. Install a newer build over the old one: if typing stops while BeepBridge still looks
   enabled in Accessibility, remove it with − and add it again as the card says, and it
   works again. (This is the documented ad-hoc signing behaviour.)
9. With no Spanish `LANG` in the environment (opened from the Finder) the window follows the
   system language; the menu bar icon and the tray menu work, including *Cancel scheduled
   typing* during a countdown.

## B8 — Character delay on Windows

Needs the `.exe` artifact on Windows 11 and the Android app.

The default delay between characters is 15 ms on Windows (0 ms on macOS and Linux),
because the new Notepad loses or corrupts characters typed without a pause (measured by
hand: 5 ms fails; 10, 15 and 30 ms work). "Typed" on the phone means **keys delivered to
the system**, not **text confirmed on screen**: check what the editor shows.

1. A saved value is never changed, so first quit BeepBridge and delete
   `%APPDATA%\BeepBridge\settings.json` (other settings return to their defaults; paired
   phones and profiles are kept). Start it: Settings shows 15 as the delay between
   characters.
2. Open the new Notepad. Scan a long code with letters, digits and symbols ten times, then
   ten different labels in burst mode: every line matches its label exactly.
3. Set the delay to 0, save and restart BeepBridge: it still shows 0.

## B9 — Window change while a code is typed

Needs the `.exe` artifact on Windows and the Android app (also valid on macOS and X11; not
on Wayland, which reports no focus). In Settings raise "delay between characters" to 50 ms
and save: an 80-character code then takes 4 s. Make a QR with 80 characters.

1. Notepad and a terminal side by side. With Notepad focused, scan the QR and click the
   terminal half way through. Typing stops: Notepad has the first part of the code, the
   terminal has **nothing** (one character at most) and **no Enter**, so nothing runs. The
   phone shows the scan under *May or may not be typed* ("the window in focus changed") and
   the PC's *Status* page lists it as uncertain.
2. In burst mode, scan the long code and two more right after it, then click the terminal
   while the long one types: neither of the two reaches the terminal; they wait on the phone
   as not sent.
3. Release the long code from the backlog (B4 steps) and click the terminal while it types:
   the same as step 1.
4. A profile with text in *before*: click the terminal during the *before* text. Neither the
   code nor the Enter is typed.
5. Scan the long code and do not touch anything: it is typed whole with its Enter, and the
   delay between characters feels as before. Set the delay back to its default.
6. With profiles that press Tab or Enter and then type a field, check in the target program
   that they still work. If those keys open another window, the scan now stops there.
7. Burst into a program that opens a dialog when it gets Enter (a form that asks to confirm,
   an *Add item* box). Scan several labels quickly. A code is never split between the two
   windows and an Enter never lands in a window that did not get its code: each scan goes
   whole into whichever window has the focus when it starts, or stops (*May or may not be
   typed*, or not sent). Note which you saw.
8. No false stops: with the focus left alone, scan 20 codes in burst mode into Notepad, a
   browser field and Excel. All are typed; none shows "the window in focus changed".
9. (Mac) Scan direct codes into several applications: TextEdit, Safari, a Chrome or Electron
   one, Terminal, the Finder with no window open, and at least one that does not expose its
   window to Accessibility (many games, some Java or Qt programs). All get the code and
   Enter. One that always answers "the window in focus changed" is a bug: note its name.
10. (Mac) Release a backlog into the application without an exposed window: it is typed.

## Pending

- **iOS**: not tested in phase 2. Scanner behaviour (aim window corner coordinates) and the
  whole phone app on iOS are checked in phase 4, when the IPA is built.
- **X11 (pure session)**: covered by tests with the recording injector only; see
  `manual-injectors.md` for the manual list when an X11 machine is available.
