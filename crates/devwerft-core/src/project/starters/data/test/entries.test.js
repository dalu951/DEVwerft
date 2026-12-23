import assert from "node:assert/strict";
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
