# BeepBridge phone app

Flutter app (Android; iOS later). Protocol, pairing and crypto come from `core/bb-core`
through `core/bb-ffi` (flutter_rust_bridge); this app only moves bytes, stores scans and
shows them.

```sh
. ~/development/beepbridge-env.sh   # Flutter, Rust, NDK, JDK 17
flutter pub get
flutter test
flutter build apk --release --target-platform android-arm64
```

- Regenerate the Rust bindings after changing `core/bb-ffi/src/api`:
  `flutter_rust_bridge_codegen generate` (the output is committed).
- Regenerate translations after editing `lib/l10n/*.arb`: `flutter gen-l10n`.
- Regenerate launcher icons from `assets/icon/icon.png`: `dart run flutter_launcher_icons`.
- Regenerate the feedback sounds: `dart run tool/gen_sounds.dart`.
