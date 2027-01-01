#!/usr/bin/env bash
# Signiert die Android-Pakete des Begleiters (ADR-0094).
#
# Aufruf: scripts/android-sign.sh <ordner mit gebauten Paketen> <zielordner>
#
# Der Schlüssel kommt nur über die Umgebung und liegt nur während des Laufs in
# einem eigenen Ordner, den kein anderer Benutzer lesen kann:
#   ANDROID_KEYSTORE           Schlüsselspeicher, base64
#   ANDROID_KEYSTORE_PASSWORD  Passwort des Speichers und des Schlüssels
#   ANDROID_KEY_ALIAS          Name des Schlüssels im Speicher
#   ANDROID_KEY_SHA256         optional: erwarteter Fingerabdruck des Zertifikats
set -euo pipefail

die() { echo "::error::$*" >&2; exit 1; }

[ $# -eq 2 ] || die "Aufruf: $0 <ordner mit gebauten Paketen> <zielordner>"
from=$1 to=$2

missing=()
for name in ANDROID_KEYSTORE ANDROID_KEYSTORE_PASSWORD ANDROID_KEY_ALIAS; do
  [ -n "${!name:-}" ] || missing+=("$name")
done
[ ${#missing[@]} -eq 0 ] || die "Zum Signieren fehlen: ${missing[*]} (siehe docs/release.md)."

tools=$(find "${ANDROID_HOME:?ANDROID_HOME fehlt}/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -1)
[ -x "$tools/apksigner" ] || die "Keine Android-Build-Tools unter $ANDROID_HOME gefunden."

secret=$(mktemp -d)
trap 'rm -rf "$secret"' EXIT
chmod 700 "$secret"
printf '%s' "$ANDROID_KEYSTORE" | base64 --decode > "$secret/key" 2>/dev/null || die "ANDROID_KEYSTORE ist kein gültiges base64."
unset ANDROID_KEYSTORE

apk=$(find "$from" -name '*-release-unsigned.apk' | head -1)
aab=$(find "$from" -name '*-release.aab' | head -1)
[ -n "$apk" ] || die "Kein unsigniertes Release-APK unter $from gefunden."
mkdir -p "$to"

# Android ab 15 lädt Bibliotheken auch von Geräten mit 16-KB-Speicherseiten.
"$tools/zipalign" -f -P 16 4 "$apk" "$to/DEVwerft-Begleiter.apk"
"$tools/apksigner" sign --ks "$secret/key" --ks-key-alias "$ANDROID_KEY_ALIAS" \
  --ks-pass env:ANDROID_KEYSTORE_PASSWORD --key-pass env:ANDROID_KEYSTORE_PASSWORD "$to/DEVwerft-Begleiter.apk"
rm -f "$to/DEVwerft-Begleiter.apk.idsig"
"$tools/zipalign" -c -P 16 4 "$to/DEVwerft-Begleiter.apk" || die "Das APK ist nicht auf 16-KB-Seiten ausgerichtet."

certs=$("$tools/apksigner" verify --print-certs "$to/DEVwerft-Begleiter.apk") || die "Die Signatur des APK stimmt nicht."
sha=$(sed -n 's/.*certificate SHA-256 digest: //p' <<< "$certs" | head -1)
[ -n "$sha" ] || die "Das APK trägt kein Zertifikat."
# Mit einem anderen Schlüssel könnte niemand die App mehr aktualisieren.
want=$(tr -d ': ' <<< "${ANDROID_KEY_SHA256:-}" | tr '[:upper:]' '[:lower:]')
[ -z "$want" ] || [ "$want" = "$sha" ] || die "Falscher Schlüssel: erwartet $want, benutzt $sha."

badging=$("$tools/aapt2" dump badging "$to/DEVwerft-Begleiter.apk") || die "Das APK konnte nicht geprüft werden."
if grep -q '^application-debuggable' <<< "$badging"; then
  die "Das ist ein Testpaket (debuggable). Bitte ohne --debug bauen."
fi

if [ -n "$aab" ]; then
  cp "$aab" "$to/DEVwerft-Begleiter.aab"
  jarsigner -keystore "$secret/key" -storepass:env ANDROID_KEYSTORE_PASSWORD -keypass:env ANDROID_KEYSTORE_PASSWORD \
    -sigalg SHA256withRSA -digestalg SHA-256 "$to/DEVwerft-Begleiter.aab" "$ANDROID_KEY_ALIAS" > /dev/null
  verified=$(jarsigner -verify "$to/DEVwerft-Begleiter.aab") || die "Die Signatur des AAB stimmt nicht."
  grep -q '^jar verified' <<< "$verified" || die "Die Signatur des AAB stimmt nicht."
fi

sed -n "s/^package: \(.*\) platformBuildVersionName.*/Paket: \1/p" <<< "$badging"
echo "Zertifikat SHA-256: $sha"
