#!/usr/bin/env bash
# Probiert signierte Android-Pakete auf einem laufenden Gerät oder Emulator aus
# (ADR-0094): installieren, starten, Vorführung öffnen, aktualisieren. Ein Paket mit
# fremdem Schlüssel muss Android ablehnen.
#
# Aufruf: scripts/android-probe.sh <alt.apk> <neu.apk> <fremd.apk> <ordner für Bilder>
set -euo pipefail
old=$1 new=$2 foreign=$3 out=$4
app=dev.devwerft.begleiter
mkdir -p "$out"

die() {
  echo "::error::$*" >&2
  adb exec-out screencap -p > "$out/fehler.png" || true
  adb logcat -d > "$out/logcat.txt" || true
  exit 1
}
version() { adb shell dumpsys package "$app" | sed -n 's/.*versionCode=\([0-9]*\).*/\1/p' | head -1; }

# Wartet, bis ein Text auf dem Bildschirm steht, und gibt seine Mitte aus.
find_text() {
  local text=$1 box
  for _ in $(seq 30); do
    adb shell uiautomator dump /sdcard/ui.xml > /dev/null 2>&1 || true
    box=$(adb exec-out cat /sdcard/ui.xml 2> /dev/null | tr '>' '\n' | grep -F "\"$text\"" | sed -n 's/.*bounds="\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\]".*/\1 \2 \3 \4/p' | head -1 || true)
    if [ -n "$box" ]; then
      read -r x1 y1 x2 y2 <<< "$box"
      echo "$(((x1 + x2) / 2)) $(((y1 + y2) / 2))"
      return
    fi
    sleep 2
  done
  return 1
}
start() {
  adb shell am start -W -n "$app/.MainActivity" > /dev/null
  find_text "Try it without a computer" || die "Die App zeigt nach $1 ihre Startseite nicht."
}

adb logcat -c || true
adb install "$old" || die "Das signierte Paket lässt sich nicht installieren."
before=$(version)
spot=$(start "der Installation")
adb exec-out screencap -p > "$out/1-start.png"

read -r x y <<< "$spot"
adb shell input tap "$x" "$y"
find_text "Allow" > /dev/null || die "Die Vorführung zeigt keine Freigabe."
adb exec-out screencap -p > "$out/2-vorfuehrung.png"

adb install -r "$new" || die "Das Update lässt sich nicht installieren."
after=$(version)
[ "$after" -gt "$before" ] || die "Nach dem Update ist die Version $after statt neuer als $before."
start "dem Update" > /dev/null
adb exec-out screencap -p > "$out/3-nach-update.png"

if refused=$(adb install -r "$foreign" 2>&1); then die "Android hat ein Paket mit fremdem Schlüssel angenommen."; fi
grep -q INSTALL_FAILED_UPDATE_INCOMPATIBLE <<< "$refused" || die "Unerwarteter Grund für die Ablehnung: $refused"
logs=$(adb logcat -d) || die "Das Fehlerprotokoll konnte nicht gelesen werden."
crashes=$(grep -A3 "FATAL EXCEPTION" <<< "$logs" || true)
if grep -Fq "$app" <<< "$crashes"; then die "Die App ist abgestürzt."; fi
echo "Installiert ($before), aktualisiert ($after), fremder Schlüssel abgelehnt."
