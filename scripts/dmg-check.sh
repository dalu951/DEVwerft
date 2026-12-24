#!/usr/bin/env bash
# Prüft ein fertiges Abbild für macOS (ADR-0106): öffnen, App herausziehen wie ein Nutzer,
# Unterschrift und Prozessoren ansehen, App starten, bis ihre Oberfläche sich meldet.
#
#   scripts/dmg-check.sh Devwerft_0.1.2_universal.dmg "x86_64 arm64"
set -euo pipefail

image=$1
wanted=${2:-$(uname -m)}
work=$(mktemp -d)
volume="$work/abbild"
app="$work/Programme/Devwerft.app"
finish() {
  hdiutil detach "$volume" -force > /dev/null 2>&1 || true
  rm -rf "$work"
}
trap finish EXIT
fail() {
  echo "::error::$1"
  exit 1
}

hdiutil verify -quiet "$image" || fail "Das Abbild ist beschädigt."
hdiutil attach "$image" -nobrowse -readonly -quiet -mountpoint "$volume"
[ "$(readlink "$volume/Applications")" = /Applications ] || fail "Im Abbild fehlt der Verweis auf „Programme“."
mkdir -p "$(dirname "$app")" "$work/heim"
ditto "$volume/Devwerft.app" "$app"
# Ab hier zählt nur noch die Kopie, das Abbild ist wieder zu.
hdiutil detach "$volume" -quiet

plist="$app/Contents/Info.plist"
program="$app/Contents/MacOS/$(plutil -extract CFBundleExecutable raw "$plist")"
version=$(plutil -extract CFBundleShortVersionString raw "$plist")
[ "$version" = "$(plutil -extract version raw src-tauri/tauri.conf.json)" ] || fail "Im Abbild steckt Version $version."
# shellcheck disable=SC2086 # Mehrere Prozessoren sind mehrere Argumente.
lipo "$program" -verify_arch $wanted || fail "Die App läuft nicht auf: $wanted. Enthalten: $(lipo -archs "$program")"
if [ -d "$app/Contents/_CodeSignature" ]; then
  codesign --verify --deep --strict "$app" || fail "Die Unterschrift der App ist ungültig."
else
  echo "Die App ist nicht unterschrieben."
fi

HOME="$work/heim" CFFIXED_USER_HOME="$work/heim" DEVWERFT_START_CHECK=1 "$program" > "$work/ausgabe.txt" 2>&1 &
pid=$!
for _ in $(seq 120); do
  kill -0 "$pid" 2> /dev/null || break
  sleep 1
done
kill -9 "$pid" 2> /dev/null || true
wait "$pid" 2> /dev/null || true
if ! grep "DEVwerft ist bereit" "$work/ausgabe.txt"; then
  cat "$work/ausgabe.txt"
  fail "Die App aus dem Abbild meldet sich nicht."
fi
echo "Abbild in Ordnung: Version $version für $(lipo -archs "$program")."
