#!/usr/bin/env bash
# Installs the .deb in a clean Debian or Ubuntu, starts the app and removes it again.
# Run as root in a throwaway container, never on a real system.
#
#   test-deb.sh path/to/BeepBridge.deb VERSION
set -euo pipefail

deb=$(realpath "${1:?usage: test-deb.sh FILE.deb VERSION}")
version=${2:?usage: test-deb.sh FILE.deb VERSION}
[ -f /.dockerenv ] || { echo "test-deb: only inside a container" >&2; exit 1; }
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq

# Only what the package declares, without recommendations: a missing dependency shows here.
apt-get install -y -qq --no-install-recommends "$deb" >/dev/null
package=$(dpkg-deb -f "$deb" Package)
dpkg-deb -f "$deb"
test "$(dpkg-query -W -f '${Version}' "$package")" = "$version"
if ldd /usr/bin/beepbridge | grep 'not found'; then
  echo "test-deb: missing libraries" >&2
  exit 1
fi
# The tray library is loaded at run time, so ldd does not list it.
test -n "$(find /usr/lib -name 'libayatana-appindicator3.so.1*')"

files=$(dpkg -L "$package" | while read -r f; do [ -d "$f" ] || printf '%s\n' "$f"; done)
entry=$(grep '/usr/share/applications/.*\.desktop$' <<<"$files")
grep -q '^Exec=beepbridge$' "$entry"
grep -q '^Icon=beepbridge$' "$entry"
grep -q '^Comment\[es\]=' "$entry"
grep -q '^/usr/share/icons/hicolor/.*/apps/beepbridge\.png$' <<<"$files"

# Tools of this test only, installed after the checks above.
apt-get install -y -qq --no-install-recommends \
  dbus xvfb xauth desktop-file-utils iproute2 procps >/dev/null
desktop-file-validate "$entry"

# It starts: the server listens, the window's web process runs and the tray library loads.
export HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/run
mkdir -p "$HOME" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
dbus-run-session -- xvfb-run -a /usr/bin/beepbridge >/tmp/run.log 2>&1 &
runner=$!
for _ in $(seq 60); do
  if [ -n "$(ss -ltnH 'sport = :47120')" ] && pgrep -f WebKitWebProcess >/dev/null; then break; fi
  sleep 1
done
sleep 5
cat /tmp/run.log
test -n "$(ss -ltnH 'sport = :47120')"
pgrep -f WebKitWebProcess >/dev/null
pid=$(pgrep -x beepbridge)
grep -q ayatana "/proc/$pid/maps"
if grep -i 'panicked' /tmp/run.log; then exit 1; fi
kill "$pid"
wait "$runner" || true

# It goes away completely and leaves the user's settings.
apt-get purge -y -qq "$package" >/dev/null
while read -r f; do
  if [ -e "$f" ]; then
    echo "test-deb: left behind: $f" >&2
    exit 1
  fi
done <<<"$files"
test -d "$HOME/.config/beepbridge"
echo "test-deb: installed, started and removed cleanly"
