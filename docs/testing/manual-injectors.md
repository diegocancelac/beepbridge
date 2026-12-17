# Manual checks for keyboard backends

CI cannot drive a real display server for every backend, so each one is checked by hand
before a release. Use a text editor as the target. Without a phone, the command-line
fake phone works too:

```sh
cargo run -p bb-desktop --example fake_phone -- pair 'beepbridge://pair?…'   # link from the window
cargo run -p bb-desktop --example fake_phone -- scan 8412345678905 'Ñandú €5'
```

For every backend:

- [ ] A plain code (`8412345678905`) is typed followed by Enter.
- [ ] Non-ASCII text (`Ñandú €5 日本`) is typed exactly.
- [ ] With the screen locked, the scan comes back as *deferred / screen locked* and
      nothing is typed after unlocking unless it is sent again.
- [ ] With the BeepBridge window focused, the scan comes back as *deferred* and nothing
      is typed into the window.
- [ ] Pausing from the tray (or the window) hands queued scans back as *deferred*.
- [ ] Killing BeepBridge while a long code is being typed: on restart that scan shows as
      *uncertain* and is never typed again; the phone shows it as failed/uncertain.

## Linux, Wayland (xdg-desktop-portal RemoteDesktop)

- [ ] First start: the window shows "Allow BeepBridge to type"; "Ask for permission"
      opens the system dialog. Allow with "Remember" on.
- [ ] Restart BeepBridge: no dialog; typing works (restore token reused).
- [ ] Settings → "Reset Wayland permission" asks again.
- [ ] Not checkable on Wayland (stated in the spec): focused window of other apps and
      held modifier keys.
- [ ] GNOME without the AppIndicator extension: the window shows the tray notice, and
      closing the window minimizes it instead of hiding the app.

## Linux, X11 (XTest)

- [ ] Characters missing from the keyboard layout are typed (spare keycode remap) and
      the layout is unchanged afterwards.
- [ ] Holding Shift while a scan arrives: typing waits up to 2 s, then the scan comes
      back as *deferred / a modifier key was held*.
- [ ] In a Wayland session, X11 is never used (Settings → Linux backend → X11 has no
      effect there).

## Windows (SendInput)

- [ ] SmartScreen: "More info" → "Run anyway"; firewall prompt: allow on private
      networks only.
- [ ] Typing into Notepad and into a browser field.
- [ ] Win+L, then scan: *deferred / screen locked*.
- [ ] An elevated window (e.g. an administrator console) does not receive text unless
      BeepBridge runs elevated (UIPI); this is expected and documented.
