// Fotos und Dateien: Nur wer den Eintrag sieht, kommt an sie heran, auch nicht über eine erratene Adresse.
import assert from "node:assert/strict";
import test from "node:test";
import { jpeg, stored, upload } from "./files.js";
import { visitor, withApp } from "./help.js";

const PASSWORD = "drei blaue Fahrräder";

async function member(app, name, invitation) {
  const ask = visitor(app);
  const made = await ask("POST", "/api/register", { email: `${name}@example.com`, password: PASSWORD, ...(invitation ? { invitation } : {}) });
  assert.equal(made.status, 201, JSON.stringify(made.body));
  return Object.assign(ask, { user: made.body.user });
}

/** Anna verwaltet, Bert trägt ein, Clara liest mit, Dora ist nicht dabei. */
async function team(app) {
  const owner = await member(app, "anna");
  const { body: group } = await owner("POST", "/api/groups", { name: "Garten" });
  const invite = async (role) => (await owner("POST", `/api/groups/${group.id}/invitation`, { role })).body.code;
  const writer = await member(app, "bert", await invite("member"));
  const reader = await member(app, "clara", await invite("reader"));
  const stranger = await member(app, "dora");
  const { body: entry } = await owner("POST", "/api/entries", { title: "Tomaten", group: group.id });
  return { owner, writer, reader, stranger, group, entry: entry.id };
}

const open = { openSignUp: true };

test("jede Rolle darf genau das, was sie beim Eintrag darf", () =>
  withApp(async (app) => {
    const { owner, writer, reader, stranger, entry } = await team(app);
    const nobody = visitor(app);
    const { body: file } = await upload(app, owner, entry, "beet.jpg", jpeg());
    const place = `/api/files/${file.id}`;
    for (const [who, read, write] of [[nobody, 401, 401], [stranger, 404, 404], [reader, 200, 403], [writer, 200, 201]]) {
      assert.equal((await who("GET", place)).status, read);
      assert.equal((await upload(app, who, entry, "a.txt", Buffer.from("a"))).status, write);
      if (write !== 201) assert.equal((await who("DELETE", place)).status, write);
    }
    assert.deepEqual((await stranger("GET", "/api/files")).body, []);
    assert.equal((await reader("GET", "/api/files")).body.length, 2);
    // Auch mit der Kennung aus einem früheren Besuch gibt es nichts mehr.
    assert.equal((await stranger("GET", place, null, { "if-none-match": `"${file.id}"` })).status, 404);
    assert.equal((await writer("DELETE", place)).status, 200);
    assert.equal((await stored(app)).length, 1);
  }, open));

test("wer die Gruppe verlässt oder abgemeldet ist, sieht die Fotos nicht mehr", () =>
  withApp(async (app) => {
    const { owner, writer, reader, group, entry } = await team(app);
    const place = `/api/files/${(await upload(app, owner, entry, "beet.jpg", jpeg())).body.id}`;
    await owner("DELETE", `/api/groups/${group.id}/members/${writer.user.id}`);
    assert.equal((await writer("GET", place)).status, 404);
    await reader("POST", "/api/logout");
    assert.equal((await reader("GET", place)).status, 401);
  }, open));

test("gelöschte Konten und Gruppen lassen keine Datei zurück", () =>
  withApp(async (app) => {
    const { owner, writer, reader, group, entry } = await team(app);
    const { body: own } = await writer("POST", "/api/entries", { title: "Nur für Bert" });
    await upload(app, writer, own.id, "privat.jpg", jpeg());
    const { body: shared } = await upload(app, writer, entry, "von Bert.jpg", jpeg());
    const { body: kept } = await upload(app, owner, entry, "von Anna.jpg", jpeg());
    assert.deepEqual((await stored(app)).length, 3);
    await writer("DELETE", "/api/me", { password: PASSWORD, entries: true });
    assert.deepEqual(await stored(app), [kept.id]);
    assert.equal((await owner("GET", `/api/files/${shared.id}`)).status, 404);
    // Ohne den Wunsch bleibt in der Gruppe, was dort hängt, bis die Gruppe verschwindet.
    await owner("DELETE", "/api/me", { password: PASSWORD });
    assert.equal((await reader("GET", `/api/files/${kept.id}`)).status, 200);
    await reader("DELETE", `/api/groups/${group.id}/members/${reader.user.id}`);
    assert.deepEqual(await stored(app), []);
  }, open));

test("ein Konto allein füllt nicht den ganzen Platz", () =>
  withApp(
    async (app) => {
      const { owner, writer, entry } = await team(app);
      const text = Buffer.alloc(400_000, "a");
      assert.equal((await upload(app, writer, entry, "a.txt", text)).status, 201);
      const full = await upload(app, writer, entry, "b.txt", text);
      assert.equal(full.status, 507);
      assert.match(full.body.error, /^Dein Platz/);
      assert.equal((await upload(app, owner, entry, "c.txt", text)).status, 201);
      assert.equal((await stored(app)).length, 2);
    },
    { ...open, filesLimit: 1 },
  ));
