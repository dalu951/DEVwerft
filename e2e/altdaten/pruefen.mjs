// Was nach einem Update noch da sein muss (ADR-0105). Der Durchlauf in altdaten.test.mjs und das
// echte Update in update.test.mjs prüfen dasselbe.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { git } from "../app.mjs";
import { invoke } from "./ordner.mjs";

const NAMES = ["Liste", "Notizen", "Zähler fertig", "Zähler halb", "Frage offen"];
const stageOf = async (app, project) => (await invoke(app, "journey_get", { project })).journey.stage;

/** Einstellungen und Aufzeichnungen. Dafür müssen die Projektordner nicht da sein. */
export async function settings(app, place) {
  const call = (command, args) => invoke(app, command, args);
  const [liste, notizen, fertig, halb, frage] = NAMES.map(place.path);
  const state = (name) => JSON.parse(readFileSync(join(place.config, name), "utf8"));

  const { projects } = await call("projects_list");
  assert.deepEqual(projects.map((p) => p.path).sort(), [liste, notizen, fertig, halb, frage].sort());
  assert.equal(projects.find((p) => p.path === liste).name, "Einkaufsliste");

  const config = await call("usage_budget_get");
  assert.equal(config.monthly_usd, 25);
  assert.equal(config.per_project_usd[liste], 5);
  assert.equal(config.per_project_tokens[notizen], 90000);
  assert.equal((await call("check_limit_get")).minutes, 45);
  assert.equal((await call("cooldown_get")).days, 7);
  const ideas = await call("ideas_settings");
  assert.deepEqual([ideas.interval_hours, ideas.max_open, ideas.after_steps], [48, 8, false]);
  assert.equal(state("autopilot.json").paused, true);
  assert.equal((await call("ci_watch_overview")).settings.interval_secs, 900);
  assert.equal((await call("link_status")).devices.length, 1);
  assert.equal(state("link-settings.json").remote_control, true);
  assert.deepEqual(state("mcp-secrets.json"), ["WETTER_TOKEN"]);
  assert.equal(state("backup.json").projects[notizen].excluded, true);
  assert.equal((await call("forge_accounts"))[0].username, "mia");
  const models = await call("models_settings");
  assert.equal(models.profiles[0].name, "Werkstatt");
  assert.equal(models.use_for.opencode, models.profiles[0].id);

  // Diese Bereiche kennt 0.1.1 noch nicht.
  if (place.version !== "0.1.1") {
    const [automation] = (await call("automations_list", { project: liste })).automations;
    assert.deepEqual([automation.name, automation.enabled, automation.trigger.hour, automation.limits.monthly_usd], ["Wochenblick", false, 9, 3]);
    assert.equal(models.alone.kimi, models.profiles[0].id);
    assert.equal((await call("archive_settings")).after_days, 90);
    assert.equal((await call("inbox_settings")).desktop, false);
    const watch = await call("uptime_get", { project: fertig });
    assert.deepEqual([watch.enabled, watch.url], [false, "https://zaehler.example"]);
    const phone = state("link-settings.json");
    assert.deepEqual([phone.history, phone.follow_up, phone.product, phone.decide, phone.changes], [true, true, true, false, true]);
  }

  // Projektleitung und Grenze je Produkt gibt es seit 0.1.4.
  if (!["0.1.1", "0.1.3"].includes(place.version)) {
    const board = await call("lead_board", { project: notizen });
    assert.deepEqual([board.settings.harness, board.settings.at_once, board.settings.merge], ["claude", 2, false]);
    assert.equal(board.talk[0].text, "Schreib zehn Teile.");
    assert.equal(board.threads.length, 11);
    assert.ok(board.threads.some((pin) => pin.state === "ready"), "Kein Pin wartet mehr auf die Zusage");
    const { tally } = (await call("journey_get", { project: halb })).journey;
    assert.deepEqual(tally.limit, { unit: "minutes", max: 150 });
  }

  const sessions = await call("history_list", { project: liste });
  assert.deepEqual(sessions.map((s) => s.id).sort(), ["sitzung-fertig", "sitzung-nein"]);
  assert.ok((await call("history_get", { id: "sitzung-fertig" })).entries.length > 2);
  assert.equal((await call("flow_history_get", { id: "ablauf-fertig" })).status, "done");
  assert.equal((await call("evals_history")).length, 1);
  assert.ok((await call("usage_summary", { since: null, project: null })).total.runs >= 13);

  assert.equal(await stageOf(app, fertig), "live");
  assert.equal(await stageOf(app, frage), "confirm");
  assert.equal((await call("publish_get", { project: fertig })).target.name, "mein-zaehler");
  assert.deepEqual(await call("damaged_list"), []);
}

/** Alles, auch in den Projekten. Zum Schluss ist das halbfertige Produkt fertig und jeder Bereich war offen. */
export async function everything(app, place) {
  const call = (command, args) => invoke(app, command, args);
  const [liste, notizen, fertig, halb] = NAMES.map(place.path);
  // Zuerst, denn hier arbeitet die App schon weiter.
  assert.ok(["build", "check", "polish", "live"].includes(await stageOf(app, halb)), "Das halbfertige Produkt hat seinen Stand verloren");
  await settings(app, place);

  const autopilot = await call("autopilot_status", { path: liste });
  assert.deepEqual([autopilot.settings.enabled, autopilot.settings.hour, autopilot.settings.triage], [true, 7, false]);
  assert.equal((await call("security_watch_status", { repo: liste })).settings.interval_hours, 12);
  assert.equal((await call("sandbox_status", { project: notizen })).project.enabled, false);
  assert.equal((await call("sandbox_status", { project: liste })).project.folders[0].path, notizen);
  assert.deepEqual((await call("trust_report", { project: liste })).open, [], "Die Freigabe ist weg");

  if (place.version !== "0.1.1") {
    const { settings: copies } = await call("parallel_options", { repo: liste });
    assert.deepEqual([copies.setup, copies.carry], ["npm ci", [".env"]]);
  }

  const learned = JSON.stringify(await call("learning_overview", { project: liste }));
  assert.ok(learned.includes("Preise immer in Cent rechnen."));
  assert.equal((await call("hunks_notes", { repo: liste }))[0].text, "Bitte mit Menge.");
  assert.match(git(liste, "diff"), /^\+zwei$/m);
  const { ideas: found } = await call("ideas_list", { repo: notizen });
  assert.equal(found.length, 3);
  assert.equal(found.filter((i) => i.status === "dismissed").length, 1);
  // Seit 0.1.4 stehen dort auch die Kopien der Pins.
  const farben = (await call("parallel_list", { repo: notizen })).filter((copy) => copy.task === "Farben");
  assert.equal(farben.length, 1);
  assert.ok(existsSync(farben[0].path));
  assert.equal((await call("terminal_restorable", { repo: liste })).length, 1);
  assert.equal((await call("roadmap_load", { repo: fertig })).tasks.length, 1);
  assert.ok(existsSync(join(place.data, "sicherungen")));

  // Aussehen und Bedienung
  const kept = await app.page.run("return { ...localStorage }");
  assert.equal(kept["devwerft.theme"], "dark");
  assert.equal(kept["devwerft.simple"], "1");

  // Das halbfertige Produkt baut von selbst weiter.
  const { stage, status } = await app.until("das halbfertige Produkt", async () => {
    const { journey } = await call("journey_get", { project: halb });
    return (journey.stage === "live" || journey.status.state === "needs-you") && journey;
  }, 180_000);
  assert.equal(stage, "live", `Das halbfertige Produkt blieb stehen: ${JSON.stringify(status)}`);
  assert.ok(existsSync(join(halb, "index.html")));

  // Jeder Bereich öffnet sich ohne Fehler. Ohne Schlüsselbund kennt „Dienste“ nur das Konto.
  await app.page.run(`localStorage.setItem("devwerft.simple", "0"); window.vorher = true; location.reload();`);
  await app.until("die Seitenleiste", () => app.page.run(`return !window.vorher && !!document.querySelector("nav .palette-btn")`));
  const { projects } = await call("projects_list");
  await call("projects_activate", { id: projects.find((p) => p.path === liste).id });
  const { seen } = await app.everyArea(async (name) => {
    const errors = await app.page.run(`return [...document.querySelectorAll("main .error, main [role=alert]")].map((e) => e.innerText.trim()).filter(Boolean)`);
    assert.deepEqual(errors.filter((e) => !e.includes("Schlüsselbund")), [], name);
  });
  assert.equal(seen.length, 24, seen.join());
  assert.deepEqual(await call("damaged_list"), []);
}
