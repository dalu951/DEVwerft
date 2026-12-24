#!/usr/bin/env bash
# Macht ein AppImage aus der alten Fassung heraus startbar (ADR-0105). Nach einem Update startet die
# alte App die neue und vererbt ihr LD_LIBRARY_PATH mit den alten Bibliotheken. Das Startskript von
# linuxdeploy ruft zuerst /usr/bin/env auf, und das scheitert daran auf neueren Systemen (ab Ubuntu
# 26.04). Vor dem Signieren aufrufen, die Datei ändert sich.
#
#   scripts/appimage-start.sh Devwerft_0.1.2_amd64.AppImage      (braucht squashfs-tools)
set -euo pipefail

image=$(realpath "$1")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
offset=$("$image" --appimage-offset)
unsquashfs -quiet -no-progress -offset "$offset" -dest "$work/inhalt" "$image" > /dev/null
start="$work/inhalt/AppRun"
[ "$(head -1 "$start")" = "#! /usr/bin/env bash" ] || {
  echo "::error::AppRun sieht anders aus als erwartet, bitte scripts/appimage-start.sh prüfen."
  exit 1
}
{
  echo '#!/bin/bash'
  echo '# Von der alten Fassung geerbt, siehe scripts/appimage-start.sh.'
  echo 'case "${LD_LIBRARY_PATH:-}" in */.mount_* | */appimage_extracted_*) unset LD_LIBRARY_PATH ;; esac'
  tail -n +2 "$start"
} > "$work/AppRun"
cat "$work/AppRun" > "$start"
packing=$(unsquashfs -stat -offset "$offset" "$image" | sed -n 's/^Compression //p')
mksquashfs "$work/inhalt" "$work/neu" -root-owned -noappend -no-progress -quiet -comp "$packing" -mkfs-time 0 > /dev/null
head -c "$offset" "$image" > "$work/fertig"
cat "$work/neu" >> "$work/fertig"
cat "$work/fertig" > "$image"
(cd "$work" && "$image" --appimage-extract AppRun > /dev/null)
cmp "$work/AppRun" "$work/squashfs-root/AppRun"
echo "Startskript in $(basename "$image") angepasst."
