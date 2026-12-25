# BeepBridge phone app

Flutter app for Android and iOS (the iOS build has not been tried on a device). Protocol,
pairing and crypto come from `core/bb-core` through `core/bb-ffi` (flutter_rust_bridge); this app
only moves bytes, stores scans and shows them.

You need Flutter 3.50, JDK 17, the Android SDK with NDK 28.2.13676358 and Rust through
rustup, with `flutter`, `java` and `cargo` on the `PATH`. cargokit builds the Rust code with the
`stable` toolchain and adds the Android targets it needs. iOS builds need a Mac with Xcode.

```sh
flutter pub get
flutter test
flutter build apk --release --target-platform android-arm64
```

- Regenerate the Rust bindings after changing `core/bb-ffi/src/api`:
  `flutter_rust_bridge_codegen generate` (the output is committed).
- Regenerate translations after editing `lib/l10n/*.arb`: `flutter gen-l10n`.
- Regenerate launcher icons from `assets/icon/icon.png`: `dart run flutter_launcher_icons`.
- Regenerate the feedback sounds: `dart run tool/gen_sounds.dart`.
