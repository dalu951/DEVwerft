#!/bin/sh
# Richtet den Wächter auf dem eigenen Server ein, liest ihn aus und entfernt ihn (ADR-0164).
# Geht wie server.sh bei jedem Aufruf mit:
#
#   sh -c "…" devwerft BEFEHL PRODUKT
#
# Ein Wächter passt auf alle Produkte auf, die ihn wollen:
#   wache/programm/     wache.mjs, mail.mjs, compose.yaml
#   wache/produkte/     je Produkt, worauf er achtet
#   wache/stand/        je Produkt, was er gesehen hat
set -eu
umask 077
export LC_ALL=C DOCKER_CLI_HINTS=false COMPOSE_PROGRESS=plain COMPOSE_MENU=false

ROOT=/opt/devwerft
GUARD=$ROOT/wache
command=${1:-}
name=${2:-}
case "$name" in
  '' | *[!A-Za-z0-9_-]* | -* | _*) exit 2 ;;
esac
order=$GUARD/produkte/$name.json
state=$GUARD/stand/$name.json

lock() {
  mkdir -p "$ROOT"
  exec 9>"$ROOT/.sperre"
  if command -v flock >/dev/null; then flock -w 900 9 || exit 50; fi
  trap '' HUP PIPE TERM INT
}

compose() { docker compose -f "$GUARD/programm/compose.yaml" "$@"; }
running() { [ "$(docker inspect -f '{{.State.Running}}' dw-wache 2>/dev/null)" = true ]; }

set_up() {
  rm -rf "$GUARD/neu"
  mkdir -p "$ROOT/apps" "$GUARD/neu" "$GUARD/produkte" "$GUARD/stand"
  tar -xzf - -C "$GUARD/neu"
  mv "$GUARD/neu/produkt.json" "$order"
  rm -rf "$GUARD/programm"
  mv "$GUARD/neu" "$GUARD/programm"
  # Ohne Verbindung zum Verzeichnis der Abbilder genügt das vorhandene.
  compose pull >/dev/null 2>&1 || true
  touch "$GUARD/beginn"
  compose up -d --force-recreate 2>&1 || exit 1
  # Er läuft erst, wenn er nach dem Produkt gesehen hat. Bis zu 30 Sekunden wartet er auf
  # eine Antwort, die Sperre braucht er dafür nur bei einer Störung.
  exec 9>&-
  for _ in $(seq 60); do
    [ -n "$(find "$state" -newer "$GUARD/beginn" 2>/dev/null)" ] && return
    sleep 1
  done
  docker logs --tail 20 dw-wache 2>&1 || true
  exit 1
}

remove() {
  rm -f "$order" "$state"
  if [ -z "$(ls -A "$GUARD/produkte" 2>/dev/null)" ]; then
    docker rm -f dw-wache >/dev/null 2>&1 || true
    rm -rf "$GUARD"
  fi
}

report() {
  [ -f "$order" ] || return 0
  echo "now=$(date +%s)"
  if running; then echo running=yes; fi
  echo "order=$(cat "$order")"
  if [ -f "$state" ]; then echo "state=$(cat "$state")"; fi
}

case "$command" in
  guard-set) lock; set_up; report ;;
  guard-off) lock; remove ;;
  guard-read) report ;;
  guard-probe) docker exec dw-wache node /wache/programm/wache.mjs probe "$name" ;;
  *) exit 2 ;;
esac
