#!/usr/bin/env bash
# Signs the unsigned APKs of a release build and checks which certificate each one ended up with.
#
#   sign-apks.sh release|test INPUT_DIR OUTPUT_DIR VERSION
#
# The keys come from the environment, each as keystore (base64), password and alias:
#   RELEASE_KEYSTORE_B64 RELEASE_KEYSTORE_PASSWORD RELEASE_KEY_ALIAS
#   TEST_KEYSTORE_B64    TEST_KEYSTORE_PASSWORD    TEST_KEY_ALIAS
#
# The release key is used whenever it is there. In "release" mode (a version tag) nothing else is
# accepted. In "test" mode the test key stands in, and the file names say so.
set -euo pipefail

fail() {
  echo "sign-apks: $*" >&2
  exit 1
}

[ $# -eq 4 ] || fail "usage: sign-apks.sh release|test INPUT_DIR OUTPUT_DIR VERSION"
mode=$1 input=$2 output=$3 version=$4
case $mode in release | test) ;; *) fail "unknown mode '$mode'" ;; esac

# How many of the three values of a key are set.
count() {
  local n=0 name
  for name in "$1_KEYSTORE_B64" "$1_KEYSTORE_PASSWORD" "$1_KEY_ALIAS"; do
    if [ -n "${!name:-}" ]; then n=$((n + 1)); fi
  done
  echo "$n"
}

case "$(count RELEASE)" in
  3) key=RELEASE suffix="" ;;
  0)
    [ "$mode" = test ] || fail "the release secrets ANDROID_RELEASE_KEYSTORE_B64, \
ANDROID_RELEASE_KEYSTORE_PASSWORD and ANDROID_RELEASE_KEY_ALIAS are not set; \
a release is never signed with the test or a debug key"
    [ "$(count TEST)" = 3 ] || fail "neither the release secrets nor the test secrets are set"
    key=TEST suffix="-testkey"
    ;;
  *) fail "the release secrets are incomplete: all three are needed, or none" ;;
esac

# The newest apksigner of the SDK, unless one is named.
apksigner=${APKSIGNER:-$(find "${ANDROID_HOME:?ANDROID_HOME is not set}/build-tools" -mindepth 2 \
  -maxdepth 2 -name apksigner | sort -V | tail -n 1)}
[ -x "$apksigner" ] || fail "apksigner not found"

umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Writes the keystore of $1 to $2 and prints the SHA-256 of its certificate.
certificate() {
  local b64="$1_KEYSTORE_B64" alias="$1_KEY_ALIAS"
  printf '%s' "${!b64}" | base64 -d >"$2" || fail "$1_KEYSTORE_B64 is not base64"
  # The password goes through the environment, never on a command line.
  local log
  log=$(KS_PASS="$(printenv "$1_KEYSTORE_PASSWORD")" keytool -exportcert -keystore "$2" \
    -storepass:env KS_PASS -alias "${!alias}" -file "$2.der" 2>&1) ||
    fail "cannot read the certificate from the $1 keystore (wrong password or alias?): $log"
  sha256sum "$2.der" | cut -d ' ' -f 1
}

export "${key}_KEYSTORE_PASSWORD"
expected=$(certificate "$key" "$work/key")

if [ "$mode" = release ]; then
  # keytool translates its labels, not the names inside the certificate.
  subject=$(keytool -printcert -file "$work/key.der")
  case $subject in
    *"CN=Android Debug"*) fail "the release keystore holds an Android debug certificate" ;;
  esac
  if [ "$(count TEST)" = 3 ]; then
    export TEST_KEYSTORE_PASSWORD
    # Assigned first: a test key that cannot be read must stop the script, not pass as different.
    test_certificate=$(certificate TEST "$work/test")
    [ "$test_certificate" != "$expected" ] || fail "the release keystore holds the test key"
  fi
fi

mkdir -p "$output"
alias_var="${key}_KEY_ALIAS"
for abi in arm64-v8a armeabi-v7a universal; do
  in="$input/app-$abi-release.apk"
  [ "$abi" = universal ] && in="$input/app-release.apk"
  [ -f "$in" ] || fail "missing $in"
  # The build must not have signed it already, least of all with a debug key.
  if "$apksigner" verify "$in" >/dev/null 2>&1; then fail "$in is already signed"; fi

  out="$output/beepbridge-$version-android-$abi$suffix.apk"
  KS_PASS="$(printenv "${key}_KEYSTORE_PASSWORD")" "$apksigner" sign \
    --ks "$work/key" --ks-key-alias "${!alias_var}" --ks-pass env:KS_PASS --key-pass env:KS_PASS \
    --v4-signing-enabled false --out "$out" "$in"

  # Every signer the APK carries must be the expected certificate.
  got=$("$apksigner" verify --print-certs "$out" |
    sed -n 's/.*certificate SHA-256 digest: *//p' | sort -u)
  [ "$got" = "$expected" ] || fail "$out is signed by '${got:-nobody}', not by $expected"
  chmod 644 "$out"
  echo "$(basename "$out"): certificate SHA-256 $got"
done
