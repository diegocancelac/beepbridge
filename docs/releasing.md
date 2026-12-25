# Releasing

`.github/workflows/release.yml` builds every artifact. A tag `vX.Y.Z` creates a **draft**
release with the artifacts and `SHA256SUMS`; a person reviews and publishes it. Run by hand
(Actions → Release → Run workflow), it builds the same files and only keeps them as workflow
artifacts for 30 days.

## Once: the Android release key

Android only installs an update signed with the same key as the installed app. **If this key
is lost, nobody can update**: users would have to uninstall, losing their pairings, pending
scans and history. Create it on your own computer, outside the repository:

```sh
keytool -genkeypair -v -keystore beepbridge-release.jks -storetype PKCS12 \
  -alias beepbridge -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Diego Cancela"
```

`keytool` asks for a password; use a long random one from a password manager. With PKCS12 the
key has the same password as the keystore, which is what the workflow expects. The name in
`-dname` is public: it is inside every APK.

Note the fingerprint of the certificate. The release workflow prints the same value for every
APK it signs:

```sh
keytool -exportcert -keystore beepbridge-release.jks -alias beepbridge | sha256sum
```

### Backup

Keep two copies of `beepbridge-release.jks` in two places that do not fail together (for
example, the password manager's attachments and an encrypted USB drive kept elsewhere), with
the password and the fingerprint. Check once that a copy opens (`keytool -list -keystore …`).
The file never goes into the repository, an issue, a chat or an artifact.

### GitHub secrets

```sh
base64 -w0 beepbridge-release.jks | gh secret set ANDROID_RELEASE_KEYSTORE_B64
gh secret set ANDROID_RELEASE_KEYSTORE_PASSWORD     # asks for the value
gh secret set ANDROID_RELEASE_KEY_ALIAS --body beepbridge
```

(On macOS, `base64 -i beepbridge-release.jks` instead of `base64 -w0 …`.) Or in the web page:
Settings → Secrets and variables → Actions → New repository secret.

Only the `android-sign` job reads them. A tag fails without the three, or if they hold a
debug certificate or the test key. A run by hand signs with them when they exist, and
otherwise with the test key, with `-testkey` in the file names.

## Every release

1. Raise the version, the same in all of these (the workflow refuses to go on otherwise):
   - `Cargo.toml` (`[workspace.package]`), then `cargo update --workspace`
   - `desktop/src-tauri/tauri.conf.json`
   - `desktop/package.json` and its lock: `npm version X.Y.Z --no-git-tag-version` in `desktop/`
   - `mobile/pubspec.yaml` and `mobile/lib/src/app_state.dart`
   - `mobile/rust_builder/pubspec.yaml`, `ios/bb_ffi.podspec` and `macos/bb_ffi.podspec`,
     then `flutter pub get` in `mobile/`
2. **Raise the number after `+` in `mobile/pubspec.yaml`** (`1.0.0+1` → `1.0.1+2`). It is
   Android's `versionCode` and iOS's build number; it only goes up, in every release, also
   when rebuilding the same version for users who already have it. All APKs of a version,
   per ABI and universal, carry this one number.
3. Check: `node .github/scripts/check-versions.mjs vX.Y.Z`.
4. Merge the pull request.
5. Run the Release workflow by hand on `main` and go through
   [`testing/phase-4.md`](testing/phase-4.md) with its artifacts.
6. Tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`.
7. When the workflow is green, open the draft release, compare the APK certificate
   fingerprint in the run summary with yours, complete the notes and publish.

If a tag build fails, fix it in a new commit and release the next patch version, or delete the
tag and its draft before tagging again.

Publish only what the workflow built. Local builds carry paths of your home folder.
