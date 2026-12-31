// Gemeinsam benutzen: Einladungen, geteilte Einträge und Links für ein neues Passwort.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { visitor, withApp } from "./help.js";

const PASSWORD = "drei blaue Fahrräder";
const form = (name, invitation) => ({ email: `${name}@example.com`, password: PASSWORD, ...(invitation ? { invitation } : {}) });

/** Legt ein Konto an und merkt sich, wer es ist. */
async function member(app, name, invitation) {
  const ask = visitor(app);
  const made = await ask("POST", "/api/register", form(name, invitation));
  assert.equal(made.status, 201, JSON.stringify(made.body));
  return Object.assign(ask, { user: made.body.user });
}

async function family(app) {
  const anna = await member(app, "anna");
  const { body: group } = await anna("POST", "/api/groups", { name: "Familie" });
  const invite = async () => (await anna("POST", `/api/groups/${group.id}/invitation`)).body.code;
  return { anna, group, invite };
}

function change(app, sql) {
  const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
  db.exec(sql);
  db.close();
}

test("zwei aus derselben Gruppe sehen die Liste, ein drittes Konto nicht", () =>
  withApp(async (app) => {
    const { anna, group, invite } = await family(app);
    const bert = await member(app, "bert", await invite());
    // Clara gehört zu einer anderen Gruppe.
    const { body: other } = await anna("POST", "/api/groups", { name: "Verein" });
    const { body: link } = await anna("POST", `/api/groups/${other.id}/invitation`);
    const clara = await member(app, "clara", link.code);

    const { body: milk } = await anna("POST", "/api/entries", { title: "Milch", group: group.id });
    await anna("POST", "/api/entries", { title: "Annas Geheimnis" });
    const place = `/api/entries/${milk.id}`;
    assert.deepEqual((await bert("GET", "/api/entries")).body, [milk]);
    assert.equal((await bert("PUT", place, { ...milk, done: true })).status, 200);
    assert.equal((await anna("GET", place)).body.done, true);

    assert.deepEqual((await clara("GET", "/api/entries")).body, []);
    assert.equal((await clara("GET", place)).status, 404);
    assert.equal((await clara("PUT", place, { title: "gekapert" })).status, 404);
    assert.equal((await clara("DELETE", place)).status, 404);
    assert.equal((await clara("POST", "/api/entries", { title: "untergeschoben", group: group.id })).status, 404);
    assert.ok(!JSON.stringify((await clara("GET", "/api/groups")).body).includes("bert@example.com"));
    for (const [method, address] of [
      ["POST", `/api/groups/${group.id}/invitation`],
      ["DELETE", `/api/groups/${group.id}/invitation`],
      ["DELETE", `/api/groups/${group.id}/members/${bert.user.id}`],
      ["DELETE", `/api/groups/${group.id}/members/${clara.user.id}`],
    ]) {
      assert.equal((await clara(method, address)).status, 404, `${method} ${address}`);
    }
  }));

test("ohne Einladung entsteht kein Konto", () =>
  withApp(async (app) => {
    const stranger = visitor(app);
    assert.equal((await stranger("GET", "/api/me")).body.open, true);
    const { invite } = await family(app);
    assert.equal((await stranger("GET", "/api/me")).body.open, false);
    // Auch nicht, ob es ein Konto schon gibt.
    for (const name of ["anna", "fremd"]) {
      assert.equal((await stranger("POST", "/api/register", form(name))).status, 403);
      assert.equal((await stranger("POST", "/api/register", form(name, "geraten"))).status, 410);
    }
    assert.equal((await stranger("POST", "/api/register", { ...form("fremd"), invitation: { a: 1 } })).status, 410);

    const code = await invite();
    assert.deepEqual((await stranger("POST", "/api/invitation", { code })).body, { group: "Familie" });
    change(app, "UPDATE invitations SET expires_at = 1");
    assert.equal((await stranger("POST", "/api/register", form("fremd", code))).status, 410);
    change(app, "UPDATE invitations SET expires_at = 9e15, uses_left = 1");
    await member(app, "bert", code);
    assert.equal((await stranger("POST", "/api/register", form("fremd", code))).status, 410);
  }));

test("von mehreren gleichzeitig wird nur einer das erste Konto", () =>
  withApp(async (app) => {
    const answers = await Promise.all(["a", "b", "c"].map((name) => visitor(app)("POST", "/api/register", form(name))));
    assert.deepEqual(answers.map((a) => a.status).sort(), [201, 403, 403]);
  }));

test("ein neuer oder zurückgezogener Link macht den alten ungültig", () =>
  withApp(async (app) => {
    const { anna, group, invite } = await family(app);
    const old = await invite();
    const fresh = await invite();
    assert.equal((await visitor(app)("POST", "/api/invitation", { code: old })).status, 410);
    assert.equal((await visitor(app)("POST", "/api/invitation", { code: fresh })).status, 200);
    await anna("DELETE", `/api/groups/${group.id}/invitation`);
    assert.equal((await visitor(app)("POST", "/api/invitation", { code: fresh })).status, 410);
  }));

test("ein vorhandenes Konto tritt bei, geht wieder und kommt mit dem alten Link nicht zurück", () =>
  withApp(async (app) => {
    const { anna, group, invite } = await family(app);
    const { body: club } = await anna("POST", "/api/groups", { name: "Verein" });
    const bert = await member(app, "bert", (await anna("POST", `/api/groups/${club.id}/invitation`)).body.code);
    const code = await invite();
    assert.deepEqual((await bert("POST", "/api/join", { code })).body, { group: group.id });
    assert.equal((await bert("POST", "/api/join", { code })).status, 200);
    await anna("POST", "/api/entries", { title: "Milch", group: group.id });
    assert.equal((await bert("GET", "/api/entries")).body.length, 1);
    // Mitglieder verwalten die Gruppe nicht.
    assert.equal((await bert("POST", `/api/groups/${group.id}/invitation`)).status, 403);
    assert.equal((await bert("DELETE", `/api/groups/${group.id}/members/${anna.user.id}`)).status, 403);

    assert.equal((await anna("DELETE", `/api/groups/${group.id}/members/${bert.user.id}`)).status, 200);
    assert.deepEqual((await bert("GET", "/api/entries")).body, []);
    assert.equal((await bert("POST", "/api/join", { code })).status, 410);
  }));

test("der eigene Bereich bleibt für einen allein", () =>
  withApp(async (app) => {
    const { anna } = await family(app);
    const own = (await anna("GET", "/api/groups")).body.find((g) => g.personal);
    assert.equal((await anna("POST", `/api/groups/${own.id}/invitation`)).status, 400);
    assert.equal((await anna("DELETE", `/api/groups/${own.id}/members/${anna.user.id}`)).status, 400);
  }));

test("was allen gehört, überlebt ein gelöschtes Konto", () =>
  withApp(async (app) => {
    const { anna, group, invite } = await family(app);
    const bert = await member(app, "bert", await invite());
    await anna("POST", "/api/entries", { title: "Milch", group: group.id });
    await anna("POST", "/api/entries", { title: "Annas Geheimnis" });
    assert.equal((await anna("DELETE", "/api/me", { password: PASSWORD })).status, 200);
    assert.deepEqual((await bert("GET", "/api/entries")).body.map((e) => e.title), ["Milch"]);
    const left = (await bert("GET", "/api/groups")).body.find((g) => g.id === group.id);
    assert.deepEqual([left.role, left.members.length], ["owner", 1]);

    await bert("DELETE", `/api/groups/${group.id}/members/${bert.user.id}`);
    assert.deepEqual((await bert("GET", "/api/entries")).body, []);
  }));

test("eine Tabelle landet nur in der eigenen Gruppe", () =>
  withApp(async (app) => {
    const { anna, group, invite } = await family(app);
    const bert = await member(app, "bert", await invite());
    // Clara gehört zu einer anderen Gruppe.
    const { body: other } = await anna("POST", "/api/groups", { name: "Verein" });
    const clara = await member(app, "clara", (await anna("POST", `/api/groups/${other.id}/invitation`)).body.code);
    const rows = [{ row: 2, entry: { title: "Milch" } }, { row: 3, entry: { title: "Brot" } }];
    const load = (who, more) => who("POST", "/api/entries/import", { rows, ...more });
    const titles = async (who) => (await who("GET", "/api/entries")).body.map(({ title }) => title);

    assert.equal((await load(visitor(app), { group: group.id })).status, 401);
    assert.equal((await load(clara, { group: group.id })).status, 404);
    assert.deepEqual(await titles(anna), []);

    assert.deepEqual((await load(bert, { group: group.id })).body, { added: 2 });
    assert.deepEqual(await titles(anna), ["Milch", "Brot"]);
    assert.deepEqual(await titles(clara), []);
    // Ohne Angabe bleibt alles privat.
    await load(clara);
    assert.deepEqual(await titles(clara), ["Milch", "Brot"]);
    assert.equal((await titles(anna)).length, 2);
  }));

test("wer die App betreibt, gibt einen Link für ein neues Passwort weiter", () =>
  withApp(async (app) => {
    const { anna, invite } = await family(app);
    const bert = await member(app, "bert", await invite());
    assert.equal(anna.user.admin, true);
    assert.equal(bert.user.admin, false);
    assert.equal((await bert("GET", "/api/accounts")).status, 403);
    assert.equal((await bert("POST", `/api/accounts/${anna.user.id}/reset`)).status, 403);
    assert.equal((await anna("GET", "/api/accounts")).body.length, 2);

    const offer = async () => (await anna("POST", `/api/accounts/${bert.user.id}/reset`)).body.code;
    const old = await offer();
    const code = await offer();
    // Bis der Link benutzt wird, ändert sich nichts.
    assert.equal((await bert("GET", "/api/entries")).status, 200);
    const phone = visitor(app);
    const password = "vier rote Boote";
    assert.equal((await phone("POST", "/api/reset", { code: old, password })).status, 410);
    assert.equal((await phone("POST", "/api/reset", { code, password: "kurz" })).status, 400);
    assert.equal((await phone("POST", "/api/reset", { code, password })).status, 200);
    assert.equal((await phone("GET", "/api/me")).body.user.email, "bert@example.com");
    assert.equal((await bert("GET", "/api/entries")).status, 401);
    assert.equal((await phone("POST", "/api/reset", { code, password })).status, 410);

    const late = await offer();
    change(app, "UPDATE password_resets SET expires_at = 1");
    assert.equal((await phone("POST", "/api/reset", { code: late, password })).status, 410);
  }));

test("Links stehen nicht im Klartext in der Datenbank", () =>
  withApp(async (app) => {
    const { anna, invite } = await family(app);
    const codes = [await invite(), (await anna("POST", `/api/accounts/${anna.user.id}/reset`)).body.code];
    const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
    const all = JSON.stringify(["invitations", "password_resets"].map((table) => db.prepare(`SELECT * FROM ${table}`).all()));
    db.close();
    for (const code of codes) assert.ok(code && !all.includes(code));
  }));

test("auf dem Server braucht auch das erste Konto einen Link", async () => {
  const publicUrl = "https://notizen.example";
  await withApp(
    async (app) => {
      const script = fileURLToPath(new URL("../server/invite.js", import.meta.url));
      const env = { ...process.env, DATA_DIR: app.dataDir, PUBLIC_URL: publicUrl };
      const { stdout } = await promisify(execFile)(process.execPath, [script], { env });
      const code = /https:\/\/notizen\.example\/#invite=([\w-]{43})\n/.exec(stdout)?.[1];
      assert.ok(code, stdout);

      // `fetch` kann keinen fremden Namen nennen, deshalb zählt hier der Kern ohne Netz.
      const { openDatabase } = await import("../server/db.js");
      const { createGroups } = await import("../server/groups.js");
      const { createAccounts } = await import("../server/accounts.js");
      const db = openDatabase(app.dataDir, fileURLToPath(new URL("../migrations", import.meta.url)));
      const accounts = createAccounts(db, createGroups(db), { publicUrl, openSignUp: false });
      const context = (body) => ({ body, headers: {}, request: { headers: {}, socket: { remoteAddress: "x" } } });
      assert.equal(accounts.me({ user: null }).open, false);
      await assert.rejects(accounts.register(context(form("fremd"))), { status: 403 });
      assert.equal((await accounts.register(context(form("anna", code)))).user.admin, true);
      await assert.rejects(accounts.register(context(form("bert", code))), { status: 410 });
      db.close();
    },
    { publicUrl },
  );
});
