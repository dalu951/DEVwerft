import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { readConfig } from "../server/config.js";
import { visitor, withApp as start, withHost } from "./help.js";

const PASSWORD = "drei blaue Fahrräder";
// Hier geht es um Konten. Einladungen prüft groups.test.js.
const withApp = (work, config) => start(work, { openSignUp: true, ...config });

async function member(app, name) {
  const ask = visitor(app);
  const made = await ask("POST", "/api/register", { email: `${name}@example.com`, password: PASSWORD });
  assert.equal(made.status, 201);
  return ask;
}

test("zwei Nutzer sehen und ändern nur ihre eigenen Einträge", () =>
  withApp(async (app) => {
    const anna = await member(app, "anna");
    const bert = await member(app, "bert");
    const { body: secret } = await anna("POST", "/api/entries", { title: "Annas Geheimnis" });
    const place = `/api/entries/${secret.id}`;

    assert.deepEqual((await bert("GET", "/api/entries")).body, []);
    assert.equal((await bert("GET", place)).status, 404);
    assert.equal((await bert("PUT", place, { title: "gekapert" })).status, 404);
    assert.equal((await bert("DELETE", place)).status, 404);
    // Auch wer einen Besitzer mitschickt, bekommt nur eigene Einträge.
    const { group } = secret;
    assert.equal((await bert("POST", "/api/entries", { title: "Berts", group })).status, 404);
    await bert("POST", "/api/entries", { title: "Berts", user_id: "anna" });
    assert.deepEqual((await anna("GET", "/api/entries")).body, [secret]);
  }));

test("ohne Anmeldung ist alles zu, was nicht ausdrücklich offen ist", () =>
  withApp(async (app) => {
    const stranger = visitor(app);
    for (const [method, address] of [
      ["GET", "/api/entries"],
      ["GET", "/api/entries/x"],
      ["POST", "/api/entries"],
      ["PUT", "/api/entries/x"],
      ["DELETE", "/api/entries/x"],
      ["POST", "/api/password"],
      ["DELETE", "/api/me"],
      ["GET", "/api/accounts"],
      ["POST", "/api/accounts/x/reset"],
      ["POST", "/api/accounts/x/block"],
      ["POST", "/api/accounts/x/unblock"],
      ["GET", "/api/groups"],
      ["POST", "/api/groups"],
      ["POST", "/api/groups/x/invitation"],
      ["DELETE", "/api/groups/x/invitation"],
      ["PUT", "/api/groups/x/members/x"],
      ["DELETE", "/api/groups/x/members/x"],
      ["POST", "/api/join"],
    ]) {
      assert.equal((await stranger(method, address)).status, 401, `${method} ${address}`);
    }
    assert.deepEqual((await stranger("GET", "/api/me")).body, { user: null, open: true });
  }));

test("anmelden, abmelden und falsche Angaben", () =>
  withApp(async (app) => {
    const anna = await member(app, "anna");
    await anna("POST", "/api/logout");
    assert.equal((await anna("GET", "/api/entries")).status, 401);
    const login = (email, password) => anna("POST", "/api/login", { email, password });
    const wrong = await login("anna@example.com", "falsches Passwort");
    const unknown = await login("niemand@example.com", PASSWORD);
    // Ob es ein Konto gibt, verrät die Antwort nicht.
    assert.deepEqual([wrong.status, wrong.body], [unknown.status, unknown.body]);
    assert.equal((await login("ANNA@example.com ", PASSWORD)).status, 200);
    assert.equal((await anna("GET", "/api/entries")).status, 200);

    const register = (body) => visitor(app)("POST", "/api/register", body);
    assert.equal((await register({ email: "Anna@example.com", password: PASSWORD })).status, 409);
    for (const body of [{}, { email: "a@example.com" }, { email: "a@example.com", password: "zu kurz" }, { email: "keine", password: PASSWORD }, { email: ["a"], password: PASSWORD }]) {
      assert.equal((await register(body)).status, 400, JSON.stringify(body));
    }
  }));

test("Raten wird gebremst", () =>
  withApp(async (app) => {
    await member(app, "anna");
    const guess = visitor(app);
    const tries = [];
    for (let i = 0; i < 12; i += 1) {
      tries.push((await guess("POST", "/api/login", { email: "anna@example.com", password: `Versuch ${i}` })).status);
    }
    assert.equal(tries[9], 401);
    assert.equal(tries[10], 429);
  }));

test("Raten wird auch gebremst, wenn alle Versuche gleichzeitig kommen", () =>
  withApp(async (app) => {
    await member(app, "anna");
    const guess = visitor(app);
    const attempt = (_, i) => guess("POST", "/api/login", { email: "anna@example.com", password: `Versuch ${i}` });
    const answers = await Promise.all(Array.from({ length: 16 }, attempt));
    assert.equal(answers.filter((a) => a.status === 401).length, 10);
    assert.equal(answers.filter((a) => a.status === 429).length, 6);
  }));

test("neues Passwort meldet andere Geräte ab, gelöschte Konten nehmen alles mit", () =>
  withApp(async (app) => {
    const phone = await member(app, "anna");
    const laptop = visitor(app);
    await laptop("POST", "/api/login", { email: "anna@example.com", password: PASSWORD });
    await laptop("POST", "/api/entries", { title: "bleibt nicht" });
    const newPassword = "vier rote Boote";
    assert.equal((await laptop("POST", "/api/password", { password: "falsch", newPassword })).status, 403);
    assert.equal((await laptop("POST", "/api/password", { password: PASSWORD, newPassword })).status, 200);
    assert.equal((await phone("GET", "/api/entries")).status, 401);
    assert.equal((await laptop("GET", "/api/entries")).status, 200);

    assert.equal((await laptop("DELETE", "/api/me", { password: newPassword })).status, 200);
    const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
    for (const table of ["users", "sessions", "groups", "members", "entries"]) {
      assert.equal(db.prepare(`SELECT count(*) AS n FROM ${table}`).get().n, 0, table);
    }
    db.close();
  }));

test("in der Datenbank stehen weder Passwort noch Anmeldung im Klartext", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    const made = await ask("POST", "/api/register", { email: "anna@example.com", password: PASSWORD });
    const cookie = made.headers.get("set-cookie");
    assert.match(cookie, /^session=[\w-]{43}; .*HttpOnly; SameSite=Lax$/);
    const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
    const all = JSON.stringify([db.prepare("SELECT * FROM users").all(), db.prepare("SELECT * FROM sessions").all()]);
    db.close();
    assert.ok(!all.includes(PASSWORD));
    assert.ok(!all.includes(cookie.slice(8, 51)));
  }));

test("abgelaufene Anmeldungen gelten nicht mehr", () =>
  withApp(async (app) => {
    const anna = await member(app, "anna");
    const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
    db.exec("UPDATE sessions SET expires_at = 1");
    db.close();
    assert.equal((await anna("GET", "/api/entries")).status, 401);
  }));

test("ein vergessenes Passwort lässt sich am Rechner ersetzen", () =>
  withApp(async (app) => {
    const anna = await member(app, "anna");
    const script = fileURLToPath(new URL("../server/reset-password.js", import.meta.url));
    const env = { ...process.env, DATA_DIR: app.dataDir };
    const run = (email) => promisify(execFile)(process.execPath, [script, email], { env });
    const password = (await run("anna@example.com")).stdout.trim().split(": ")[1];
    assert.equal((await anna("GET", "/api/entries")).status, 401);
    assert.equal((await anna("POST", "/api/login", { email: "anna@example.com", password })).status, 200);
    await assert.rejects(run("niemand@example.com"));
  }));

test("online geht es nur mit https, und das Cookie bleibt dort", () =>
  withApp(
    async (app) => {
      assert.equal((await withHost(app, "/", "localhost")).statusCode, 421);
      const page = await withHost(app, "/api/me", "notizen.example");
      assert.equal(page.statusCode, 200);
      assert.ok(page.headers["strict-transport-security"]);
      const out = await withHost(app, "/api/entries", "notizen.example", { cookie: "session=x" });
      assert.equal(out.statusCode, 401);

      assert.equal(readConfig({}).host, "127.0.0.1");
      assert.throws(() => readConfig({ HOST: "0.0.0.0" }), /PUBLIC_URL/);
      assert.throws(() => readConfig({ HOST: "0.0.0.0", PUBLIC_URL: "http://a.example" }), /https/);
      assert.equal(readConfig({ HOST: "0.0.0.0", PUBLIC_URL: "https://a.example" }).host, "0.0.0.0");
    },
    { publicUrl: "https://notizen.example" },
  ));

test("fremde Absender sperren ein Konto nicht für andere aus", () =>
  withApp(
    async (app) => {
      const http = await import("node:http");
      const post = (route, forwarded, body) =>
        new Promise((resolve, reject) => {
          const payload = JSON.stringify(body);
          const { hostname, port } = new URL(app.url);
          const req = http.request(
            {
              hostname,
              port,
              path: route,
              method: "POST",
              headers: {
                host: "notizen.example",
                "content-type": "application/json",
                "content-length": Buffer.byteLength(payload),
                "x-forwarded-for": forwarded,
              },
            },
            (res) => {
              res.resume();
              res.on("end", () => resolve(res.statusCode));
            },
          );
          req.on("error", reject);
          req.end(payload);
        });
      assert.equal(await post("/api/register", "203.0.113.5", { email: "anna@example.com", password: PASSWORD }), 201);
      for (let i = 0; i < 12; i += 1) {
        const status = await post("/api/login", "198.51.100.10", { email: "anna@example.com", password: `Falsch ${i}` });
        assert.equal(status, i < 10 ? 401 : 429);
      }
      const real = await post("/api/login", "203.0.113.5", { email: "anna@example.com", password: PASSWORD });
      assert.equal(real, 200);
    },
    { publicUrl: "https://notizen.example" },
  ));

test("abgelaufene Sitzung darf Passwortwechsel nicht abschließen", () =>
  withApp(async (app) => {
    const anna = await member(app, "anna");
    const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
    db.exec("DELETE FROM sessions");
    db.close();
    const res = await anna("POST", "/api/password", { password: PASSWORD, newPassword: "neues langes Passwort" });
    assert.equal(res.status, 401);
  }));
