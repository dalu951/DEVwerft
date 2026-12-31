import assert from "node:assert/strict";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { readConfig } from "../server/config.js";
import { visitor, withApp } from "./help.js";

test("Einträge anlegen, ändern, löschen, auch nach einem Neustart", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    const made = await ask("POST", "/api/entries", { title: " Milch ", note: "2 Liter" });
    assert.equal(made.status, 201);
    assert.deepEqual({ ...made.body, id: "" }, { id: "", title: "Milch", note: "2 Liter", done: false });
    const place = `/api/entries/${made.body.id}`;
    assert.equal((await ask("PUT", place, { ...made.body, done: true })).body.done, true);

    await app.restart();
    assert.deepEqual((await ask("GET", "/api/entries")).body, [{ ...made.body, done: true }]);
    assert.equal((await ask("DELETE", place)).status, 200);
    for (const method of ["GET", "DELETE"]) assert.equal((await ask(method, place)).status, 404);
    assert.equal((await ask("PUT", place, { title: "x" })).status, 404);
  }));

test("falsche Angaben kommen verständlich zurück", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    for (const body of [{}, { title: "  " }, { title: 5 }, { title: "x".repeat(201) }, { title: "x", done: "ja" }]) {
      const answer = await ask("POST", "/api/entries", body);
      assert.equal(answer.status, 400);
      assert.ok(answer.body.error);
    }
    assert.equal((await ask("POST", "/api/entries", { title: "x", note: "x".repeat(2_000_000) })).status, 413);
    assert.equal((await ask("POST", "/api/entries", { title: "x" }, { "content-type": "text/plain" })).status, 415);
    assert.equal((await ask("DELETE", "/api/entries")).status, 405);
    assert.deepEqual((await ask("GET", "/api/entries")).body, []);
  }));

test("eine Tabelle kommt ganz oder gar nicht, in ihrer Reihenfolge", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    const load = (entries, more) => ask("POST", "/api/entries/import", { rows: entries.map((entry, i) => ({ row: i + 2, entry })), ...more });
    const bad = [{ title: "a" }, { title: "" }, { title: "x".repeat(201) }, null];

    const checked = await load(bad, { check: true });
    assert.equal(checked.status, 200);
    assert.deepEqual(checked.body.problems.map(({ row }) => row), [3, 4, 5]);
    const refused = await load(bad);
    assert.equal(refused.status, 400);
    assert.match(refused.body.error, /^Zeile 3: Der Titel fehlt\. Es wurde nichts übernommen/);
    for (const rows of [undefined, [], "x", Array(5001).fill({ entry: { title: "x" } })]) {
      assert.equal((await ask("POST", "/api/entries/import", { rows })).status, 400);
    }
    assert.deepEqual((await load([{ title: "a" }], { check: true })).body, { problems: [] });
    assert.deepEqual((await ask("GET", "/api/entries")).body, []);

    assert.deepEqual((await load(["a", "b", "c"].map((title) => ({ title, done: title === "b" })))).body, { added: 3 });
    const { body } = await ask("GET", "/api/entries");
    assert.deepEqual(body.map(({ title, done }) => [title, done]), [["a", false], ["b", true], ["c", false]]);
  }));

test("scheitert die Datenbank mittendrin, bleibt nichts von der Tabelle", () =>
  withApp(async (app) => {
    const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
    db.exec("CREATE TRIGGER halt BEFORE INSERT ON entries WHEN NEW.title = 'c' BEGIN SELECT RAISE(ABORT, 'halt'); END");
    db.close();
    const ask = visitor(app);
    const rows = ["a", "b", "c"].map((title) => ({ entry: { title } }));
    assert.equal((await ask("POST", "/api/entries/import", { rows })).status, 500);
    assert.deepEqual((await ask("GET", "/api/entries")).body, []);
  }));

test("Sonderzeichen bleiben einfach Text", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    const title = "'); DROP TABLE entries; -- <script>";
    await ask("POST", "/api/entries", { title });
    assert.equal((await ask("GET", "/api/entries")).body[0].title, title);
  }));

test("ohne Anmeldung läuft die App nur auf diesem Rechner", () => {
  assert.equal(readConfig({}).host, "127.0.0.1");
  assert.equal(readConfig({ PORT: "0" }).port, 0);
  for (const env of [{ HOST: "0.0.0.0" }, { HOST: "::" }, { HOST: "192.168.1.5" }, { PUBLIC_URL: "https://a.example" }]) {
    assert.throws(() => readConfig(env), /keine Anmeldung/);
  }
});
