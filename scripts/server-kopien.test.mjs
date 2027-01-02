// Die Kopien der Einträge auf dem eigenen Server (ADR-0165), hier ohne Server: dasselbe
// Programm, das dort läuft, mit zwei Ordnern auf diesem Rechner.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";

const { DatabaseSync } = createRequire(import.meta.url)("node:sqlite");
const root = path.resolve(import.meta.dirname, "..");
const KEEPER = readFileSync(path.join(root, "crates/devwerft-core/src/publish/server/kopien.cjs"), "utf8");
const DAY = 24 * 3600 * 1000;
let dir, data, copies;

beforeEach(() => {
  dir = mkdtempSync(path.join(tmpdir(), "kopien-"));
  [data, copies] = [path.join(dir, "data"), path.join(dir, "kopien")];
  mkdirSync(path.join(data, "files"), { recursive: true });
  mkdirSync(copies);
  sql(`PRAGMA journal_mode = WAL;
    CREATE TABLE _migrations (name TEXT, checksum TEXT);
    INSERT INTO _migrations VALUES ('0001_accounts.sql', 'a'), ('0005_messages.sql', 'b');
    CREATE TABLE entries (title TEXT); INSERT INTO entries VALUES ('Milch');
    CREATE TABLE sessions (token TEXT); INSERT INTO sessions VALUES ('alt');
    CREATE TABLE password_resets (token TEXT);
    CREATE TABLE messages (state TEXT); INSERT INTO messages VALUES ('waiting'), ('sent');
    CREATE TABLE reminders (remind_at INTEGER); INSERT INTO reminders VALUES (1), (9999999999999);`);
  writeFileSync(path.join(data, "files", "foto"), "Bild");
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

function sql(text, file = path.join(data, "app.sqlite")) {
  const db = new DatabaseSync(file);
  try {
    if (!text.startsWith("SELECT")) return db.exec(text);
    return db.prepare(text).all().map((row) => Object.values(row)[0]);
  } finally {
    db.close();
  }
}
function run(...args) {
  const out = spawnSync(process.execPath, ["--no-warnings", "-e", KEEPER, ...args], {
    encoding: "utf8",
    env: { ...process.env, DW_DATA: data, DW_COPIES: copies },
  });
  return { ok: out.status === 0, text: (out.stdout + out.stderr).trim() };
}
const list = () => JSON.parse(run("list").text);
/** Macht eine Kopie so alt, wie sie nach `days` Tagen wäre. */
function age(id, days) {
  const old = String(Number(id) - days * DAY).padStart(15, "0");
  renameSync(path.join(copies, id), path.join(copies, old));
  const file = path.join(copies, old, "kopie.json");
  const meta = JSON.parse(readFileSync(file, "utf8"));
  writeFileSync(file, JSON.stringify({ ...meta, at: Math.floor(Number(old) / 1000) }));
  return old;
}

test("einmal am Tag eine geprüfte Kopie, unveränderte Fotos nur einmal", () => {
  expect(run("daily").ok).toBe(true);
  expect(run("daily").ok).toBe(true);
  let [first, ...more] = list().copies;
  expect(more).toEqual([]);
  expect(first).toMatchObject({ kind: "daily", tables: { entries: 1 }, migrations: { "0001_accounts.sql": "a" } });
  const old = age(first.id, 1);
  sql("INSERT INTO entries VALUES ('Brot')");
  expect(run("daily").ok).toBe(true);
  const [second] = list().copies;
  expect(second.tables.entries).toBe(2);
  const photo = (id) => statSync(path.join(copies, id, "data/files/foto")).ino;
  expect(photo(second.id)).toBe(photo(old));
});

test("eine beschädigte Datenbank ersetzt keine gute Kopie und wird gemeldet", () => {
  run("daily");
  age(list().copies[0].id, 2);
  const file = path.join(data, "app.sqlite");
  const bytes = readFileSync(file);
  bytes.fill(7, 100);
  writeFileSync(file, bytes);
  expect(run("daily").ok).toBe(false);
  const { copies: left, trouble } = list();
  expect(left).toHaveLength(1);
  expect(trouble.text).not.toBe("");
  // Zurückholen geht trotzdem, und auch der beschädigte Stand bleibt liegen.
  const before = run("take", "before");
  expect(before.ok, before.text).toBe(true);
  expect(run("fill", left[0].id, "back").ok).toBe(true);
  expect(sql("SELECT title FROM entries")).toEqual(["Milch"]);
  expect(run("fill", before.text, "exact").ok).toBe(true);
  expect(readFileSync(file).equals(bytes)).toBe(true);
});

test("alte Kopien gehen nach der Regel, die in der Oberfläche steht", () => {
  run("daily");
  const { id } = list().copies[0];
  const source = path.join(copies, id);
  for (let day = 1; day <= 80; day++) {
    const old = path.join(copies, String(Number(id) - day * DAY).padStart(15, "0"));
    mkdirSync(path.join(old, "data"), { recursive: true });
    const meta = JSON.parse(readFileSync(path.join(source, "kopie.json"), "utf8"));
    writeFileSync(path.join(old, "kopie.json"), JSON.stringify({ ...meta, at: Math.floor(Number(path.basename(old)) / 1000) }));
  }
  for (let i = 0; i < 5; i++) expect(run("take", "before").ok).toBe(true);
  const left = list().copies;
  const daily = left.filter((c) => c.kind === "daily").map((c) => Math.round((Number(id) / 1000 - c.at) / 86400));
  expect(daily.slice(0, 7)).toEqual([0, 1, 2, 3, 4, 5, 6]);
  expect(daily).toHaveLength(11);
  expect(daily.at(-1)).toBeGreaterThan(21);
  expect(daily.at(-1)).toBeLessThan(42);
  expect(left.filter((c) => c.kind === "before")).toHaveLength(3);
});

test("zurückgeholt: Einträge und Fotos wie damals, alte Anmeldungen und E-Mails nicht", () => {
  run("daily");
  const { id } = list().copies[0];
  sql("DELETE FROM entries");
  rmSync(path.join(data, "files", "foto"));
  writeFileSync(path.join(data, "files", "neu"), "x");
  mkdirSync(path.join(data, "backups"));
  writeFileSync(path.join(data, "backups", "eigene"), "x");
  const done = run("fill", id, "back");
  expect(done.ok, done.text).toBe(true);
  expect(sql("SELECT title FROM entries")).toEqual(["Milch"]);
  expect(sql("SELECT count(*) FROM sessions")).toEqual([0]);
  expect(sql("SELECT state FROM messages ORDER BY state")).toEqual(["sent", "shown"]);
  expect(sql("SELECT remind_at FROM reminders")).toEqual([9999999999999]);
  expect(readdirSync(path.join(data, "files"))).toEqual(["foto"]);
  expect(existsSync(path.join(data, "backups", "eigene"))).toBe(true);
  // Die Kopie selbst bleibt, wie sie war.
  expect(sql("SELECT count(*) FROM sessions", path.join(copies, id, "data/app.sqlite"))).toEqual([1]);
  // Beim ersten Mal ist eine fällige Erinnerung noch nicht hinausgegangen.
  run("fill", id, "first");
  expect(sql("SELECT count(*) FROM reminders")).toEqual([2]);
});

test("vom Rechner mitgebracht zählt erst nach der Prüfung", () => {
  const id = run("next").text;
  const into = path.join(copies, `.neu-${id}`, "data");
  mkdirSync(into, { recursive: true });
  writeFileSync(path.join(into, "app.sqlite"), Buffer.concat([Buffer.from("SQLite format 3\0"), Buffer.alloc(900, 7)]));
  expect(run("settle", id, "brought").ok).toBe(false);
  expect(list().copies).toEqual([]);
  expect(run("fill", id, "first").ok).toBe(false);
  expect(sql("SELECT title FROM entries")).toEqual(["Milch"]);
});

test("untersucht keine SQLite-Dateien in Unterordnern", () => {
  writeFileSync(path.join(data, "files", "upload.sqlite"), Buffer.concat([Buffer.from("SQLite format 3\0"), Buffer.alloc(128, 9)]));
  const done = run("daily");
  expect(done.ok, done.text).toBe(true);
  expect(list().copies).toHaveLength(1);
});

test("übersteht abweichende _migrations-Tabelle und Tabellennamen wie __proto__", () => {
  sql(`DROP TABLE _migrations;
    CREATE TABLE _migrations (id INTEGER);
    INSERT INTO _migrations VALUES (1);
    CREATE TABLE "__proto__" (v TEXT);
    INSERT INTO "__proto__" VALUES ('x');`);
  const done = run("daily");
  expect(done.ok, done.text).toBe(true);
  const [copy] = list().copies;
  expect(copy.migrations).toBeNull();
  expect(copy.tables.__proto__).toBe(1);
  expect(Object.prototype.v).toBeUndefined();
});

test("ignoriert eine beschädigte fehler.json beim Auflisten", () => {
  writeFileSync(path.join(copies, "fehler.json"), "{kaputt");
  expect(list()).toEqual({ copies: [], trouble: null });
});

