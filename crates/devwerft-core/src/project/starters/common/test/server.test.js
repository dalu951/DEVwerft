// Was für jede Adresse gilt: nur bekannte Namen, keine fremden Seiten, keine versteckten Dateien.
import assert from "node:assert/strict";
import { copyFile, mkdtemp, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { openDatabase } from "../server/db.js";
import { visitor, withApp, withHost } from "./help.js";

test("die Seite kommt mit Schutz vor fremdem Code", () =>
  withApp(async (app) => {
    const page = await visitor(app)("GET", "/");
    assert.equal(page.status, 200);
    assert.match(page.headers.get("content-security-policy"), /default-src 'self'/);
    assert.equal((await visitor(app)("GET", "/design/tokens.css")).status, 200);
  }));

test("Datenbank und Quelltext sind nicht abrufbar", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    for (const address of ["/../package.json", "/%2e%2e/package.json", "/..%2fpackage.json", "/..%5cpackage.json", "/data/app.sqlite", "/server/app.js", "/.env"]) {
      assert.equal((await ask("GET", address)).status, 404, address);
    }
    assert.equal((await ask("GET", "/%zz")).status, 400);
  }));

test("unter einem fremden Namen antwortet die App nicht", () =>
  withApp(async (app) => {
    assert.equal((await withHost(app, "/api/entries", "fremd.example")).statusCode, 421);
    assert.equal((await withHost(app, "/", "localhost.fremd.example")).statusCode, 421);
  }));

test("fremde Seiten können nichts ändern", () =>
  withApp(async (app) => {
    const ask = visitor(app);
    const entry = { title: "untergeschoben" };
    for (const headers of [{ "sec-fetch-site": "cross-site" }, { "sec-fetch-site": "same-site" }, { origin: "https://fremd.example" }, { origin: "null" }]) {
      assert.equal((await ask("POST", "/api/entries", entry, headers)).status, 403, JSON.stringify(headers));
    }
  }));

test("Umstellungen der Datenbank laufen einmal, mit Sicherung und ganz oder gar nicht", async () => {
  const dir = await mkdtemp(path.join(tmpdir(), "app-test-"));
  const data = path.join(dir, "data");
  const source = fileURLToPath(new URL("../migrations", import.meta.url));
  try {
    for (const name of await readdir(source)) await copyFile(path.join(source, name), path.join(dir, name));
    openDatabase(data, dir).close();
    openDatabase(data, dir).close();
    await assert.rejects(readdir(path.join(data, "backups")));

    await writeFile(path.join(dir, "9998_kaputt.sql"), "CREATE TABLE halb (id TEXT); KAPUTT;");
    assert.throws(() => openDatabase(data, dir));
    await writeFile(path.join(dir, "9998_kaputt.sql"), "CREATE TABLE halb (id TEXT);");
    openDatabase(data, dir).close();
    assert.ok((await readdir(path.join(data, "backups"))).length >= 1);

    await writeFile(path.join(dir, "9998_kaputt.sql"), "CREATE TABLE anders (id TEXT);");
    assert.throws(() => openDatabase(data, dir), /nachträglich geändert/);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});
