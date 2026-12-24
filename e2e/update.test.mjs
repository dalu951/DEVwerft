// Die veröffentlichte Fassung aktualisiert sich selbst auf die neue (ADR-0105): suchen, laden,
// Signatur prüfen, einspielen, neu starten. Danach müssen alle Daten da sein. Braucht fertig
// signierte Pakete, deshalb läuft es im Release-Workflow:
//
//   DEVWERFT_PAKETE=pakete npm run e2e:update
//
// `DEVWERFT_PAKETE` enthält die Pakete und ihre latest.json. Unter Windows wird installiert,
// deshalb dort nur auf einem Wegwerf-Rechner. Ohne FUSE hilft APPIMAGE_EXTRACT_AND_RUN=1.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { VERSIONS, invoke, unpack } from "./altdaten/ordner.mjs";
import { everything, settings } from "./altdaten/pruefen.mjs";
import { App } from "./app.mjs";
import { channel } from "./update-kanal.mjs";

const windows = process.platform === "win32";
const packages = resolve(process.env.DEVWERFT_PAKETE ?? "");
const checksum = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

function published(version, name, target) {
  const url = `https://github.com/dalu951/devwerft/releases/download/v${version}/${name}`;
  execFileSync("curl", ["--fail", "--silent", "--show-error", "--location", "--retry", "5", "--output", target, url]);
}

/** Linux: Das AppImage ersetzt sich selbst. */
function appImage(place, from, to) {
  const folder = join(place.home, "Programme");
  mkdirSync(folder);
  const program = join(folder, "Devwerft.AppImage");
  published(from, `Devwerft_${from}_amd64.AppImage`, program);
  chmodSync(program, 0o755);
  const wanted = checksum(join(packages, `Devwerft_${to}_amd64.AppImage`));
  assert.notEqual(checksum(program), wanted);
  return {
    program,
    replaced: () => checksum(program) === wanted,
    running: () =>
      readdirSync("/proc").filter((pid) => {
        try {
          return readFileSync(`/proc/${pid}/comm`, "utf8").startsWith("devwerft") && readFileSync(`/proc/${pid}/environ`, "utf8").includes(`APPIMAGE=${program}\0`);
        } catch {
          // Kein Prozess, schon beendet oder nicht unserer.
          return false;
        }
      }),
  };
}

/** Windows: Die App startet das neue Installationsprogramm und beendet sich. */
function installation(place, from, to) {
  const setup = join(place.home, "setup.exe");
  published(from, `Devwerft_${from}_x64-setup.exe`, setup);
  execFileSync(setup, ["/S"]);
  const ask = (script) => execFileSync("pwsh", ["-NoProfile", "-Command", script], { encoding: "utf8" }).trim();
  const entry = (field) => ask(`(Get-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\* | Where-Object DisplayName -eq 'Devwerft').${field}`);
  assert.equal(entry("DisplayVersion"), from);
  return {
    program: join(entry("InstallLocation").replaceAll('"', ""), "devwerft.exe"),
    replaced: () => entry("DisplayVersion") === to,
    running: () => ask("(Get-Process devwerft -ErrorAction SilentlyContinue).Id").split(/\s+/).filter(Boolean),
    // Der Installer startet die App neu, aber außerhalb der Gruppe, die der Treiber beendet.
    stop: () => ask("Stop-Process -Name devwerft -Force -ErrorAction SilentlyContinue"),
  };
}

/**
 * Auf neuen Systemen (ab Ubuntu 26.04) erreicht das AppImage bis 0.1.1 keinen Agenten, und das
 * Produkt wartet seitdem auf den Nutzer. Hier drückt er „Weitermachen“. Dann muss es weitergehen.
 */
async function resume(app, project) {
  const { journey } = await invoke(app, "journey_get", { project });
  if (journey.status.state === "needs-you" && journey.status.need === "agent") await invoke(app, "journey_resume", { project });
}

test("Die veröffentlichte Fassung aktualisiert sich selbst", { timeout: 900_000 }, async () => {
  assert.ok(existsSync(join(packages, "latest.json")), "DEVWERFT_PAKETE muss auf einen Ordner mit Paketen und latest.json zeigen");
  const { version } = JSON.parse(readFileSync(join(packages, "latest.json"), "utf8"));
  const from = VERSIONS.filter((v) => v !== version).at(-1);
  const place = unpack(from);
  const update = await channel(packages);
  let app;
  try {
    const old = (windows ? installation : appImage)(place, from, version);
    const env = update.env(place.env);
    app = await App.start({ ...place, env }, { program: old.program, fresh: true });
    if (windows) await app.settle();
    // Nach ein paar Sekunden meldet die App das Update von selbst.
    await app.sees(`Update auf ${version}`, 60_000);
    assert.equal((await invoke(app, "updates_check")).current, from);
    const before = old.running();
    assert.ok(before.length, "Die alte App läuft nicht");
    await app.page.run(`[...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Installieren").click()`);
    let problem;
    await app.until("die neue Fassung auf dem Rechner", async () => {
      // Beim Neustart verschwindet die Oberfläche, das gehört dazu.
      problem = await app.page.run(`return document.querySelector(".updates .err")?.innerText`).catch(() => null);
      return problem || old.replaced();
    }, 300_000);
    assert.ok(!problem, problem);
    await app.until("der Neustart", () => old.running().some((pid) => !before.includes(pid)), 60_000);
    assert.equal(update.served.filter((name) => name !== "latest.json").length, 1);
    await app.close();
    old.stop?.();

    // Bis eben war der Agent mitten im Bauen.
    place.release();
    await app.open({ ...place, env });
    if (windows) await app.settle();
    assert.deepEqual(await invoke(app, "updates_check"), { configured: true, current: version, available: null });
    if (!windows) await resume(app, place.path("Zähler halb"));
    await (windows ? settings : everything)(app, place);
  } catch (err) {
    await app?.keepEvidence("Echtes Update");
    throw err;
  } finally {
    await app?.close();
    update.close();
    place.remove();
  }
});
