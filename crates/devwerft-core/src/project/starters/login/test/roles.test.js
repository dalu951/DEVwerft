// Rechte in Gruppen und gesperrte Konten: jede Rolle gegen jede Adresse.
import assert from "node:assert/strict";
import { cp, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { openDatabase } from "../server/db.js";
import { visitor, withApp } from "./help.js";

const PASSWORD = "drei blaue Fahrräder";
const mail = (name) => `${name}@example.com`;

async function member(app, name, invitation) {
  const ask = visitor(app);
  const made = await ask("POST", "/api/register", { email: mail(name), password: PASSWORD, ...(invitation ? { invitation } : {}) });
  assert.equal(made.status, 201, JSON.stringify(made.body));
  return Object.assign(ask, { user: made.body.user });
}

const signIn = (ask, name) => ask("POST", "/api/login", { email: mail(name), password: PASSWORD });

/** Trainerin Anna verwaltet, Bert trägt ein, Clara liest mit. */
async function team(app) {
  const owner = await member(app, "anna");
  const { body: group } = await owner("POST", "/api/groups", { name: "Turnen" });
  const invite = async (role) => (await owner("POST", `/api/groups/${group.id}/invitation`, { role })).body.code;
  const writer = await member(app, "bert", await invite("member"));
  const reader = await member(app, "clara", await invite("reader"));
  const add = async (title, who = owner) => (await who("POST", "/api/entries", { title, group: group.id })).body;
  const place = (who) => `/api/groups/${group.id}/members/${who.user.id}`;
  const roles = async (who = owner) => {
    const found = (await who("GET", "/api/groups")).body.find((g) => g.id === group.id);
    return Object.fromEntries(found.members.map((m) => [m.email.split("@")[0], m.role]));
  };
  return { owner, writer, reader, group, invite, add, place, roles };
}

test("jede Rolle darf genau das, was sie soll", () =>
  withApp(async (app) => {
    const { owner, writer, reader, group, add, place, roles } = await team(app);
    const extra = await member(app, "dora", (await owner("POST", `/api/groups/${group.id}/invitation`)).body.code);
    const entry = { title: "Dienstag 17 Uhr", group: group.id };
    const link = `/api/groups/${group.id}/invitation`;
    const table = { group: group.id, rows: [{ row: 2, entry: { title: "Matte" } }] };
    const reminded = async (id) => {
      const at = `/api/entries/${id}/reminder`;
      await owner("PUT", at, { at: Date.now() + 3_600_000 });
      return at;
    };
    // Adresse, dazu was Lesende, Eintragende und Verwaltende zu hören bekommen.
    const matrix = [
      ["GET", async () => `/api/entries/${(await add("a")).id}`, null, [200, 200, 200]],
      ["POST", async () => "/api/entries", entry, [403, 201, 201]],
      ["PUT", async () => `/api/entries/${(await add("b")).id}`, entry, [403, 200, 200]],
      ["DELETE", async () => `/api/entries/${(await add("c")).id}`, null, [403, 200, 200]],
      ["POST", async () => "/api/entries/import", table, [403, 200, 200]],
      ["PUT", async () => `/api/entries/${(await add("d")).id}/reminder`, { at: Date.now() + 3_600_000 }, [403, 200, 200]],
      ["DELETE", async () => reminded((await add("e")).id), null, [403, 200, 200]],
      ["POST", async () => link, { role: "member" }, [403, 403, 200]],
      ["DELETE", async () => link, null, [403, 403, 200]],
      ["PUT", async () => place(extra), { role: "reader" }, [403, 403, 200]],
      ["DELETE", async () => place(extra), null, [403, 403, 200]],
    ];
    for (const [method, address, body, expected] of matrix) {
      for (const [i, who] of [reader, writer, owner].entries()) {
        const at = await address();
        const before = (await owner("GET", "/api/entries")).body;
        const answer = await who(method, at, body);
        assert.equal(answer.status, expected[i], `${method} ${at} ${["reader", "member", "owner"][i]}`);
        if (answer.status === 403) assert.deepEqual((await owner("GET", "/api/entries")).body, before);
      }
    }
    // Niemand befördert sich selbst.
    for (const who of [reader, writer]) assert.equal((await who("PUT", place(who), { role: "owner" })).status, 403);
    assert.deepEqual(await roles(), { anna: "owner", bert: "member", clara: "reader" });
    // Im eigenen Bereich darf auch Clara alles.
    assert.equal((await reader("POST", "/api/entries", { title: "Für mich" })).status, 201);
  }));

test("Rechte gelten sofort, und ein Link gibt niemandem mehr davon", () =>
  withApp(async (app) => {
    const { owner, writer, reader, group, invite, add, place, roles } = await team(app);
    const { id } = await add("Termin");
    await owner("PUT", place(writer), { role: "reader" });
    assert.equal((await writer("DELETE", `/api/entries/${id}`)).status, 403);
    await reader("POST", "/api/join", { code: await invite("member") });
    assert.equal((await roles()).clara, "reader");
    await owner("PUT", place(reader), { role: "member" });
    assert.equal((await reader("DELETE", `/api/entries/${id}`)).status, 200);

    assert.equal((await owner("PUT", place(reader), { role: "chef" })).status, 400);
    assert.equal((await owner("POST", `/api/groups/${group.id}/invitation`, { role: "owner" })).status, 400);
    assert.equal((await owner("PUT", `/api/groups/${group.id}/members/x`, { role: "reader" })).status, 404);
    const own = (await owner("GET", "/api/groups")).body.find((g) => g.personal);
    assert.equal((await owner("PUT", `/api/groups/${own.id}/members/${owner.user.id}`, { role: "reader" })).status, 400);
  }));

test("mindestens eine Person verwaltet die Gruppe", () =>
  withApp(async (app) => {
    const { owner, writer, reader, place, roles } = await team(app);
    assert.equal((await owner("PUT", place(owner), { role: "reader" })).status, 409);
    await owner("PUT", place(writer), { role: "owner" });
    assert.equal((await owner("PUT", place(owner), { role: "reader" })).status, 200);
    assert.deepEqual(await roles(), { anna: "reader", bert: "owner", clara: "reader" });
    // Geht die letzte Person mit Verwaltung, übernimmt lieber jemand, der eintragen darf.
    await writer("PUT", place(reader), { role: "member" });
    await writer("DELETE", place(writer));
    assert.deepEqual(await roles(), { anna: "reader", clara: "owner" });
  }));

test("ein gesperrtes Konto ist sofort überall abgemeldet und kommt nicht mehr hinein", () =>
  withApp(async (app) => {
    const { owner, writer, invite, add } = await team(app);
    await add("Von Bert", writer);
    const block = (id) => owner("POST", `/api/accounts/${id}/block`);
    const phone = visitor(app);
    await signIn(phone, "bert");
    const invitation = await invite("member");
    const reset = (await owner("POST", `/api/accounts/${writer.user.id}/reset`)).body.code;

    assert.equal((await writer("POST", `/api/accounts/${owner.user.id}/block`)).status, 403);
    assert.equal((await writer("POST", `/api/accounts/${writer.user.id}/unblock`)).status, 403);
    assert.equal((await block(owner.user.id)).status, 409);
    assert.equal((await block("x")).status, 404);
    assert.equal((await block(writer.user.id)).status, 200);

    for (const who of [writer, phone]) assert.equal((await who("GET", "/api/entries")).status, 401);
    assert.equal((await signIn(phone, "bert")).status, 403);
    // Ob ein Konto gesperrt ist, erfährt nur, wer das Passwort kennt.
    assert.equal((await phone("POST", "/api/login", { email: mail("bert"), password: "geraten geraten" })).status, 401);
    assert.equal((await phone("POST", "/api/reset", { code: reset, password: PASSWORD })).status, 410);
    assert.equal((await owner("POST", `/api/accounts/${writer.user.id}/reset`)).status, 409);
    // Den Link in die Gruppe kennt Bert vielleicht noch.
    assert.equal((await phone("POST", "/api/invitation", { code: invitation })).status, 410);
    const listed = (await owner("GET", "/api/accounts")).body;
    assert.deepEqual(listed.map(({ email, blocked }) => [email, blocked]), [[mail("anna"), false], [mail("bert"), true], [mail("clara"), false]]);
    assert.equal((await owner("GET", "/api/entries")).body.length, 1);

    assert.equal((await owner("POST", `/api/accounts/${writer.user.id}/unblock`)).status, 200);
    assert.equal((await writer("GET", "/api/entries")).status, 401);
    assert.equal((await signIn(writer, "bert")).status, 200);
    assert.equal((await writer("GET", "/api/entries")).body.length, 1);
  }));

test("eine laufende Anfrage endet mit der Sperre", () =>
  withApp(async (app) => {
    const { owner, writer, group } = await team(app);
    // Passwort ändern dauert, weil es geprüft wird. Inzwischen kommt die Sperre.
    const change = writer("POST", "/api/password", { password: PASSWORD, newPassword: "vier rote Boote" });
    const login = signIn(visitor(app), "bert");
    await owner("POST", `/api/accounts/${writer.user.id}/block`);
    await Promise.all([change, login]);
    await owner("POST", `/api/accounts/${writer.user.id}/unblock`);
    assert.equal((await writer("GET", "/api/entries")).status, 401);

    // Der Anfang kam vor der Sperre an, der Rest danach.
    await signIn(writer, "anna");
    const late = await slowly(app, writer, { title: "zu spät", group: group.id }, () => removeSessions(app));
    assert.equal(late, 401);
  }));

function removeSessions(app) {
  const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
  db.exec("PRAGMA busy_timeout = 5000; UPDATE users SET blocked = 1");
  db.close();
}

/** Schickt einen Eintrag in zwei Teilen und tut dazwischen etwas. */
async function slowly(app, ask, body, between) {
  const text = new TextEncoder().encode(JSON.stringify(body));
  const stream = new ReadableStream({
    async start(controller) {
      controller.enqueue(text.slice(0, 5));
      await new Promise((resolve) => setTimeout(resolve, 200));
      await between();
      controller.enqueue(text.slice(5));
      controller.close();
    },
  });
  const headers = { "content-type": "application/json", cookie: ask.cookie() };
  return (await fetch(`${app.url}/api/entries`, { method: "POST", headers, body: stream, duplex: "half" })).status;
}

test("die Verwaltung geht über, wenn die einzige verwaltende Person gesperrt wird", () =>
  withApp(async (app) => {
    const { owner, writer, group, place, roles } = await team(app);
    await owner("PUT", place(writer), { role: "owner" });
    await owner("PUT", place(owner), { role: "reader" });
    await owner("POST", `/api/accounts/${writer.user.id}/block`);
    // Clara und Anna lesen beide nur, Anna ist länger dabei.
    assert.deepEqual(await roles(), { anna: "owner", bert: "owner", clara: "reader" });
    // Eine gesperrte Person zählt nicht als Verwaltung.
    assert.equal((await owner("PUT", place(owner), { role: "reader" })).status, 409);
    await owner("DELETE", `/api/groups/${group.id}/members/${writer.user.id}`);
    assert.deepEqual(await roles(), { anna: "owner", clara: "reader" });
  }));

test("wer sein Konto löscht, nimmt auf Wunsch auch Eingetragenes aus Gruppen mit", () =>
  withApp(async (app) => {
    const { owner, writer, reader, group, add, place } = await team(app);
    await owner("PUT", place(reader), { role: "member" });
    await add("Von Anna");
    await add("Von Bert", writer);
    await writer("POST", "/api/entries/import", { group: group.id, rows: [{ row: 2, entry: { title: "Berts Tabelle" } }] });
    await add("Von Clara", reader);
    const titles = async () => (await owner("GET", "/api/entries")).body.map((e) => e.title).sort();

    assert.equal((await reader("DELETE", "/api/me", { password: PASSWORD })).status, 200);
    assert.deepEqual(await titles(), ["Berts Tabelle", "Von Anna", "Von Bert", "Von Clara"]);
    assert.equal((await writer("DELETE", "/api/me", { password: "falsch falsch", entries: true })).status, 403);
    assert.equal((await writer("DELETE", "/api/me", { password: PASSWORD, entries: true })).status, 200);
    assert.deepEqual(await titles(), ["Von Anna", "Von Clara"]);
  }));

test("eine Datenbank von vor den Rollen behält alles", async () => {
  const folder = await mkdtemp(path.join(tmpdir(), "app-roles-"));
  try {
    const migrations = fileURLToPath(new URL("../migrations", import.meta.url));
    const old = path.join(folder, "alt");
    await cp(migrations, old, { recursive: true, filter: (file) => !/000[4-9]_/.test(file) });
    const before = openDatabase(folder, old);
    before.exec(`INSERT INTO users VALUES ('a', 'a@example.com', 'x', 1, 't'), ('b', 'b@example.com', 'x', 0, 't');
      INSERT INTO groups VALUES ('g', 'Familie', 0, 't');
      INSERT INTO members VALUES ('g', 'a', 'owner', 't'), ('g', 'b', 'member', 't');
      INSERT INTO invitations VALUES ('h', 'g', 20, 1);
      INSERT INTO entries VALUES ('e', 'g', 'Milch', '', 0, 't')`);
    before.close();

    const db = openDatabase(folder, migrations);
    const all = (sql) => db.prepare(sql).all().map((row) => ({ ...row }));
    assert.deepEqual(all("SELECT user_id, role FROM members ORDER BY user_id"), [{ user_id: "a", role: "owner" }, { user_id: "b", role: "member" }]);
    assert.deepEqual(all("SELECT role FROM invitations"), [{ role: "member" }]);
    assert.deepEqual(all("SELECT DISTINCT blocked FROM users"), [{ blocked: 0 }]);
    assert.deepEqual(all("SELECT title, created_by FROM entries"), [{ title: "Milch", created_by: null }]);
    assert.deepEqual(all("PRAGMA foreign_key_check"), []);
    db.close();
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
});
