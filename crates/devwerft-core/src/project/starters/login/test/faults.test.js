// Fehler im Betrieb werden gezählt, ohne etwas über die Menschen zu verraten.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { openDatabase } from "../server/db.js";
import { createFaults, readLabel } from "../server/faults.js";
import { fileURLToPath } from "node:url";
import { visitor, withApp } from "./help.js";

const KEY = "geheim";
const label = { version: "eins", key: createHash("sha256").update(KEY).digest("hex") };
const withKey = { request: { headers: { authorization: `Bearer ${KEY}` } } };

async function withDatabase(work) {
  const dir = await mkdtemp(path.join(tmpdir(), "app-test-"));
  const db = openDatabase(dir, fileURLToPath(new URL("../migrations", import.meta.url)));
  try {
    await work(db, dir);
  } finally {
    db.close();
    await rm(dir, { recursive: true, force: true });
  }
}

test("ohne Schlüssel gibt es die Adresse nicht", async () => {
  await withApp(
    async (app) => {
      const ask = visitor(app);
      assert.equal((await ask("GET", "/api/faults")).status, 404);
      assert.equal((await ask("GET", "/api/faults", null, { authorization: "Bearer falsch" })).status, 404);
      const list = await ask("GET", "/api/faults", null, { authorization: `Bearer ${KEY}` });
      assert.deepEqual([list.status, list.body], [200, { version: "eins", faults: [] }]);
    },
    { label },
  );
  await withApp(
    async (app) => {
      const list = await visitor(app)("GET", "/api/faults", null, { authorization: `Bearer ${KEY}` });
      assert.equal(list.status, 404);
    },
    { label: null },
  );
});

test("zählt gleiche Fehler zusammen und speichert keine Eingaben", () =>
  withDatabase((db) => {
    const faults = createFaults(db, label);
    for (const name of ["Anna", "Ben"]) faults.note(new TypeError(`${name} hat geheime Post`), "GET /api/entries/:id");
    const [fault, ...more] = faults.list(withKey).faults;
    assert.equal(more.length, 0);
    assert.deepEqual([fault.name, fault.route, fault.count], ["TypeError", "GET /api/entries/:id", 2]);
    assert.match(fault.place, /^test\/faults\.test\.js:\d+$/);
    assert.doesNotMatch(JSON.stringify(db.prepare("SELECT * FROM _faults").all()), /Anna|Ben|Post/);
  }));

test("ein Fehler beim Antworten wird gezählt, eine falsche Eingabe nicht", () =>
  withApp(
    async (app) => {
      const ask = visitor(app);
      assert.equal((await ask("POST", "/api/register", { email: "a@b.de", password: "langes passwort" })).status, 201);
      assert.equal((await ask("POST", "/api/entries", { title: "" })).status, 400);
      // Eine fehlende Tabelle steht für jeden Fehler, mit dem niemand gerechnet hat.
      const db = openDatabase(app.dataDir, fileURLToPath(new URL("../migrations", import.meta.url)));
      db.exec("DROP TABLE entries");
      db.close();
      assert.equal((await ask("GET", "/api/entries")).status, 500);
      const { body } = await ask("GET", "/api/faults", null, { authorization: `Bearer ${KEY}` });
      assert.equal(body.faults.length, 1);
      assert.equal(body.faults[0].route, "GET /api/entries");
      assert.match(body.faults[0].place, /^server\/entries\.js:\d+$/);
    },
    { label },
  ));

test("bleibt klein und beginnt mit jeder Fassung von vorn", () =>
  withDatabase((db) => {
    const faults = createFaults(db, label);
    for (let n = 0; n < 60; n++) faults.note(new Error("x"), `GET /api/${n}`);
    assert.equal(faults.list(withKey).faults.length, 50);
    assert.equal(createFaults(db, label).list(withKey).faults.length, 50);
    db.exec("UPDATE _faults SET last = 1 WHERE route <> 'GET /api/59'");
    assert.equal(faults.list(withKey).faults.length, 1);
    assert.equal(createFaults(db, { ...label, version: "zwei" }).list(withKey).faults.length, 0);
    createFaults(db, null).note(new Error("x"), "GET /");
    assert.equal(db.prepare("SELECT count(*) AS n FROM _faults").get().n, 0);
    // Alles Seltsame, was jemand werfen kann.
    for (const thrown of [null, "Text", { name: 3, stack: null }]) faults.note(thrown, null);
    assert.equal(faults.list(withKey).faults.length, 1);
  }));

test("liest nur eine vollständige Angabe aus dem Paket", () =>
  withDatabase(async (_, dir) => {
    const file = path.join(dir, "devwerft.json");
    assert.equal(readLabel(file), null);
    await writeFile(file, JSON.stringify({ version: "eins", key_sha256: "kurz" }));
    assert.equal(readLabel(file), null);
    await writeFile(file, JSON.stringify({ version: "eins", key_sha256: label.key }));
    assert.deepEqual(readLabel(file), label);
  }));
