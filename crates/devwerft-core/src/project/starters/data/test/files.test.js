import assert from "node:assert/strict";
import { rm } from "node:fs/promises";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { GPS, jpeg, segment, stored, upload } from "./files.js";
import { visitor, withApp } from "./help.js";

async function entry(ask) {
  return (await ask("POST", "/api/entries", { title: "Monstera" })).body.id;
}

test("ein Foto anhängen, ansehen und entfernen, auch nach einem Neustart", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    const id = await entry(ask);
    const made = await upload(app, ask, id, "Blatt (neu)'s.jpeg", jpeg(segment(0xe1, GPS)));
    assert.equal(made.status, 201);
    assert.deepEqual({ ...made.body, id: "" }, { id: "", entry: id, name: "Blatt (neu)'s.jpg", photo: true, bytes: jpeg().length });
    await app.restart();
    assert.deepEqual((await ask("GET", "/api/files")).body, [made.body]);

    const place = `/api/files/${made.body.id}`;
    const response = await fetch(app.url + place);
    assert.deepEqual(Buffer.from(await response.arrayBuffer()), jpeg());
    const header = (name) => response.headers.get(name);
    assert.equal(header("content-type"), "image/jpeg");
    assert.equal(header("x-content-type-options"), "nosniff");
    assert.equal(header("cross-origin-resource-policy"), "same-origin");
    assert.match(header("content-security-policy"), /default-src 'none'; sandbox/);
    assert.equal(header("content-disposition"), "inline; filename*=UTF-8''Blatt%20%28neu%29%27s.jpg");
    assert.equal((await ask("GET", place, null, { "if-none-match": header("etag") })).status, 304);

    assert.equal((await ask("DELETE", place)).status, 200);
    assert.deepEqual(await stored(app), []);
    for (const method of ["GET", "DELETE"]) assert.equal((await ask(method, place)).status, 404);
  }));

test("alles außer Fotos wird gespeichert, nie geöffnet", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    const id = await entry(ask);
    const page = Buffer.from("<script>alert(1)</script>");
    assert.equal((await upload(app, ask, id, "foto.jpg", page)).status, 415);
    assert.equal((await upload(app, ask, id, "seite.html", page)).status, 415);
    for (const [name, content] of [["seite.txt", page], ["beleg.pdf", Buffer.concat([Buffer.from("%PDF-"), page])]]) {
      const { body } = await upload(app, ask, id, name, content);
      const { headers } = await ask("GET", `/api/files/${body.id}`);
      assert.equal(headers.get("content-type"), "application/octet-stream");
      assert.match(headers.get("content-disposition"), /^attachment;/);
    }
  }));

test("Grenzen und falsche Anfragen", () =>
  withApp(
    async (app) => {
      const ask = visitor(app);
      const id = await entry(ask);
      const text = Buffer.alloc(600_000, "a");
      assert.equal((await upload(app, ask, "fremd", "a.txt", text)).status, 404);
      assert.equal((await upload(app, ask, id, "a.txt", text, "text/plain")).status, 415);
      assert.equal((await upload(app, ask, id, "a.txt", Buffer.alloc(10 * 1024 * 1024 + 1, "a"))).status, 413);
      assert.equal((await upload(app, ask, id, "a.txt", text)).status, 201);
      const full = await upload(app, ask, id, "b.txt", text);
      assert.equal(full.status, 507);
      assert.match(full.body.error, /Platz für Dateien ist voll/);
      for (let i = 1; i < 20; i++) assert.equal((await upload(app, ask, id, `${i}.txt`, Buffer.from("a"))).status, 201);
      assert.equal((await upload(app, ask, id, "zu viel.txt", Buffer.from("a"))).status, 409);
      // Was abgelehnt wurde, hinterlässt nichts.
      assert.equal((await stored(app)).length, 20);
      assert.equal((await ask("GET", "/api/files")).body.length, 20);
      // Adressen treffen nur Kennungen, nie Pfade.
      for (const place of ["..%2fapp.sqlite", "%2e%2e%2fapp.sqlite", "x"]) assert.equal((await ask("GET", `/api/files/${place}`)).status, 404);
    },
    { filesLimit: 1 },
  ));

test("mit dem Eintrag verschwinden seine Dateien, auch wenn ihn jemand anders löscht", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    const [first, second, third] = [await entry(ask), await entry(ask), await entry(ask)];
    for (const id of [first, second, third]) await upload(app, ask, id, "a.txt", Buffer.from("a"));
    await ask("DELETE", `/api/entries/${first}`);
    assert.equal((await stored(app)).length, 2);

    // So löscht DEVwerft einen Eintrag. Beim nächsten Start räumt das Produkt auf.
    const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
    db.prepare("DELETE FROM entries WHERE id = ?").run(second);
    db.close();
    await app.restart();
    const left = (await ask("GET", "/api/files")).body;
    assert.deepEqual(await stored(app), left.map(({ id }) => id));

    // Fehlt der Inhalt, etwa nach einer halben Kopie, sagt die App das.
    await rm(path.join(app.dataDir, "files"), { recursive: true });
    assert.equal((await ask("GET", `/api/files/${left[0].id}`)).status, 404);
    assert.equal((await ask("DELETE", `/api/files/${left[0].id}`)).status, 200);
  }));
