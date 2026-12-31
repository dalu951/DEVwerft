// „Etwas stimmt nicht“: begrenzt, ohne Namen und nur für DEVwerft abzuholen.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { openDatabase } from "../server/db.js";
import { createReports } from "../server/reports.js";
import { visitor, withApp } from "./help.js";

const KEY = "geheim";
const PASSWORD = "langes passwort";
const label = { version: "eins", key: createHash("sha256").update(KEY).digest("hex") };
const withKey = { authorization: `Bearer ${KEY}` };

/** Anna betreibt die App, mit offener Anmeldung kommen andere dazu. */
async function join(app, name) {
  const ask = visitor(app);
  const { status, body } = await ask("POST", "/api/register", { email: `${name}@example.com`, password: PASSWORD });
  assert.equal(status, 201);
  return Object.assign(ask, { id: body.user.id });
}
const collect = async (app) => (await visitor(app)("GET", "/api/reports", null, withKey)).body.reports;

test("eine Meldung kommt ohne Konto bei DEVwerft an", () =>
  withApp(
    async (app) => {
      const anna = await join(app, "anna");
      assert.deepEqual((await anna("GET", "/api/reports/open")).body, { open: true });
      assert.equal((await anna("POST", "/api/reports", { text: " Speichern geht nicht ", page: "/" })).status, 201);
      const [report, ...more] = await collect(app);
      assert.equal(more.length, 0);
      assert.deepEqual(Object.keys(report).sort(), ["at", "id", "page", "text"]);
      assert.deepEqual([report.text, report.page], ["Speichern geht nicht", "/"]);
      assert.doesNotMatch(JSON.stringify(report), new RegExp(`anna|${anna.id}`));
    },
    { label },
  ));

test("melden darf nur, wer angemeldet ist, und lesen nur DEVwerft", () =>
  withApp(
    async (app) => {
      const anna = await join(app, "anna");
      assert.equal((await visitor(app)("POST", "/api/reports", { text: "Hallo" })).status, 401);
      assert.equal((await anna("GET", "/api/reports")).status, 404);
      assert.equal((await anna("GET", "/api/reports", null, { authorization: "Bearer falsch" })).status, 404);
    },
    { label },
  ));

test("Länge, Menge und Seite sind begrenzt", () =>
  withApp(
    async (app) => {
      const anna = await join(app, "anna");
      const bert = await join(app, "bert");
      const send = (ask, text, page) => ask("POST", "/api/reports", { text, page });
      assert.equal((await send(anna, "x".repeat(1001))).status, 400);
      assert.equal((await send(anna, "  ")).status, 400);
      for (const page of ["/liste#/offen", "/?code=geheim", "https://example.com", 3, undefined]) {
        assert.equal((await send(anna, "Hier fehlt etwas", page)).status, 201);
      }
      assert.equal((await send(anna, "Noch etwas")).status, 429);
      assert.equal((await send(bert, "Bei mir auch")).status, 201);
      assert.deepEqual((await collect(app)).map((r) => r.page).filter(Boolean), ["/liste#/offen"]);
    },
    { label, openSignUp: true },
  ));

test("die Liste bleibt klein und vergisst Altes", () =>
  withApp(
    async (app) => {
      const anna = await join(app, "anna");
      const db = openDatabase(app.dataDir, fileURLToPath(new URL("../migrations", import.meta.url)));
      const now = Math.floor(Date.now() / 1000);
      const add = db.prepare("INSERT INTO _reports VALUES (?, ?, 'Alt', NULL, ?)");
      for (let n = 0; n < 120; n++) add.run(`id-${n}`, anna.id, now - 2 * 24 * 60 * 60 - n);
      add.run("uralt", anna.id, now - 31 * 24 * 60 * 60);
      createReports(db, label).add({ body: { text: "Neu" }, user: { id: anna.id } });
      db.close();
      const list = await collect(app);
      assert.equal(list.length, 100);
      assert.equal(list[0].text, "Neu");
      assert.ok(!list.some((report) => report.id === "uralt"));
    },
    { label },
  ));

test("Meldungen gesperrter und gelöschter Konten gehen nicht hinaus", () =>
  withApp(
    async (app) => {
      const anna = await join(app, "anna");
      const bert = await join(app, "bert");
      await bert("POST", "/api/reports", { text: "Unfug" });
      assert.equal((await anna("POST", `/api/accounts/${bert.id}/block`)).status, 200);
      assert.deepEqual(await collect(app), []);
      await anna("POST", `/api/accounts/${bert.id}/unblock`);
      assert.equal((await collect(app)).length, 1);
      await bert("POST", "/api/login", { email: "bert@example.com", password: PASSWORD });
      assert.equal((await bert("DELETE", "/api/me", { password: PASSWORD })).status, 200);
      assert.deepEqual(await collect(app), []);
    },
    { label, openSignUp: true },
  ));

test("ohne DEVwerft liest niemand mit, deshalb gibt es den Knopf nicht", () =>
  withApp(
    async (app) => {
      const anna = await join(app, "anna");
      assert.deepEqual((await anna("GET", "/api/reports/open")).body, { open: false });
      assert.equal((await anna("POST", "/api/reports", { text: "Hallo" })).status, 404);
      assert.equal((await visitor(app)("GET", "/api/reports", null, withKey)).status, 404);
    },
    { label: null },
  ));
