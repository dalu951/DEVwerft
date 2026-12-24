// Öffnet die Daten jeder veröffentlichten Fassung mit der gebauten App (ADR-0105).
// Sie stammen von der alten Fassung selbst, siehe altdaten/fuellen.mjs.
import assert from "node:assert/strict";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { describe, test } from "node:test";
import { App, git } from "./app.mjs";
import { CONFIG, DATA, VERSIONS, invoke, unpack } from "./altdaten/ordner.mjs";

describe("Daten älterer Fassungen", { concurrency: 3 }, () => {
  test("mindestens eine Fassung liegt bereit", () => assert.ok(VERSIONS.length));

  for (const version of VERSIONS) {
    test(`Update von ${version}`, { timeout: 240_000 }, async () => {
      const place = unpack(version);
      const app = new App();
      try {
        // Der Agent war mitten im Bauen, als die alte App endete.
        rmSync(join(place.home, ".claude/halt"), { force: true });
        await app.open(place);
        await walk(app, place);
      } catch (err) {
        await app.keepEvidence(`Update von ${version}`);
        throw err;
      } finally {
        await app.close();
        place.remove();
      }
    });
  }
});

async function walk(app, place) {
  const call = (command, args) => invoke(app, command, args);
  const [liste, notizen, fertig, halb, frage] = ["Liste", "Notizen", "Zähler fertig", "Zähler halb", "Frage offen"].map(place.path);

  // Zuerst, denn hier arbeitet die App schon weiter.
  const journey = async (project) => (await call("journey_get", { project })).journey;
  assert.ok(["build", "check", "polish", "live"].includes((await journey(halb)).stage), "Das halbfertige Produkt hat seinen Stand verloren");

  const { projects } = await call("projects_list");
  assert.deepEqual(projects.map((p) => p.path).sort(), [liste, notizen, fertig, halb, frage].sort());
  assert.equal(projects.find((p) => p.path === liste).name, "Einkaufsliste");

  // Einstellungen
  const config = await call("usage_budget_get");
  assert.equal(config.monthly_usd, 25);
  assert.equal(config.per_project_usd[liste], 5);
  assert.equal(config.per_project_tokens[notizen], 90000);
  assert.equal((await call("check_limit_get")).minutes, 45);
  assert.equal((await call("cooldown_get")).days, 7);
  const ideas = await call("ideas_settings");
  assert.deepEqual([ideas.interval_hours, ideas.max_open, ideas.after_steps], [48, 8, false]);
  const state = (name) => JSON.parse(readFileSync(join(place.home, CONFIG, name), "utf8"));
  assert.equal(state("autopilot.json").paused, true);
  const autopilot = await call("autopilot_status", { path: liste });
  assert.deepEqual([autopilot.settings.enabled, autopilot.settings.hour, autopilot.settings.triage], [true, 7, false]);
  assert.equal((await call("security_watch_status", { repo: liste })).settings.interval_hours, 12);
  assert.equal((await call("ci_watch_overview")).settings.interval_secs, 900);
  const link = await call("link_status");
  assert.equal(link.devices.length, 1);
  assert.equal(state("link-settings.json").remote_control, true);
  assert.deepEqual(state("mcp-secrets.json"), ["WETTER_TOKEN"]);
  assert.equal((await call("sandbox_status", { project: notizen })).project.enabled, false);
  assert.equal((await call("sandbox_status", { project: liste })).project.folders[0].path, notizen);
  assert.deepEqual((await call("trust_report", { project: liste })).open, [], "Die Freigabe ist weg");
  assert.equal((await call("forge_accounts"))[0].username, "mia");
  const models = await call("models_settings");
  assert.equal(models.profiles[0].name, "Werkstatt");
  assert.equal(models.use_for.opencode, models.profiles[0].id);

  // Arbeit
  const learned = JSON.stringify(await call("learning_overview", { project: liste }));
  assert.ok(learned.includes("Preise immer in Cent rechnen."));
  const sessions = await call("history_list", { project: liste });
  assert.deepEqual(sessions.map((s) => s.id).sort(), ["sitzung-fertig", "sitzung-nein"]);
  assert.ok((await call("history_get", { id: "sitzung-fertig" })).entries.length > 2);
  assert.equal((await call("flow_history_get", { id: "ablauf-fertig" })).status, "done");
  assert.equal((await call("hunks_notes", { repo: liste }))[0].text, "Bitte mit Menge.");
  assert.match(git(liste, "diff"), /^\+zwei$/m);
  const { ideas: found } = await call("ideas_list", { repo: notizen });
  assert.equal(found.length, 3);
  assert.equal(found.filter((i) => i.status === "dismissed").length, 1);
  const parallel = await call("parallel_list", { repo: notizen });
  assert.equal(parallel.length, 1);
  assert.ok(existsSync(parallel[0].path));
  assert.equal((await call("evals_history")).length, 1);
  assert.ok((await call("usage_summary", { since: null, project: null })).total.runs >= 13);
  assert.equal((await call("terminal_restorable", { repo: liste })).length, 1);

  // Produkte
  assert.equal((await journey(fertig)).stage, "live");
  assert.equal((await journey(frage)).stage, "confirm");
  assert.equal((await call("publish_get", { project: fertig })).target.name, "mein-zaehler");
  assert.equal((await call("roadmap_load", { repo: fertig })).tasks.length, 1);

  // Sicherung: Ein Stand von damals lässt sich noch zurückholen.
  assert.equal(state("backup.json").projects[notizen].excluded, true);
  assert.ok(existsSync(join(place.home, DATA, "sicherungen")));

  // Aussehen und Bedienung
  const kept = await app.page.run("return { ...localStorage }");
  assert.equal(kept["devwerft.theme"], "dark");
  assert.equal(kept["devwerft.simple"], "1");

  // Das halbfertige Produkt baut von selbst weiter.
  await app.until("das halbfertige Produkt", async () => (await journey(halb)).stage === "live", 180_000);
  assert.ok(existsSync(join(halb, "index.html")));

  // Jeder Bereich öffnet sich ohne Fehler. Ohne Schlüsselbund kennt „Dienste“ nur das Konto.
  await app.page.run(`localStorage.setItem("devwerft.simple", "0"); window.vorher = true; location.reload();`);
  await app.until("die Seitenleiste", () => app.page.run(`return !window.vorher && !!document.querySelector("nav .palette-btn")`));
  const buttons = ".shell > nav > button:not(.view-btn):not(.palette-btn)";
  await call("projects_activate", { id: projects.find((p) => p.path === liste).id });
  const count = await app.page.run(`return document.querySelectorAll(arguments[0]).length`, buttons);
  assert.ok(count > 20);
  for (let i = 0; i < count; i++) {
    const name = await app.page.run(`const b = document.querySelectorAll(arguments[0])[arguments[1]]; b.click(); return b.textContent.trim()`, buttons, i);
    await app.until(`Inhalt in „${name}“`, () => app.page.run(`const text = document.querySelector("main").innerText.trim(); return text.length > 10 && !text.includes("Lädt")`));
    const errors = await app.page.run(`return [...document.querySelectorAll("main .error, main [role=alert]")].map((e) => e.innerText.trim()).filter(Boolean)`);
    assert.deepEqual(errors.filter((e) => !e.includes("Schlüsselbund")), [], name);
  }
  assert.deepEqual(await call("damaged_list"), []);
}
