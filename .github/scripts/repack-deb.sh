#!/usr/bin/env bash
# Rebuilds Tauri's .deb without the GStreamer plugin it always adds (Tauri 2.13 has no switch
# for it). The plugin only serves audio and video over asset://, which BeepBridge does not use,
# and it is a third-party binary that would ship without its licence notice.
#
# It also names the package like the program, `beepbridge`: Tauri derives `beep-bridge` from
# the product name, and a package name is costly to change once published.
#
#   repack-deb.sh TAURI.deb OUTPUT.deb
set -euo pipefail

input=${1:?usage: repack-deb.sh TAURI.deb OUTPUT.deb}
output=${2:?usage: repack-deb.sh TAURI.deb OUTPUT.deb}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

dpkg-deb -R "$input" "$work/root"
rm -f "$work"/root/usr/lib/BeepBridge/gstreamer-1.0/libgsttauriasset.so
find "$work/root/usr" -mindepth 1 -type d -empty -delete
chmod 755 "$work/root"

sed -i "s/^Package: .*/Package: beepbridge/" "$work/root/DEBIAN/control"

# Checksums and size of what is left.
(cd "$work/root" && find . -type f ! -path './DEBIAN/*' -printf '%P\0' | LC_ALL=C sort -z |
  xargs -0 md5sum >DEBIAN/md5sums)
size=$(du -ck --exclude=DEBIAN "$work/root" | tail -n 1 | cut -f 1)
sed -i "s/^Installed-Size: .*/Installed-Size: $size/" "$work/root/DEBIAN/control"

dpkg-deb --root-owner-group -b "$work/root" "$output"
