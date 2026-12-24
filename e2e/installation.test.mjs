// Installiert ein fertiges Paket für Windows, öffnet die App daraus und entfernt sie wieder
// (ADR-0106). Verändert den Rechner, auf dem es läuft, deshalb nur mit genanntem Paket:
//
//   DEVWERFT_SETUP=target/debug/bundle/nsis/Devwerft_0.1.2_x64-setup.exe npm run e2e:installation
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { App, machine } from "./app.mjs";

const setup = resolve(process.env.DEVWERFT_SETUP ?? "");
const { version } = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"));

/** Startet ein Programm und wartet auf sein Ende. `raw` lässt Anführungszeichen, wie sie sind. */
function run(program, args, env, raw = false) {
  const { status, error, stdout, stderr } = spawnSync(program, args, {
    env,
    encoding: "utf8",
    timeout: 300_000,
    windowsVerbatimArguments: raw,
  });
  if (error) throw error;
  return { status, text: `${stdout}${stderr}` };
}

/** Einträge unter „Installierte Apps“, die DEVwerft heißen. */
function listed(env) {
  const script = `[Console]::OutputEncoding = [Text.Encoding]::UTF8
    $keys = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*', 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*'
    ConvertTo-Json -Compress @(Get-ItemProperty $keys -ErrorAction SilentlyContinue | Where-Object DisplayName -eq 'Devwerft' |
      Select-Object DisplayVersion, InstallLocation, UninstallString)`;
  const { status, text } = run("pwsh", ["-NoProfile", "-Command", script], env);
  assert.equal(status, 0, text);
  return JSON.parse(text);
}

test("Installieren, öffnen, entfernen", { timeout: 900_000 }, async () => {
  assert.ok(process.env.DEVWERFT_SETUP && existsSync(setup), "DEVWERFT_SETUP muss auf ein Paket zeigen");
  const msi = setup.toLowerCase().endsWith(".msi");
  const place = machine({ Liste: { "liste.txt": "eins\n" } });
  const { env } = place;
  let app;
  try {
    assert.deepEqual(listed(env), [], "DEVwerft ist hier schon installiert");
    const installed = msi ? run("msiexec", [`/i "${setup}" /qn /norestart`], env, true) : run(setup, ["/S"], env);
    assert.equal(installed.status, 0, `Installation endete mit ${installed.status}: ${installed.text}`);

    const [entry, ...others] = listed(env);
    assert.ok(entry, "DEVwerft fehlt unter „Installierte Apps“");
    assert.deepEqual(others, []);
    assert.equal(entry.DisplayVersion, version);
    const folder = msi ? join(env.ProgramFiles, "Devwerft") : entry.InstallLocation.replaceAll('"', "");
    const program = join(folder, "devwerft.exe");

    app = await App.start(place, { program });
    await app.use("Dateien");
    await app.sees("liste.txt");
    await app.close();
    app = undefined;

    const kept = join(env.APPDATA, "dev.devwerft.app", "projects.json");
    const code = /\{[^}]+\}/.exec(entry.UninstallString)?.[0];
    const removed = msi
      ? run("msiexec", ["/x", code, "/qn", "/norestart"], env)
      : run(entry.UninstallString.replaceAll('"', ""), ["/S"], env);
    assert.equal(removed.status, 0, `Entfernen endete mit ${removed.status}: ${removed.text}`);
    // Das Programm zum Entfernen arbeitet als Kopie weiter und meldet sich vorher zurück.
    await new App().until("das Ende der App auf dem Rechner", () => !existsSync(program) && listed(env).length === 0);
    assert.ok(existsSync(kept), "Beim Entfernen gingen die Daten des Nutzers verloren");
  } catch (err) {
    await app?.keepEvidence("Installation");
    throw err;
  } finally {
    await app?.close();
    place.remove();
  }
});
