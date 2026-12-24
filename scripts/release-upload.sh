#!/usr/bin/env bash
# Legt Dateien zum Release und ersetzt gleichnamige von einem früheren Anlauf.
#
# Aufruf: scripts/release-upload.sh <datei>…
# Umgebung: GH_TOKEN, RELEASE_REPO, RELEASE_ID
set -euo pipefail

assets=$(gh api "repos/$RELEASE_REPO/releases/$RELEASE_ID/assets?per_page=100")
for file in "$@"; do
  name=$(basename "$file")
  old=$(jq -r --arg name "$name" '.[] | select(.name == $name) | .id' <<< "$assets")
  [ -z "$old" ] || gh api -X DELETE "repos/$RELEASE_REPO/releases/assets/$old" --silent
  gh api -X POST "https://uploads.github.com/repos/$RELEASE_REPO/releases/$RELEASE_ID/assets?name=$name" \
    -H "Content-Type: application/octet-stream" --input "$file" --silent
  echo "Hochgeladen: $name"
done
