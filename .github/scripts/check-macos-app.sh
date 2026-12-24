#!/usr/bin/env bash
# Checks a built BeepBridge.app (SPEC §15): universal binary, ad-hoc signature, the prompts and
# Bonjour service of the Info.plist, the minimum macOS, and no personal build paths.
#
#   check-macos-app.sh path/to/BeepBridge.app
set -euo pipefail

app=${1:?usage: check-macos-app.sh path/to/BeepBridge.app}
test -d "$app"

# Both architectures in one binary.
archs="$(lipo -archs "$app/Contents/MacOS/beepbridge")"
echo "architectures: $archs"
echo "$archs" | grep -q arm64
echo "$archs" | grep -q x86_64

# Ad-hoc signature: no certificate, no developer identity.
sign="$(codesign -dv --verbose=4 "$app" 2>&1)"
echo "$sign"
grep -q "Signature=adhoc" <<<"$sign"
grep -q "TeamIdentifier=not set" <<<"$sign"
codesign --verify --deep --strict "$app"

# Texts of the local network and Documents prompts, and the Bonjour service.
plist="$app/Contents/Info.plist"
plutil -extract NSLocalNetworkUsageDescription raw "$plist"
plutil -extract NSDocumentsFolderUsageDescription raw "$plist"
plutil -extract NSBonjourServices.0 raw "$plist" | grep -qx "_beepbridge._tcp"
plutil -extract LSMinimumSystemVersion raw "$plist" | grep -qx "12.0"

# No build path other than the runner's ends up in the binary.
other="$(strings -a "$app/Contents/MacOS/beepbridge" | grep -Eo '/Users/[A-Za-z0-9._-]+' |
  sort -u | grep -v '^/Users/runner$' || true)"
if [ -n "$other" ]; then
  echo "unexpected home paths in the binary:"
  echo "$other"
  exit 1
fi
