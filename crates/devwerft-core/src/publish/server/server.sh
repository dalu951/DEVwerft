#!/bin/sh
# Läuft auf dem eigenen Server des Nutzers und startet dort ein Produkt (ADR-0163).
# DEVwerft schickt diesen Text bei jedem Aufruf mit, auf dem Server bleibt er nicht.
#
#   sh -c "…" devwerft BEFEHL PRODUKT [ANGABEN]
#
# Alles liegt unter /opt/devwerft, und angefasst wird nur, was dort steht oder „dw-“ heißt:
#   web/                  der gemeinsame Eingang für alle Produkte (Caddy, https)
#   apps/PRODUKT/.env     eigene Angaben, etwa das Postfach (E-MAILS.md)
#   apps/PRODUKT/fassungen/F/  Quelltext, compose.yaml, probe.yaml, schluessel.env, produkt
#   apps/PRODUKT/jetzt    Verweis auf die Fassung, die läuft oder zuletzt lief
# Die Einträge und ihre Kopien liegen in den Datenbereichen PRODUKT_data und PRODUKT_kopien.
#
# KEEPER ist kopien.cjs, DEVwerft stellt es diesem Text voran (ADR-0165).
# Exit-Codes liest publish/server/mod.rs.
set -eu
umask 077
export LC_ALL=C DOCKER_CLI_HINTS=false BUILDKIT_PROGRESS=plain COMPOSE_PROGRESS=plain COMPOSE_MENU=false

ROOT=/opt/devwerft
WEB=$ROOT/web
# Feststehende Basis-Abbilder von DEVwerft für Hilfsbefehle und Eingang.
# Hinweis: Für produktives Digest-Pinning hier auf image@sha256:... festlegen,
# sobald die Digests aus einer vertrauenswürdigen Registry verifiziert wurden.
HELPER_IMAGE=node:24-alpine
PROXY_IMAGE=caddy:2-alpine

valid_name() {
  case "$1" in
    '' | *[!A-Za-z0-9_-]* | -* | _*) return 1 ;;
  esac
}
valid_release() {
  case "$1" in
    '' | *[!A-Za-z0-9._-]* | .* | -* | *..*) return 1 ;;
  esac
}
valid_domain() {
  case "$1" in
    '' | *[!A-Za-z0-9.-]* | .* | *. | -* | *- | *..*) return 1 ;;
  esac
}
valid_alias() {
  case "$1" in
    '' | *[!A-Za-z0-9-]* | -* | *-) return 1 ;;
  esac
}
valid_id() {
  case "$1" in
    [0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]) return 0 ;;
    *) return 1 ;;
  esac
}
valid_job() {
  case "$1" in
    '' | *[!0-9]*) return 1 ;;
  esac
}

command=${1:-}
name=${2:-}
case "$command" in
  inspect | install) [ -z "$name" ] || valid_name "$name" || exit 2 ;;
  *) valid_name "$name" || exit 2 ;;
esac
dir=$ROOT/apps/$name
data=${name}_data
before=${name}_vorher
probe=${name}_probe
copies=${name}_kopien

quiet() { "$@" >/dev/null 2>&1; }
image() { echo "devwerft/$name:$1"; }
compose() { local release=$1; shift; docker compose -p "$name" --project-directory "$dir/fassungen/$release" -f "$dir/fassungen/$release/compose.yaml" "$@"; }
web() { docker compose -f "$WEB/compose.yaml" "$@"; }
has_volume() { quiet docker volume inspect "$1"; }
current() { basename "$(readlink "$dir/jetzt" 2>/dev/null)" 2>/dev/null || true; }
container() {
  docker ps "$@" --filter "label=com.docker.compose.project=$name" --filter label=com.docker.compose.service=app --format '{{.Names}}' | head -n 1
}
running() { [ -n "$(container)" ]; }
# Eine erste Füllung, die mittendrin abbrach, zählt nicht als Einträge.
has_entries() { has_volume "$data" && [ ! -f "$dir/fuellung" ]; }

# Zwei Rechner oder zwei Produkte ändern nie gleichzeitig etwas.
lock() {
  mkdir -p "$ROOT"
  exec 9>"$ROOT/.sperre"
  if command -v flock >/dev/null; then flock -w 900 9 || exit 50; fi
}

# Reißt die Verbindung ab, wird ein begonnener Wechsel trotzdem zu Ende geführt.
steady() { trap '' HUP PIPE TERM INT; }

# ---- Nachsehen, ohne etwas zu ändern ----

engine() {
  command -v docker >/dev/null || { echo missing; return; }
  quiet docker info || { echo stopped; return; }
  version=$(docker compose version --short 2>/dev/null | tr -d v)
  major=${version%%.*}
  minor=${version#*.}
  minor=${minor%%.*}
  case "$major$minor" in '' | *[!0-9]*) echo outdated; return ;; esac
  if [ "$major" -gt 2 ] || { [ "$major" -eq 2 ] && [ "$minor" -ge 24 ]; }; then echo ready; else echo outdated; fi
}

# Wer hört auf diesem Port? Leer: niemand oder der eigene Eingang.
port_user() {
  if quiet docker info; then
    found=$(docker ps --filter "publish=$1" --format '{{.Label "com.docker.compose.project"}}|{{.Names}}' | head -n 1)
    case "$found" in
      'dw-web|'*) return ;;
      ?*) echo "${found#*|}"; return ;;
    esac
  fi
  hex=$(printf '%04X' "$1")
  if cat /proc/net/tcp /proc/net/tcp6 2>/dev/null | awk -v port=":$hex" '$4 == "0A" && substr($2, length($2) - 4) == port { found = 1 } END { exit !found }'; then
    user=$(ss -Hltnp "sport = :$1" 2>/dev/null | sed -n 's/.*users:(("\([^"]*\)".*/\1/p' | head -n 1)
    echo "${user:-?}"
  fi
}

free_mb() { df -Pk "$1" | awk 'NR == 2 { print int($4 / 1024) }'; }

inspect() {
  (. /etc/os-release && echo "system=${PRETTY_NAME:-$ID}" && echo "family=$ID") 2>/dev/null || echo "system=$(uname -s)"
  state=$(engine)
  echo "docker=$state"
  for port in 80 443; do echo "port$port=$(port_user "$port")"; done
  place=/
  [ "$state" = ready ] && place=$(docker info --format '{{.DockerRootDir}}')
  echo "space=$(free_mb "$place" 2>/dev/null || free_mb /)"
  if [ "$state" = ready ] && has_entries; then echo entries=yes; fi
  if [ -f "$dir/jetzt/produkt" ]; then
    echo "release=$(current)"
    if [ "$state" = ready ] && running; then echo running=yes; fi
    sed -n 's/^\(product\|title\)=/&/p' "$dir/jetzt/produkt"
  fi
}

# ---- Docker aus der Paketquelle des Herstellers einrichten ----

fetch_docker() {
  umask 022
  parts='docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin'
  . /etc/os-release
  case "$ID" in
    debian | ubuntu)
      export DEBIAN_FRONTEND=noninteractive
      # Frisch gestartete Server spielen oft gerade selbst Updates ein.
      apt() { apt-get -o DPkg::Lock::Timeout=300 "$@"; }
      # Entfernt wird nie etwas, sonst träfe es womöglich andere Dienste.
      tries=0
      until apt update; do tries=$((tries + 1)); [ $tries -lt 5 ] || return 1; sleep 10; done
      apt install -y --no-remove ca-certificates curl
      install -m 0755 -d /etc/apt/keyrings
      curl -fsSL --retry 3 "https://download.docker.com/linux/$ID/gpg" -o /etc/apt/keyrings/docker.asc
      chmod a+r /etc/apt/keyrings/docker.asc
      echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/$ID $VERSION_CODENAME stable" >/etc/apt/sources.list.d/docker.list
      apt update
      apt install -y --no-remove $parts
      ;;
    fedora | centos | rhel | rocky | almalinux)
      case "$ID" in rocky | almalinux) base=centos ;; *) base=$ID ;; esac
      curl -fsSL --retry 3 "https://download.docker.com/linux/$base/docker-ce.repo" -o /etc/yum.repos.d/docker-ce.repo
      dnf install -y $parts
      ;;
    *) exit 40 ;;
  esac
}

install_docker() {
  lock
  steady
  case "$(engine)" in
    ready) return ;;
    outdated) exit 41 ;;
    # Eigene Shell, damit ein Fehler mitten darin wirklich abbricht.
    missing)
      set +e
      log=$ROOT/docker.log
      (set -e; fetch_docker) >"$log" 2>&1
      code=$?
      set -e
      [ $code -eq 0 ] || { [ $code -ne 40 ] || exit 40; tail -n 30 "$log"; exit 42; }
      rm -f "$log"
      ;;
  esac
  if command -v systemctl >/dev/null; then quiet systemctl enable --now docker || true; else quiet service docker start || true; fi
  for _ in $(seq 30); do quiet docker info && return; sleep 1; done
  exit 42
}

# ---- Eine Fassung vorbereiten. Die laufende merkt davon nichts. ----

drop() {
  docker image rm -f "$(image "$1")" >/dev/null 2>&1 || true
  rm -rf "${dir:?}/fassungen/${1:?}"
}

receive() {
  mkdir -p "$dir/fassungen/$1"
  tar -xzf - -C "$dir/fassungen/$1" || { drop "$1"; exit 1; }
  # Die Programme im Container laufen nicht als root. Von außen schützt der Ordner darüber.
  chmod -R a+rX "$dir/fassungen/$1/quelle"
}

build() {
  local log=$dir/fassungen/$1.log code=0
  docker build --pull -t "$(image "$1")" "$dir/fassungen/$1/quelle" >"$log" 2>&1 || code=$?
  [ $code -eq 0 ] || { tail -n 40 "$log"; drop "$1"; }
  rm -f "$log"
  [ $code -eq 0 ] || exit 20
}

# Führt einen DEVwerft-Hilfsbefehl ohne Netz, ohne Fähigkeiten und mit schreibgeschütztem Wurzeldateisystem aus.
helper_run() {
  docker run --rm --network none --cap-drop=ALL --security-opt=no-new-privileges:true --read-only --tmpfs /tmp "$@"
}

# Hilfsprogramm mit dem Node.js von DEVwerft, ohne Netz und als Benutzer node.
with_node() {
  local program=$1
  shift
  helper_run -i --user node --entrypoint node "$@" "$HELPER_IMAGE" --no-warnings -e "$program"
}

KNOCK='require("node:http").get({ host: "127.0.0.1", port: 3000, path: "/", headers: { host: process.argv[1] } }, (r) => process.exit(r.statusCode < 400 ? 0 : 1)).on("error", () => process.exit(1))'

# Antwortet das Programm in diesem Container? Ständige Neustarts zählen als Nein.
answers() {
  for _ in $(seq 60); do
    state=$(docker inspect -f '{{.State.Status}} {{.RestartCount}}' "$1" 2>/dev/null) || return 1
    case "$state" in exited* | dead* | *' '[3-9]* | *' '[1-9][0-9]*) return 1 ;; esac
    quiet docker exec "$1" node -e "$KNOCK" "$2" && return 0
    sleep 1
  done
  return 1
}

clear_probe() {
  docker rm -f "$probe" >/dev/null 2>&1 || true
  docker volume rm -f "$probe" >/dev/null 2>&1 || true
}

COPY='const fs = require("node:fs"), path = require("node:path"), { DatabaseSync } = require("node:sqlite");
for (const f of fs.readdirSync("/from").filter((n) => n.endsWith(".sqlite"))) {
  const src = path.join("/from", f), dst = path.join("/data", f);
  let db, snap;
  try {
    db = new DatabaseSync(src, { readOnly: true });
    db.exec("PRAGMA busy_timeout = 10000; PRAGMA trusted_schema = OFF");
    db.prepare("VACUUM INTO ?").run(dst);
  } catch {
    if (db) { try { db.close(); } catch {} db = null; }
    fs.rmSync(dst, { force: true });
    snap = fs.mkdtempSync("/data/.snap-");
    const tmp = path.join(snap, f);
    for (const ext of ["", "-wal", "-shm", "-journal"]) {
      if (fs.existsSync(src + ext)) fs.copyFileSync(src + ext, tmp + ext);
    }
    db = new DatabaseSync(tmp);
    db.exec("PRAGMA busy_timeout = 10000; PRAGMA trusted_schema = OFF");
    db.prepare("VACUUM INTO ?").run(dst);
  } finally {
    if (db) { try { db.close(); } catch {} }
    if (snap) fs.rmSync(snap, { recursive: true, force: true });
  }
}'

# Startet die Fassung $1 mit einer Kopie der Einträge, ohne Netz. So scheitert eine
# Umstellung der Datenbank, bevor sie die echten Einträge erreicht. $3: Statt der laufenden
# Einträge gilt diese Kopie.
rehearse() {
  clear_probe
  local code=0
  if [ -n "${3:-}" ]; then
    ensure_volume "$probe" && fill "$3" "$probe" first 2>&1 || code=21
  elif has_volume "$data"; then
    ensure_volume "$probe" && with_node "$COPY" -v "$data:/from:ro" -v "$probe:/data" 2>&1 || code=21
  fi
  if [ $code -eq 0 ]; then
    (docker compose -p "$probe" --project-directory "$dir/fassungen/$1" -f "$dir/fassungen/$1/probe.yaml" up -d 2>&1 && answers "$probe" "$2") >"$dir/fassungen/$1.log" || code=21
    [ $code -eq 0 ] || { tail -n 5 "$dir/fassungen/$1.log"; docker logs --tail 30 "$probe" 2>&1 || true; }
    rm -f "$dir/fassungen/$1.log"
  fi
  clear_probe
  return $code
}

try_out() {
  if [ -n "${3:-}" ] && has_entries; then drop "$1"; exit 26; fi
  rehearse "$@" || { drop "$1"; exit 21; }
}

# ---- Kopien der Einträge (ADR-0165) ----

# Legt einen Datenbereich an, der demselben Benutzer (node, 1000:1000) wie /data im Produkt gehört.
ensure_volume() {
  has_volume "$1" || helper_run --user 0 --cap-add=CHOWN --entrypoint chown -v "$1:/data" "$HELPER_IMAGE" 1000:1000 /data
}

# Der Platz für die Kopien. Er gehört demselben Benutzer wie /data im Produkt.
shelf() { ensure_volume "$copies"; }

# kopien.cjs mit dem Node.js von DEVwerft. Fehlen Einträge, legt der Aufruf keine an.
keeper() {
  local entries=''
  if has_volume "$data"; then entries="$data:/data"; fi
  helper_run -i --user node --entrypoint node ${entries:+-v "$entries"} -v "$copies:/kopien" "$HELPER_IMAGE" \
    --no-warnings -e "$KEEPER" "$@"
}

# Legt die Kopie $1 in den Datenbereich $2. $3: first, back oder exact.
fill() {
  helper_run --user node --entrypoint node -v "$2:/data" -v "$copies:/kopien:ro" "$HELPER_IMAGE" \
    --no-warnings -e "$KEEPER" fill "$1" "$3" && sync
}

# Hält die tägliche Kopie an, solange sich die Einträge austauschen.
silence() {
  local box
  box=$(docker ps -aq --filter "label=com.docker.compose.project=$name" --filter label=com.docker.compose.service=kopien)
  [ -z "$box" ] || docker rm -f $box >/dev/null
}

# Eine Fassung, mit der sich an den Kopien arbeiten lässt. Ohne gibt es dort keine.
known_copy() {
  release=$(current)
  if [ -z "$release" ] || ! has_volume "$copies"; then exit 27; fi
  if [ -n "${1:-}" ]; then quiet keeper check "$1" || exit 27; fi
}

list_copies() {
  if has_volume "$copies"; then keeper list; else echo '{"copies":[],"trouble":null}'; fi
}

# Nimmt eine Kopie vom Rechner an und nennt ihre Kennung.
accept() {
  local id
  shelf
  id=$(keeper next </dev/null)
  silence
  helper_run -i --user node --entrypoint sh -v "$copies:/kopien" "$HELPER_IMAGE" \
    -c 'mkdir "/kopien/.neu-$1" && tar -xzf - -C "/kopien/.neu-$1"' _ "$id"
  keeper settle "$id" brought </dev/null
  echo "$id"
}

send_copy() {
  known_copy "$1"
  helper_run --user node --entrypoint tar -v "$copies:/kopien:ro" "$HELPER_IMAGE" -czf - -C "/kopien/$1" data
}

# Holt die Kopie $1 zurück. $3 kennzeichnet den Auftrag: Kommt er nach einer abgerissenen
# Verbindung noch einmal, geht es dort weiter, und der Stand von vorher bleibt derselbe.
restore() {
  local id=$1 domain=$2 job=$3 seen='' saved='' was='' log=$dir/holen.log left release result
  read -r seen result 2>/dev/null <"$dir/geholt" || true
  if [ "$seen" = "$job" ]; then exit "$result"; fi
  known_copy "$id"
  has_volume "$data" || exit 27
  seen=''
  read -r seen saved was 2>/dev/null <"$dir/holen" || true
  if [ "$seen" != "$job" ]; then
    room || exit 22
    rehearse "$release" "$domain" "$id" || exit 25
    was=no
    if running; then was=yes; fi
    left=$(container -a)
    silence
    [ -z "$left" ] || docker stop -t 20 "$left" >/dev/null
    if ! saved=$(keeper take before 2>"$log"); then
      tail -n 5 "$log"
      [ $was = no ] || launch "$release" "$domain" >/dev/null 2>&1 || true
      exit 23
    fi
    echo "$job $saved $was" >"$dir/holen"
  fi
  silence
  left=$(container -a)
  [ -z "$left" ] || docker stop -t 20 "$left" >/dev/null
  if fill "$id" "$data" back >"$log" 2>&1 && { [ "$was" = no ] || launch "$release" "$domain" >>"$log" 2>&1; }; then
    result=0
  else
    tail -n 10 "$log"
    silence
    left=$(container -a)
    [ -z "$left" ] || docker stop -t 20 "$left" >/dev/null
    fill "$saved" "$data" exact >>"$log" 2>&1 || exit 1
    [ "$was" = no ] || launch "$release" "$domain" >>"$log" 2>&1 || exit 1
    result=25
  fi
  echo "$job $result" >"$dir/geholt"
  rm -f "$dir/holen" "$log"
  return $result
}

# ---- Der Eingang: https für alle Produkte ----

reload_web() {
  for _ in $(seq 20); do
    quiet web exec -T web caddy reload --config /etc/caddy/Caddyfile && return
    sleep 1
  done
  return 1
}

start_web() {
  mkdir -p "$WEB/caddy/sites"
  echo 'import sites/*.caddy' >"$WEB/caddy/Caddyfile"
  cat >"$WEB/compose.yaml" <<YAML
name: dw-web
services:
  web:
    image: $PROXY_IMAGE
    restart: unless-stopped
    ports: ["80:80", "443:443"]
    cap_drop: [ALL]
    cap_add: [NET_BIND_SERVICE]
    security_opt: ["no-new-privileges:true"]
    volumes:
      - ./caddy:/etc/caddy:ro
      - certificates:/data
    networks: [web]
    logging: { driver: json-file, options: { max-size: 10m, max-file: "3" } }
networks:
  web: { name: devwerft-web }
volumes:
  certificates:
YAML
  web up -d >/dev/null && reload_web
}

# Ohne Produkte gibt der Eingang die Ports wieder frei. Die Zertifikate bleiben.
settle_web() {
  if ls "$WEB"/caddy/sites/*.caddy >/dev/null 2>&1; then reload_web; elif [ -f "$WEB/compose.yaml" ]; then web down >/dev/null 2>&1; fi
}

certified() { quiet web exec -T web sh -c 'ls /data/caddy/certificates/*/"$1"/"$1".crt' _ "$1"; }

# Meldet die Adresse beim Eingang an und wartet auf das Zertifikat.
open_site() {
  local domain=$1 site=$WEB/caddy/sites/$name.caddy old
  mkdir -p "$WEB/caddy/sites"
  old=$(cat "$site" 2>/dev/null || true)
  printf '%s {\n\treverse_proxy %s:3000\n}\n' "$domain" "$2" >"$site"
  if start_web; then
    for _ in $(seq 60); do certified "$domain" && return; sleep 2; done
  fi
  web logs --no-log-prefix --tail 200 web 2>/dev/null | sed -n 's/.*"level":"error".*"error":"\([^"]*\)".*/\1/p' | tail -n 1
  if [ -n "$old" ]; then printf '%s\n' "$old" >"$site"; else rm -f "$site"; fi
  settle_web || true
  exit 30
}

# ---- Der Wechsel und der Weg zurück ----

# So sieht die Datenbank aus: Tabellen und ausgeführte Umstellungen, keine Einträge.
SHAPE='const fs = require("node:fs"), os = require("node:os"), path = require("node:path"), { DatabaseSync } = require("node:sqlite");
let out = "";
const work = fs.mkdtempSync(path.join(os.tmpdir(), "dw-shape-"));
try {
  for (const f of fs.readdirSync("/data").filter((n) => n.endsWith(".sqlite")).sort()) {
    const src = path.join("/data", f);
    let db;
    try {
      db = new DatabaseSync(src, { readOnly: true });
      db.exec("PRAGMA busy_timeout = 10000; PRAGMA trusted_schema = OFF");
      if (JSON.stringify(db.prepare("PRAGMA quick_check").all()) !== JSON.stringify([{ quick_check: "ok" }])) process.exit(1);
    } catch {
      if (db) { try { db.close(); } catch {} db = null; }
      const tmp = path.join(work, f);
      for (const ext of ["", "-wal", "-shm", "-journal"]) {
        if (fs.existsSync(src + ext)) fs.copyFileSync(src + ext, tmp + ext);
      }
      db = new DatabaseSync(tmp);
      db.exec("PRAGMA busy_timeout = 10000; PRAGMA trusted_schema = OFF");
      if (JSON.stringify(db.prepare("PRAGMA quick_check").all()) !== JSON.stringify([{ quick_check: "ok" }])) process.exit(1);
    }
    const all = (sql) => JSON.stringify(db.prepare(sql).all());
    out += f + all("SELECT type, name, sql FROM sqlite_master ORDER BY type, name");
    try { out += all("SELECT name, checksum FROM _migrations ORDER BY name"); } catch {}
    db.close();
  }
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}
console.log(require("node:crypto").createHash("sha256").update(out).digest("hex"));'

shape() { with_node "$SHAPE" -v "$1:/data:ro" 2>/dev/null || echo "unlesbar $1"; }

# Kopiert einen Datenbereich in einen anderen, den es danach genau so gibt.
copy_volume() {
  helper_run --user 0 --cap-add=CHOWN --cap-add=FOWNER --cap-add=DAC_OVERRIDE --entrypoint sh \
    -v "$1:/from:ro" -v "$2:/to" "$HELPER_IMAGE" \
    -c 'find /to -mindepth 1 -delete && cp -a /from/. /to/ && sync'
}

# Reicht der Platz für eine Kopie der Einträge?
room() {
  need=$(helper_run --user 0 --cap-add=DAC_READ_SEARCH --entrypoint du -v "$data:/from:ro" "$HELPER_IMAGE" -sk /from | awk '{ print int($1 / 1024) }')
  [ "$(free_mb "$(docker info --format '{{.DockerRootDir}}')")" -gt $((need * 2 + 300)) ]
}

launch() { shelf && compose "$1" up -d --remove-orphans 2>&1 && answers "$(container -a)" "$2"; }

point_to() { ln -sfn "fassungen/$1" "$dir/jetzt"; }

# Holt die Fassung $1 zurück. Hat die neue die Datenbank umgebaut, gelten die Einträge
# von vor dem Wechsel, sonst bleibt auch, was inzwischen dazukam. Lässt sich wiederholen.
back() {
  local old=$1 domain=$2 left
  if [ "$(current)" = "$old" ] && running && [ ! -f "$dir/zurueck" ]; then return; fi
  left=$(container -a)
  [ -z "$left" ] || docker rm -f "$left" >/dev/null
  silence
  if [ "$(cat "$dir/vorher" 2>/dev/null)" = "$old" ]; then
    if [ ! -f "$dir/zurueck" ] && [ "$(shape "$data")" != "$(shape "$before")" ]; then
      # Das Ersetzte bleibt bis zum nächsten Mal liegen.
      copy_volume "$data" "${name}_verworfen" || return 1
      : >"$dir/zurueck"
    fi
    if [ -f "$dir/zurueck" ]; then
      copy_volume "$before" "$data" || return 1
      rm -f "$dir/zurueck"
    fi
  fi
  point_to "$old"
  launch "$old" "$domain"
}

switch() {
  local new=$1 domain=$2 copy=${3:-} left kept was_running='' rollback_ok=yes log=$dir/wechsel.log old
  old=$(current)
  if [ "$old" = "$new" ] && running; then return; fi
  # Schon gescheitert und zurückgenommen, die Antwort ging unterwegs verloren.
  [ -d "$dir/fassungen/$new" ] || exit 21
  if running; then was_running=yes; fi
  : >"$log"
  if [ -n "$copy" ]; then
    # Vorhandene Einträge ersetzt das nie.
    if has_entries; then drop "$new"; exit 26; fi
    silence
    docker volume rm -f "$data" >/dev/null 2>&1 || true
    ensure_volume "$data"
    : >"$dir/fuellung"
    if ! fill "$copy" "$data" first >>"$log" 2>&1; then
      docker volume rm -f "$data" >/dev/null 2>&1 || true
      rm -f "$dir/fuellung"
      tail -n 20 "$log"
      drop "$new"
      exit 23
    fi
    rm -f "$dir/fuellung" "$dir/vorher"
  elif has_volume "$data"; then
    room || { drop "$new"; exit 22; }
    silence
    left=$(container -a)
    [ -z "$left" ] || docker stop -t 20 "$left" >/dev/null
    rm -f "$dir/vorher"
    if copy_volume "$data" "$before" >>"$log" 2>&1; then
      echo "$old" >"$dir/vorher"
    else
      [ -z "$was_running" ] || docker start "$left" >/dev/null
      tail -n 20 "$log"
      drop "$new"
      exit 23
    fi
  fi
  point_to "$new"
  if launch "$new" "$domain" >>"$log" 2>&1; then
    rm -f "$log"
    for kept in "$dir"/fassungen/*/; do
      kept=$(basename "$kept")
      [ "$kept" = "$new" ] || [ "$kept" = "$old" ] || drop "$kept"
    done
    return
  fi
  tail -n 5 "$log"
  docker logs --tail 30 "$(container -a)" 2>&1 || true
  if [ -n "$was_running" ]; then
    back "$old" "$domain" >>"$log" 2>&1 || exit 24
  else
    # Vorher lief hier nichts, danach auch nicht.
    compose "$new" down >/dev/null 2>&1 || true
    silence
    if [ -n "$old" ] && [ -z "$copy" ]; then
      if [ -f "$dir/vorher" ] && ! copy_volume "$before" "$data" >>"$log" 2>&1; then
        rollback_ok=no
      fi
      point_to "$old"
    else
      # Vorhandene Einträge niemals löschen, außer nach einer abgebrochenen ersten Füllung.
      [ -z "$copy" ] || docker volume rm -f "$data" >/dev/null 2>&1 || true
      if [ -n "$old" ]; then point_to "$old"; else rm -f "$dir/jetzt"; fi
    fi
    rm -f "$WEB/caddy/sites/$name.caddy"
    settle_web || true
  fi
  drop "$new"
  [ "$rollback_ok" = yes ] || exit 24
  exit 21
}

# Nimmt das Produkt aus dem Netz. Einträge, Zertifikat und die letzte Fassung bleiben.
stop() {
  rm -f "$WEB/caddy/sites/$name.caddy"
  release=$(current)
  [ -z "$release" ] || quiet compose "$release" down
  # Ohne Produkt hat der Wächter hier nichts mehr zu tun (guard.sh).
  rm -f "$ROOT/wache/produkte/$name.json" "$ROOT/wache/stand/$name.json"
  if [ -z "$(ls -A "$ROOT/wache/produkte" 2>/dev/null)" ]; then quiet docker rm -f dw-wache || true; fi
  settle_web
}

case "$command" in
  inspect) inspect ;;
  install) install_docker ;;
  receive) valid_release "${3:-}" || exit 2; lock; receive "$3" ;;
  build) valid_release "${3:-}" || exit 2; lock; build "$3" ;;
  try)
    valid_release "${3:-}" || exit 2
    valid_domain "${4:-}" || exit 2
    if [ -n "${5:-}" ]; then valid_id "$5" || exit 2; fi
    lock
    try_out "$3" "$4" "${5:-}"
    ;;
  open)
    valid_domain "${3:-}" || exit 2
    valid_alias "${4:-}" || exit 2
    lock
    steady
    open_site "$3" "$4"
    ;;
  switch)
    valid_release "${3:-}" || exit 2
    valid_domain "${4:-}" || exit 2
    if [ -n "${5:-}" ]; then valid_id "$5" || exit 2; fi
    lock
    steady
    switch "$3" "$4" "${5:-}"
    ;;
  back)
    valid_release "${3:-}" || exit 2
    valid_domain "${4:-}" || exit 2
    lock
    steady
    back "$3" "$4" >"$dir/zurueck.log" 2>&1 || { tail -n 20 "$dir/zurueck.log"; exit 24; }
    rm -f "$dir/zurueck.log"
    ;;
  stop) lock; steady; stop ;;
  copies) list_copies ;;
  accept)
    if [ -n "${3:-}" ]; then valid_release "$3" || exit 2; fi
    lock
    accept
    ;;
  send) valid_id "${3:-}" || exit 2; send_copy "$3" ;;
  restore)
    valid_id "${3:-}" || exit 2
    valid_domain "${4:-}" || exit 2
    valid_job "${5:-}" || exit 2
    lock
    steady
    restore "$3" "$4" "$5"
    ;;
  invite)
    box=$(container)
    [ -n "$box" ] || exit 2
    docker exec "$box" node server/invite.js
    ;;
  *) exit 2 ;;
esac
