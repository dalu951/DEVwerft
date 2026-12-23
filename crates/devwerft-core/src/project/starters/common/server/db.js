// Die Datenbank ist eine einzige Datei. Ihre Form steht in `migrations/`, jede Datei wird
// genau einmal ausgeführt, der Reihe nach und ganz oder gar nicht.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

export const FILE = "app.sqlite";

export function openDatabase(dataDir, migrationsDir) {
  // Nur der eigene Benutzer darf hineinsehen.
  mkdirSync(dataDir, { recursive: true, mode: 0o700 });
  const file = path.join(dataDir, FILE);
  const existed = existsSync(file);
  const db = new DatabaseSync(file);
  try {
    db.exec("PRAGMA busy_timeout = 5000; PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON");
    migrate(db, migrationsDir, existed ? dataDir : null);
    return db;
  } catch (error) {
    db.close();
    throw error;
  }
}

function migrate(db, folder, backupTo) {
  db.exec("CREATE TABLE IF NOT EXISTS _migrations (name TEXT PRIMARY KEY, checksum TEXT NOT NULL, applied_at TEXT NOT NULL)");
  const done = new Map(db.prepare("SELECT name, checksum FROM _migrations").all().map((m) => [m.name, m.checksum]));
  const open = [];
  for (const name of readdirSync(folder).filter((n) => n.endsWith(".sql")).sort()) {
    const sql = readFileSync(path.join(folder, name), "utf8").replaceAll("\r\n", "\n");
    const checksum = createHash("sha256").update(sql).digest("hex");
    if (!done.has(name)) open.push({ name, sql, checksum });
    else if (done.get(name) !== checksum) {
      throw new Error(`migrations/${name} wurde nachträglich geändert. Mach die Änderung rückgängig und lege eine neue Datei an.`);
    }
  }
  if (open.length && backupTo && done.size) backup(db, backupTo);
  for (const { name, sql, checksum } of open) {
    inTransaction(db, () => {
      db.exec(sql);
      db.prepare("INSERT INTO _migrations VALUES (?, ?, ?)").run(name, checksum, new Date().toISOString());
    });
  }
}

/** Vor jeder Umstellung bleibt der alte Stand als Datei liegen. */
function backup(db, dataDir) {
  const folder = path.join(dataDir, "backups");
  mkdirSync(folder, { recursive: true, mode: 0o700 });
  const stamp = new Date().toISOString().replaceAll(/[:.]/g, "-");
  db.prepare("VACUUM INTO ?").run(path.join(folder, `${stamp}.sqlite`));
}

/** Alles in `work` gilt zusammen oder gar nicht. `work` darf nicht warten (kein await). */
export function inTransaction(db, work) {
  db.exec("BEGIN IMMEDIATE");
  try {
    const result = work();
    db.exec("COMMIT");
    return result;
  } catch (error) {
    db.exec("ROLLBACK");
    throw error;
  }
}
