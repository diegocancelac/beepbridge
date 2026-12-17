# Phase 2 manual checklist

Automated tests cover the logic; this list is what a person checks on real systems.
Systems: **Linux** (GNOME Wayland), **Windows** (the `.exe` artifact of the CI job),
**Android** (the APK artifact), **macOS** (the `.app` artifact). Each block adds its own
section below as it lands.

## Pending

- **iOS**: not tested in phase 2. Scanner behaviour (aim window corner coordinates) and the
  whole phone app on iOS are checked in phase 4, when the IPA is built.
- **X11 (pure session)**: covered by tests with the recording injector only; see
  `manual-injectors.md` for the manual list when an X11 machine is available.
