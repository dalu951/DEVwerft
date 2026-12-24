#!/usr/bin/env bash
# Spielt das Update-Paket für macOS über die Daten der letzten Fassung (ADR-0105). Für die Webansicht
# gibt es dort keinen Treiber, deshalb klickt niemand auf „Installieren“: Das Skript tauscht die App
# aus wie der Updater, startet sie mit den alten Daten und sieht nach, ob sie sie annimmt.
#
#   scripts/macos-update-check.sh Devwerft_0.1.2_universal.app.tar.gz
set -euo pipefail

package=$1
version=$(plutil -extract version raw src-tauri/tauri.conf.json)
# Die neueste abgelegte Fassung, die nicht die gebaute ist.
from=$(find e2e/altdaten -mindepth 1 -maxdepth 1 -type d -exec basename {} \; | grep -vx "$version" | sort -t. -k1,1n -k2,2n -k3,3n | tail -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail() {
  echo "::error::$1"
  exit 1
}

curl --fail --silent --show-error --location --retry 5 --output "$work/alt.tar.gz" \
  "https://github.com/dalu951/devwerft/releases/download/v$from/Devwerft_${from}_universal.app.tar.gz"
mkdir "$work/Programme"
tar xzf "$work/alt.tar.gz" -C "$work/Programme"
app="$work/Programme/Devwerft.app"
shown() { plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist"; }
[ "$(shown)" = "$from" ] || fail "Im veröffentlichten Paket steckt $(shown) statt $from."
rm -rf "$app"
tar xzf "$package" -C "$work/Programme"
[ "$(shown)" = "$version" ] || fail "Nach dem Austausch steht dort $(shown) statt $version."

# Unter macOS liegen Einstellungen und Daten im selben Ordner.
state="$work/heim/Library/Application Support/dev.devwerft.app"
mkdir -p "$state"
cp -R "e2e/altdaten/$from/config/." "e2e/altdaten/$from/data/." "$state/"
program="$app/Contents/MacOS/$(plutil -extract CFBundleExecutable raw "$app/Contents/Info.plist")"
HOME="$work/heim" CFFIXED_USER_HOME="$work/heim" DEVWERFT_START_CHECK=1 "$program" > "$work/ausgabe.txt" 2>&1 &
pid=$!
for _ in $(seq 120); do
  kill -0 "$pid" 2> /dev/null || break
  sleep 1
done
kill -9 "$pid" 2> /dev/null || true
wait "$pid" 2> /dev/null || true
grep "DEVwerft ist bereit" "$work/ausgabe.txt" || {
  cat "$work/ausgabe.txt"
  fail "Die neue App startet mit den Daten von $from nicht."
}
[ ! -e "$state/beschaedigt" ] || fail "Die neue App hält Daten von $from für beschädigt: $(ls "$state/beschaedigt")"
[ "$(plutil -extract projects raw "$state/projects.json")" = 5 ] || fail "Projekte aus $from sind verschwunden."
echo "Update von $from auf $version in Ordnung."
