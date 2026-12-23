// Legt in jeder Tabelle einer Wegwerf-Datenbank einen Eintrag an, der dem Testkonto gehört und
// an seiner Markierung wiederzuerkennen ist. Gibt den Stand aller Tabellen aus.
// Aufruf: node -e <dies> <ordner> <markierung> <mail des testkontos>
const { DatabaseSync } = require("node:sqlite");
const fs = require("node:fs");
const path = require("node:path");

const [folder, mark, email] = process.argv.slice(1);
const quote = (name) => `"${name.replaceAll('"', '""')}"`;

function isDatabase(file) {
  const start = Buffer.alloc(16);
  const handle = fs.openSync(file, "r");
  fs.readSync(handle, start, 0, 16, 0);
  fs.closeSync(handle);
  return start.toString("latin1") === "SQLite format 3\0";
}

const file = fs
  .readdirSync(folder, { withFileTypes: true })
  .filter((entry) => entry.isFile())
  .map((entry) => path.join(folder, entry.name))
  .find(isDatabase);
if (!file) throw new Error("keine Datenbank");
const db = new DatabaseSync(file);
db.exec("PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON");

const tables = new Map();
for (const { name, type } of db.prepare("PRAGMA main.table_list").all()) {
  if (type !== "table" || name.startsWith("sqlite_") || ["_migrations", "_faults"].includes(name)) continue;
  tables.set(name, {
    columns: db.prepare(`PRAGMA table_xinfo(${quote(name)})`).all().filter((c) => c.hidden === 0),
    links: db.prepare(`PRAGMA foreign_key_list(${quote(name)})`).all(),
    sql: db.prepare("SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?").get(name).sql,
  });
}
const rows = (table) => db.prepare(`SELECT * FROM ${quote(table)}`).all();
const keyOf = (table) => tables.get(table).columns.filter((c) => c.pk).sort((a, b) => a.pk - b.pk)[0]?.name;

/** Das Testkonto: Tabelle und Zeile, in der seine Mailadresse steht. */
let account = null;
for (const table of tables.keys()) {
  const row = rows(table).find((r) => Object.values(r).includes(email));
  if (row) {
    account = { table, row, id: row[keyOf(table)] };
    break;
  }
}

const marked = (row) => Object.values(row).some((v) => typeof v === "string" && v.includes(mark));

/** Gehört die Zeile schon dem Testkonto? */
function mine(table, row) {
  if (marked(row)) return true;
  if (!account) return false;
  const links = tables.get(table).links.filter((l) => l.table === account.table).map((l) => l.from);
  return Object.entries(row).some(([k, v]) => v === account.id && (typeof v === "string" || links.includes(k)));
}

/** Der erste erlaubte Wert aus `CHECK (spalte IN (…))`. */
function allowed(table, column) {
  const list = new RegExp(`\\b${column}\\b["\`\\]]?\\s+IN\\s*\\(\\s*(?:'((?:[^']|'')*)'|(-?\\d+))`, "i").exec(table.sql);
  if (!list) return undefined;
  return list[2] === undefined ? list[1].replaceAll("''", "'") : Number(list[2]);
}

function value(name, table, column, stack) {
  const link = table.links.find((l) => l.from === column.name);
  if (link) {
    if (link.table === name || stack.includes(link.table) || !tables.has(link.table)) return null;
    const parent = ensure(link.table, stack);
    return parent ? parent[link.to ?? keyOf(link.table)] : null;
  }
  const fixed = allowed(table, column.name);
  if (fixed !== undefined) return fixed;
  if (account && /user|owner|author|account|konto|besitzer|nutzer/i.test(column.name)) return account.id;
  const time = /(_at|_on|date|datum|time|zeit)$/i.test(column.name);
  if (/INT|REAL|NUM|FLOA|DOUB|DEC|BOOL/i.test(column.type)) return time ? Date.now() : 1;
  if (/BLOB/i.test(column.type)) return Buffer.from(mark);
  if (time) return new Date().toISOString();
  if (/mail/i.test(column.name)) return `${mark}-${name}@example.com`;
  return column.pk ? `${mark}-${name}` : `${mark} ${name}`;
}

/** Sorgt für einen eigenen Eintrag und gibt ihn zurück. */
function ensure(name, stack = []) {
  const known = rows(name).find((r) => mine(name, r));
  if (known) return known;
  const table = tables.get(name);
  const automatic = (c) => c.pk && /^INTEGER$/i.test(c.type);
  const all = table.columns.filter((c) => !automatic(c));
  const needed = all.filter((c) => c.pk || c.notnull || table.links.some((l) => l.from === c.name));
  for (const columns of [all, needed]) {
    try {
      const values = columns.map((c) => value(name, table, c, [...stack, name]));
      const names = columns.map((c) => quote(c.name)).join(", ");
      const id = db
        .prepare(`INSERT INTO ${quote(name)} (${names}) VALUES (${columns.map(() => "?").join(", ")}) RETURNING *`)
        .get(...values);
      return id;
    } catch {
      // Der zweite Anlauf füllt nur, was sein muss.
    }
  }
  return null;
}

const state = {};
for (const name of tables.keys()) {
  const fresh = !rows(name).some((r) => mine(name, r));
  const row = ensure(name);
  state[name] = row && {
    row,
    id: row[keyOf(name)] ?? null,
    fresh,
    // Ohne Markierung oder beim Konto selbst sagt eine Antwort nichts über die Tabelle.
    telling: marked(row) && name !== account?.table,
  };
}
db.close();
console.log(JSON.stringify({ account: account !== null, tables: state }, (_, v) => (typeof v === "bigint" ? String(v) : v)));
