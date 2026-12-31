// Legt in jeder Tabelle einer Wegwerf-Datenbank einen Eintrag an, der dem Testkonto gehört und
// an seiner Markierung wiederzuerkennen ist. Teilen sich Konten etwas über eine Gruppe, gehört
// der Eintrag einer Gruppe mit dem zweiten Testkonto. Kennt die Gruppe die Rollen `owner` und
// `reader`, bekommt es dort die gewünschte (ADR-0143). Gibt den Stand aller Tabellen aus.
// Aufruf: node -e <dies> <ordner> <markierung> <mail des testkontos> <mail des mitglieds> <rolle>
const { DatabaseSync } = require("node:sqlite");
const { createHash } = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");

const [folder, mark, email, mateEmail, mateRole] = process.argv.slice(1);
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
  if (type !== "table" || name.startsWith("sqlite_") || name.startsWith("_")) continue;
  tables.set(name, {
    columns: db.prepare(`PRAGMA table_xinfo(${quote(name)})`).all().filter((c) => c.hidden === 0),
    links: db.prepare(`PRAGMA foreign_key_list(${quote(name)})`).all(),
    unique: db
      .prepare(`PRAGMA index_list(${quote(name)})`)
      .all()
      .filter((index) => index.unique && !index.partial)
      .map((index) => db.prepare(`PRAGMA index_info(${quote(index.name)})`).all().map((c) => c.name)),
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
const secret = (column) => /(^|_)(hash|token|secret)(_|$)/i.test(column.name) && /TEXT|CHAR|^$/i.test(column.type);
/** Codes gibt kein Produkt aus. Mit der Markierung sähe es aus, als fehlte der Zugang dazu. */
const secretOf = (table) => createHash("sha256").update(`${mark} ${table}`).digest("hex");

/**
 * Wer gehört wozu: Tabellen, in denen jedes Paar aus Konto und etwas Drittem nur einmal steht.
 * Je Tabelle der Gruppen die Mitglieder: `{ table, user, group, key }`.
 */
const circles = new Map();
for (const [table, { links, unique }] of account ? tables : []) {
  const user = links.find((l) => l.table === account.table);
  const group = links.find((l) => l !== user && ![account.table, table].includes(l.table) && tables.has(l.table));
  const pair = (columns) => columns.length === 2 && columns.includes(user.from) && columns.includes(group.from);
  if (user && group && unique.some(pair) && !circles.has(group.table)) {
    circles.set(group.table, { table, user: user.from, group: group.from, key: group.to ?? keyOf(group.table) });
  }
}
const mate = account && mateEmail ? rows(account.table).find((r) => Object.values(r).includes(mateEmail)) : undefined;
const mateId = mate?.[keyOf(account.table)];

/** Die Spalte mit den Rollen und alle Rollen außer `owner`. */
function ranks({ table }) {
  for (const { name } of tables.get(table).columns) {
    const all = choices(tables.get(table), name);
    if (all.includes("owner") && all.includes("reader")) return { column: name, roles: all.filter((role) => role !== "owner") };
  }
  return null;
}
const circleOf = (members) => [...circles].find(([, c]) => c.table === members);

/** Ist der einzige Schlüssel ein Verweis, ergänzt die Tabelle eine andere um höchstens eine Zeile je Eintrag. */
function parentOf(table) {
  const keys = tables.get(table).columns.filter((c) => c.pk);
  const link = keys.length === 1 && tables.get(table).links.find((l) => l.from === keys[0].name);
  return link && ![account?.table, table].includes(link.table) && tables.has(link.table) ? link : null;
}

/** Gehört die Zeile schon dem Testkonto? */
function mine(table, row) {
  if (Object.values(row).includes(secretOf(table))) return true;
  const own = circleOf(table);
  // Die Mitgliedschaft in der Gruppe, um die es geht. Andere legt das Produkt selbst an.
  if (own) {
    const group = known(own[0]);
    return Boolean(group) && row[own[1].user] === account.id && row[own[1].group] === group[own[1].key];
  }
  if (marked(row)) return true;
  // Zu eigenen Gruppen des Produkts gibt es vielleicht keinen Weg, deshalb zählt nur die markierte.
  if (circles.has(table)) return false;
  if (tables.get(table).links.some((l) => circles.has(l.table) && row[l.from] === known(l.table)?.[l.to ?? keyOf(l.table)])) return true;
  // Was mit genau einem Eintrag steht und fällt, etwa seine Erinnerung, gehört, wem der Eintrag gehört.
  const parent = parentOf(table);
  if (parent && !parentOf(parent.table) && row[parent.from] === known(parent.table)?.[parent.to ?? keyOf(parent.table)]) return true;
  if (!account) return false;
  const links = tables.get(table).links.filter((l) => l.table === account.table).map((l) => l.from);
  return Object.entries(row).some(([k, v]) => v === account.id && (typeof v === "string" || links.includes(k)));
}

/** Verriete eine Antwort diesen Eintrag? Eine Zeile mit einem Code zählt nur, wenn sonst etwas darin steht. */
function tells(table, row) {
  if (!Object.values(row).includes(secretOf(table))) return marked(row);
  const links = tables.get(table).links.map((l) => l.from);
  return marked(Object.fromEntries(Object.entries(row).filter(([column]) => !links.includes(column))));
}

const known = (table) => rows(table).find((row) => mine(table, row));

/** Die erlaubten Werte aus `CHECK (spalte IN (…))`. */
function choices(table, column) {
  const list = new RegExp(`\\b${column}\\b["\`\\]]?\\s+IN\\s*\\(((?:\\s*,?\\s*(?:'(?:[^']|'')*'|-?\\d+))+)`, "i").exec(table.sql);
  const values = list?.[1].matchAll(/'((?:[^']|'')*)'|(-?\d+)/g) ?? [];
  return [...values].map(([, text, number]) => (number === undefined ? text.replaceAll("''", "'") : Number(number)));
}

/** Womit ein eigener Eintrag entsteht. Das Testkonto verwaltet seine Gruppe. */
function allowed(table, column) {
  const all = choices(table, column);
  return all.includes("owner") ? "owner" : all[0];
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
  if (secret(column)) return secretOf(name);
  if (account && /user|owner|author|account|konto|besitzer|nutzer/i.test(column.name)) return account.id;
  const time = /(_at|_on|date|datum|time|zeit)$/i.test(column.name);
  // Was erst noch kommt, bleibt in der Zukunft. Fällig würde das Produkt den Eintrag selbst ändern.
  const ahead = /remind|expire|due|until|next|send|erinner|fällig|ablauf/i.test(column.name) ? 24 * 60 * 60 * 1000 : 0;
  if (/INT|REAL|NUM|FLOA|DOUB|DEC|BOOL/i.test(column.type)) return time || (ahead && !/BOOL/i.test(column.type)) ? Date.now() + ahead : 1;
  if (/BLOB/i.test(column.type)) return Buffer.from(mark);
  if (time) return new Date(Date.now() + ahead).toISOString();
  if (/mail/i.test(column.name)) return `${mark}-${name}@example.com`;
  return column.pk ? `${mark}-${name}` : `${mark} ${name}`;
}

/** Sorgt für einen eigenen Eintrag und gibt ihn zurück. */
function ensure(name, stack = []) {
  const there = known(name);
  if (there) return there;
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

/** Die Mitgliedschaft des zweiten Testkontos in der Gruppe des Testkontos. */
function joinedAs({ table, user, group }) {
  const own = known(table);
  return own && rows(table).find((r) => r[user] === mateId && r[group] === own[group]);
}

/** Nimmt das zweite Testkonto in die Gruppe auf, mit der gewünschten Rolle. */
function admit(circle) {
  const { table, user, group } = circle;
  const own = ensure(table);
  if (!mate || !own) return false;
  const rank = ranks(circle);
  const role = rank && (rank.roles.includes(mateRole) ? mateRole : "reader");
  if (rank && joinedAs(circle)) {
    db.prepare(`UPDATE ${quote(table)} SET ${quote(rank.column)} = ? WHERE ${quote(user)} = ? AND ${quote(group)} = ?`).run(role, mateId, own[group]);
    return true;
  }
  const row = { ...own, [user]: mateId, ...(rank ? { [rank.column]: role } : {}) };
  for (const c of tables.get(table).columns) {
    if (!c.pk || [user, group, rank?.column].includes(c.name)) continue;
    if (/INT/i.test(c.type)) delete row[c.name];
    else row[c.name] = `${mark}-mitglied`;
  }
  const names = Object.keys(row);
  try {
    db.prepare(`INSERT OR IGNORE INTO ${quote(table)} (${names.map(quote).join(", ")}) VALUES (${names.map(() => "?").join(", ")})`).run(...Object.values(row));
    return true;
  } catch {
    return false;
  }
}

/** Zu einer Zeile des Bausteins für Dateien (ADR-0153) gehört ein Inhalt, an dem er zu erkennen ist. */
const uploads = tables.has("files") && db.prepare("PRAGMA main.table_list").all().some(({ name }) => name === "_files_gone");
function store({ id }) {
  const place = path.join(folder, "files");
  fs.mkdirSync(place, { recursive: true });
  fs.writeFileSync(path.join(place, id), `${mark} upload`);
}

const state = {};
for (const name of tables.keys()) {
  const fresh = !known(name);
  const row = ensure(name);
  if (uploads && name === "files" && row) store(row);
  state[name] = row && {
    row,
    id: row[keyOf(name)] ?? null,
    fresh,
    // Ohne Markierung oder beim Konto selbst sagt eine Antwort nichts über die Tabelle.
    telling: tells(name, row) && name !== account?.table,
  };
}

/** Rollen gibt es nur, wenn eine Gruppe sie kennt. Was `mate` inzwischen selbst geändert hat, steht noch darin. */
const ranked = [...circles].find(([, circle]) => ranks(circle));
let roles = [];
let managed = [];
let standing = null;
if (ranked && mate) {
  const [group, circle] = ranked;
  const { column } = ranks(circle);
  roles = ranks(circle).roles;
  // Mitglieder, die Gruppe selbst und ihre Links gehören zur Verwaltung.
  const links = [...tables].filter(([, t]) => t.columns.some(secret) && t.links.some((l) => l.table === group));
  managed = [circle.table, group, ...links.map(([name]) => name)];
  standing = { table: account.table, id: mateId, role: joinedAs(circle)?.[column] ?? null, row: mate };
}
const joined = mateEmail ? [...circles].filter(([, circle]) => admit(circle)).map(([group]) => group) : [];

/** Wie viele Zeilen an der Gruppe oder am Eintrag des Testkontos hängen. */
function attached(name) {
  const ties = tables.get(name).links.filter((l) => l.table !== account?.table && tables.has(l.table));
  const targets = ties.map((l) => [l.from, known(l.table)?.[l.to ?? keyOf(l.table)]]);
  return rows(name).filter((row) => targets.some(([from, target]) => target !== undefined && row[from] === target)).length;
}
for (const [name, sample] of Object.entries(state)) if (sample) sample.attached = attached(name);
db.close();
const stand = { account: account !== null, tables: state, joined, roles, managed, mate: standing, uploads };
console.log(JSON.stringify(stand, (_, v) => (typeof v === "bigint" ? String(v) : v)));
