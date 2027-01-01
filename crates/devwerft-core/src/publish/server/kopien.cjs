// Kopien der Einträge auf dem eigenen Server (ADR-0165). Läuft dort mit dem Node.js des
// Produkts und ohne Netz: einmal am Tag im Container „kopien“, sonst für server.sh.
//
// Jede Kopie liegt in kopien/KENNUNG/ mit kopie.json und data/. Sie heißt erst so, wenn sie
// vollständig und geprüft ist. Fotos und Dateien, die sich nicht geändert haben, teilen sich
// die Kopien, sie brauchen nur einmal Platz.
//
// Kurze Fehler wie „space“ übersetzt `reason` in copies.rs in ganze Sätze.
const fs = require("node:fs");
const path = require("node:path");
const sqlite = require("node:sqlite");

const DATA = process.env.DW_DATA || "/data";
const COPIES = process.env.DW_COPIES || "/kopien";
const HOUR = 3600 * 1000;
const WEEK = 7 * 24 * HOUR;
/** Diese Regel steht auch in der Oberfläche: publish.copies.rule. */
const KEEP = { days: 7, weeks: 4, others: 3 };
/** So viel bleibt auf dem Server immer frei. */
const RESERVE = 300 * 1024 * 1024;
const TROUBLE = path.join(COPIES, "fehler.json");
const place = (id) => path.join(COPIES, id);

function isKnownDbPath(relPath) {
  return path.dirname(relPath) === "." && (relPath === "app.sqlite" || relPath.endsWith(".sqlite"));
}

function isDatabase(file) {
  let handle;
  try {
    handle = fs.openSync(file, "r");
    const start = Buffer.alloc(16);
    fs.readSync(handle, start, 0, 16, 0);
    return start.toString("latin1") === "SQLite format 3\0";
  } catch {
    return false;
  } finally {
    if (handle !== undefined) fs.closeSync(handle);
  }
}

/** Alle echten Dateien. Verweise fehlen, ebenso eigene Sicherungen des Produkts und Nebendateien. */
function files(root, dir = "") {
  return fs.readdirSync(path.join(root, dir), { withFileTypes: true }).flatMap((one) => {
    const file = path.join(dir, one.name);
    if (file === "backups") return [];
    if (one.isDirectory()) return files(root, file);
    const main = file.replace(/-(wal|shm|journal)$/, "");
    return !one.isFile() || (main !== file && isKnownDbPath(main) && isDatabase(path.join(root, main))) ? [] : [file];
  });
}

function open(file, readOnly = false) {
  const db = new sqlite.DatabaseSync(file, { readOnly });
  db.exec("PRAGMA busy_timeout = 10000; PRAGMA trusted_schema = OFF");
  return db;
}

async function copyDatabase(from, to) {
  const source = open(from, true);
  try {
    // In einem Zug, sonst beginnt die Kopie bei jeder Änderung von vorn.
    if (sqlite.backup) await sqlite.backup(source, to, { rate: 1 << 30 });
    else source.prepare("VACUUM INTO ?").run(to);
  } finally {
    source.close();
  }
}

/** Prüft eine Datenbank und sagt, was darin steht, ohne einen einzigen Eintrag. */
function examine(file) {
  const db = open(file);
  try {
    db.exec("PRAGMA journal_mode = DELETE");
    const answer = db.prepare("PRAGMA integrity_check").get();
    if (answer.integrity_check !== "ok") throw new Error(`damaged: ${answer.integrity_check}`);
    const tables = Object.create(null);
    const names = db.prepare("SELECT name FROM pragma_table_list WHERE schema = 'main' AND type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'").all();
    for (const { name } of names) {
      tables[name] = db.prepare(`SELECT count(*) AS n FROM "${name.replaceAll('"', '""')}"`).get().n;
    }
    let migrations = null;
    if (Object.hasOwn(tables, "_migrations")) {
      try {
        migrations = Object.fromEntries(db.prepare("SELECT name, checksum FROM _migrations").all().map((m) => [m.name, m.checksum]));
      } catch {
        migrations = null;
      }
    }
    return { tables, migrations };
  } finally {
    db.close();
  }
}

/** Alle Kopien, die neueste zuerst. */
function list() {
  if (!fs.existsSync(COPIES)) return [];
  return fs.readdirSync(COPIES).filter((name) => /^\d{15}$/.test(name)).sort().reverse().flatMap((id) => {
    try {
      return [{ ...JSON.parse(fs.readFileSync(path.join(place(id), "kopie.json"), "utf8")), id }];
    } catch {
      return [];
    }
  });
}

function known(id) {
  const copy = list().find((one) => one.id === id);
  if (!copy) throw new Error("Diese Kopie gibt es nicht mehr.");
  return copy;
}

const working = (id) => path.join(COPIES, `.neu-${id}`);
const nextId = () => String(Math.max(Date.now(), Number(list()[0]?.id ?? 0) + 1)).padStart(15, "0");

/**
 * Prüft, was in `.neu-ID` liegt, und führt es erst danach als Kopie. Nur der Stand vor dem
 * Zurückholen darf beschädigt sein: Ihn zu ersetzen ist dann gerade der Grund.
 */
function settle(id, kind) {
  const data = path.join(working(id), "data");
  const all = files(data);
  if (!all.length) throw new Error("empty");
  let found = { tables: Object.create(null), migrations: null };
  let bytes = 0;
  for (const file of all) {
    if (isKnownDbPath(file) && isDatabase(path.join(data, file))) {
      try {
        const seen = examine(path.join(data, file));
        if (file === "app.sqlite") found = seen;
      } catch (error) {
        if (kind !== "before") throw error;
        found = { tables: Object.create(null), migrations: null, damaged: true };
      }
    }
    bytes += fs.statSync(path.join(data, file)).size;
  }
  const at = Math.floor(Number(id) / 1000);
  fs.writeFileSync(path.join(working(id), "kopie.json"), JSON.stringify({ at, kind, bytes, ...found }));
  fs.renameSync(working(id), place(id));
  tidy();
}

/** Kopiert, was gerade im Datenordner steht. Für `before` steht das Produkt dabei still. */
async function take(kind) {
  const id = nextId();
  const before = list()[0];
  const into = path.join(working(id), "data");
  const missing = (error) => {
    if (error.code !== "ENOENT") throw error;
  };
  const same = (a, b) => a.size === b.size && Math.floor(a.mtimeMs / 1000) === Math.floor(b.mtimeMs / 1000);
  const old = (file) => {
    const last = before && path.join(place(before.id), "data", file);
    return last && fs.existsSync(last) && same(fs.statSync(last), fs.statSync(path.join(DATA, file))) ? last : null;
  };
  const plain = () => {
    for (const file of files(DATA)) {
      const [from, to] = [path.join(DATA, file), path.join(into, file)];
      if (fs.existsSync(to) || (isKnownDbPath(file) && isDatabase(from))) continue;
      try {
        fs.mkdirSync(path.dirname(to), { recursive: true });
        const last = old(file);
        if (last) fs.linkSync(last, to);
        else {
          const { atime, mtime } = fs.statSync(from);
          fs.copyFileSync(from, to);
          fs.utimesSync(to, atime, mtime);
        }
      } catch (error) {
        missing(error);
      }
    }
  };
  const need = files(DATA).filter((file) => (isKnownDbPath(file) && isDatabase(path.join(DATA, file))) || !old(file))
    .reduce((sum, file) => sum + fs.statSync(path.join(DATA, file)).size, 0);
  const { bavail, bsize } = fs.statfsSync(COPIES);
  if (bavail * bsize < need + RESERVE) throw new Error("space");
  fs.mkdirSync(into, { recursive: true });
  try {
    // Dateien vor und nach der Datenbank: So fehlt keine, auf die ein Eintrag verweist.
    plain();
    for (const file of files(DATA).filter((one) => isKnownDbPath(one) && isDatabase(path.join(DATA, one)))) {
      const [from, to] = [path.join(DATA, file), path.join(into, file)];
      fs.mkdirSync(path.dirname(to), { recursive: true });
      if (kind !== "before") await copyDatabase(from, to);
      // Das Produkt steht still. Byte für Byte klappt auch, was sich nicht mehr öffnen lässt.
      else for (const end of ["", "-wal", "-shm", "-journal"]) if (fs.existsSync(from + end)) fs.copyFileSync(from + end, to + end);
    }
    plain();
    settle(id, kind);
  } finally {
    fs.rmSync(working(id), { recursive: true, force: true });
  }
  return id;
}

/** Was zu viel ist, geht. Erst danach, damit nie die letzte gute Kopie fehlt. */
function tidy() {
  const all = list();
  const daily = all.filter((copy) => copy.kind === "daily");
  const keep = new Set(daily.slice(0, KEEP.days));
  const week = (copy) => Math.floor((copy.at * 1000) / WEEK);
  const weeks = new Set([...keep].map(week));
  const enough = weeks.size + KEEP.weeks;
  for (const copy of daily) {
    if (weeks.size < enough && !weeks.has(week(copy))) {
      weeks.add(week(copy));
      keep.add(copy);
    }
  }
  for (const copy of all.filter((one) => one.kind !== "daily").slice(0, KEEP.others)) keep.add(copy);
  for (const copy of all.filter((one) => !keep.has(one))) {
    fs.rmSync(path.join(place(copy.id), "kopie.json"), { force: true });
    fs.rmSync(place(copy.id), { recursive: true, force: true });
  }
  // Reste, nach einem Stromausfall etwa. Was gerade entsteht, ist jünger.
  for (const name of fs.readdirSync(COPIES)) {
    const file = path.join(COPIES, name);
    const rest = name.startsWith(".neu-") || (/^\d{15}$/.test(name) && !fs.existsSync(path.join(file, "kopie.json")));
    if (rest && Date.now() - fs.statSync(file).mtimeMs > 24 * HOUR) fs.rmSync(file, { recursive: true, force: true });
  }
}

/** Sieht stündlich nach, ob die Kopie von heute noch fehlt. */
async function daily() {
  const last = list().find((copy) => copy.kind === "daily");
  const age = last ? Date.now() - last.at * 1000 : Infinity;
  if ((age >= 0 && age < 23 * HOUR) || !files(DATA).length) return;
  try {
    await take("daily");
    fs.rmSync(TROUBLE, { force: true });
  } catch (error) {
    const tmp = `${TROUBLE}.neu`;
    fs.writeFileSync(tmp, JSON.stringify({ at: Math.floor(Date.now() / 1000), text: error.message }));
    fs.renameSync(tmp, TROUBLE);
    throw error;
  }
}

/**
 * Legt eine Kopie in den Datenordner. Mit `exact` genau so, wie sie ist. Sonst gelten alte
 * Anmeldungen nicht wieder, und was seitdem per E-Mail hinausging, geht kein zweites Mal hinaus.
 */
function fill(id, how) {
  known(id);
  for (const name of fs.readdirSync(DATA)) {
    if (name !== "backups") fs.rmSync(path.join(DATA, name), { recursive: true, force: true });
  }
  fs.cpSync(path.join(place(id), "data"), DATA, { recursive: true, preserveTimestamps: true });
  const main = path.join(DATA, "app.sqlite");
  if (how === "exact" || !isDatabase(main)) return;
  const { migrations } = examine(main);
  const db = open(main);
  // Nur in den Bausteinen von DEVwerft heißt das so. Anderswo können „sessions“ Trainings sein.
  if (migrations?.["0001_accounts.sql"]) db.exec("DELETE FROM sessions; DELETE FROM password_resets");
  if (migrations?.["0005_messages.sql"]) {
    db.exec("UPDATE messages SET state = 'shown' WHERE state IN ('waiting', 'handed')");
    if (how === "back") db.prepare("DELETE FROM reminders WHERE remind_at <= ?").run(Date.now());
  }
  db.close();
}

const commands = {
  daily,
  take: async (kind) => console.log(await take(kind)),
  next: () => console.log(nextId()),
  settle: (id, kind) => settle(id, kind),
  check: (id) => void known(id),
  fill,
  list() {
    let trouble = null;
    try {
      if (fs.existsSync(TROUBLE)) {
        const parsed = JSON.parse(fs.readFileSync(TROUBLE, "utf8"));
        if (parsed && typeof parsed === "object" && typeof parsed.at === "number" && typeof parsed.text === "string") {
          trouble = { at: parsed.at, text: parsed.text };
        }
      }
    } catch {
      trouble = null;
    }
    console.log(JSON.stringify({ copies: list(), trouble }));
  },
};

const [command, ...rest] = process.argv.slice(1);
Promise.resolve().then(() => commands[command](...rest)).catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
