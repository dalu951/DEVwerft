#!/usr/bin/env bash
# Ergänzt das frisch erzeugte iOS-Projekt um das, was der App Store verlangt:
# eigenes Symbol ohne Transparenz und die Datenschutzangaben (ADR-0094). Dazu kommen
# die Systembibliotheken, die iroh für Netzwechsel und Namensauflösung braucht. Ohne
# sie lässt sich die App nicht binden.
# Aufruf nach `tauri ios init`, nur unter macOS: scripts/ios-prepare.sh
set -euo pipefail
cd "$(dirname "$0")/../mobile"

apple=src-tauri/gen/apple
cp icon/ios/*.png "$apple/Assets.xcassets/AppIcon.appiconset/"
target=$(find "$apple" -mindepth 1 -maxdepth 1 -type d -name '*_iOS' | head -1)
[ -n "$target" ] || { echo "::error::Im iOS-Projekt fehlt der Ordner der App." >&2; exit 1; }
cp PrivacyInfo.xcprivacy "$target/"
for sdk in SystemConfiguration.framework libresolv.tbd; do
  grep -q "sdk: $sdk" "$apple/project.yml" && continue
  # BSD-sed kennt kein \n im Ersatztext, awk behält die Einrückung.
  awk -v sdk="$sdk" '{ print } /- sdk: WebKit.framework/ { sub(/WebKit.framework/, sdk); print }' "$apple/project.yml" > "$apple/project.yml.neu"
  mv "$apple/project.yml.neu" "$apple/project.yml"
  grep -q "sdk: $sdk" "$apple/project.yml" || { echo "::error::$sdk fehlt im iOS-Projekt." >&2; exit 1; }
done
# XcodeGen nimmt neue Dateien aus diesem Ordner erst nach einem neuen Lauf auf.
(cd "$apple" && xcodegen generate --spec project.yml)
grep -q PrivacyInfo.xcprivacy "$apple"/*.xcodeproj/project.pbxproj || { echo "::error::Die Datenschutzangaben fehlen im Xcode-Projekt." >&2; exit 1; }
