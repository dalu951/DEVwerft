// Die Kernwege der App von Anfang bis Ende (ADR-0085): echte App, echtes Git, nachgebauter
// Agent, nur Tastatur. Auf jeder Station misst axe-core, ob schwere Hürden dazukamen.
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, test } from "node:test";
import { App, KEY, git, machine } from "./app.mjs";

/** Übersetzt eine Meldung des Kerns wie die Oberfläche (ADR-0089). */
async function translate(text) {
  const { translator } = await import("../src/lib/i18n/said.ts");
  const core = new URL("../src/lib/i18n/core/", import.meta.url);
  const areas = await Promise.all(readdirSync(core).map((file) => import(new URL(file, core).href)));
  return translator(Object.assign({}, ...areas.map((area) => area.default)))(text);
}

const LISTE = { "liste.txt": "eins\n", "README.md": "# Liste\n" };

const inDialog = (app) => app.page.run(`return !!document.activeElement?.closest('[role="dialog"]')`);

/** Ein Durchlauf auf einem frischen Rechner. */
function way(name, { projects, fresh }, walk) {
  test(name, { timeout: 240_000 }, async () => {
    const place = machine(projects);
    let app;
    try {
      app = await App.start(place, { fresh });
      const barriers = [];
      const measure = async (where) => barriers.push(...(await app.barriers(where)));
      await walk(app, place, measure);
      assert.deepEqual(barriers, [], `Schwere Hürden:\n${barriers.join("\n")}`);
      assert.deepEqual([...app.unseen], [], "Hier sieht man nicht, wo die Tastatur steht");
    } catch (err) {
      await app?.keepEvidence(name);
      throw err;
    } finally {
      await app?.close();
      place.remove();
    }
  });
}

// Jeder Durchlauf hat sein eigenes Programm und seinen eigenen Rechner. Unter Windows holt ein
// zweiter Start aber das laufende Fenster nach vorn, dort geht deshalb nur einer nach dem anderen.
describe("Kernwege", { concurrency: process.platform === "win32" ? 1 : 3 }, () => {
  way("Projekt anlegen", { fresh: true }, async (app, place, measure) => {
    await app.use("Deutsch");
    await measure("Ersteinrichtung, Sprache");
    for (let i = 0; i < 12; i++) {
      await app.tab();
      assert.ok(await inDialog(app), "Die Ersteinrichtung verliert den Fokus");
    }
    await app.use("Weiter");
    await app.sees("Bereit");
    await measure("Ersteinrichtung, Agenten");
    await app.use("Weiter");
    await measure("Ersteinrichtung, Projekt");
    await app.use(/^Neues Projekt anlegen/);

    await app.reach("Name");
    await app.type("Zettelkasten");
    await app.use(/^Node/, KEY.space);
    await measure("Neues Projekt");
    await app.use("Projekt anlegen");
    await app.sees("Dein Projekt ist bereit");
    await measure("Neues Projekt, fertig");
    await app.use("Erste Sitzung starten");
    await app.sees("Freie Sitzung");

    const [created] = JSON.parse(await app.page.runAsync(`const done = arguments[0];
      window.__TAURI_INTERNALS__.invoke("projects_list").then((l) => done(JSON.stringify(l.projects)));`));
    assert.equal(created.name, "Zettelkasten");
    assert.ok(existsSync(join(created.path, "package.json")));
    assert.equal(git(created.path, "status", "--porcelain"), "");
  });

  way("Freie Sitzung", { projects: { Liste: { ...LISTE, ".claude/settings.json": '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"true"}]}]}}\n' } } }, async (app, place, measure) => {
    await app.use("Sitzungen");
    await app.use("Freie Sitzung", KEY.enter);
    await app.reach(/^Was soll gebaut/);
    await app.type("Schreib einen Gruß");
    await measure("Freie Sitzung, leer");
    await app.press(KEY.ctrl, KEY.enter);

    await app.sees("Vertraust du diesem Projekt?");
    await measure("Vertrauensfrage");
    await app.use("Freigeben");
    await app.ready("Erlauben");
    assert.equal(existsSync(join(place.path("Liste"), "gruss.txt")), false, "Vor der Freigabe darf nichts passieren");
    await measure("Rückfrage");
    await app.use("Erlauben");
    await app.sees("Erledigt: Schreib einen Gruß");
    await measure("Freie Sitzung, fertig");
    assert.equal(place.read("Liste", "gruss.txt"), "Hallo\n");
    await app.use("Änderungen prüfen");
    await app.sees("gruss.txt");
  });

  way("Frage erklären lassen", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    await app.use("Sitzungen");
    await app.use("Freie Sitzung", KEY.enter);
    await app.reach(/^Was soll gebaut/);
    await app.type("Richte die Datenbank ein");
    await app.press(KEY.ctrl, KEY.enter);

    // Der Posteingang kennt nur die Unterhaltung und findet darüber den Agenten.
    await app.ready(/^Einfach erklären/);
    await app.use(/^Wartet auf dich/);
    await app.use("Hier antworten");
    await app.use(/^Einfach erklären/);
    await app.sees("Wie ein leeres Blatt.");
    await measure("Posteingang mit Erklärung");
    await app.use("Öffnen");
    await app.use(/^Einfach erklären/);
    await app.sees("Wie ein leeres Blatt.");
    await measure("Sitzung mit Erklärung");
    await app.use(/^SQLite/);
    await app.use("Antworten");
    await app.sees("Gewählt: SQLite");
    assert.equal(git(place.path("Liste"), "status", "--porcelain"), "");
  });

  way("Neustart mitten in der Arbeit", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    await app.use("Sitzungen");
    await app.use("Freie Sitzung", KEY.enter);
    await app.reach(/^Was soll gebaut/);
    await app.type("Schreib einen Gruß");
    await app.press(KEY.ctrl, KEY.enter);
    await app.ready("Erlauben");

    await app.restart(place);
    await app.use(/^Wartet auf dich/);
    await app.sees("Der Agent wartete auf deine Antwort, als DEVwerft beendet wurde");
    await measure("Posteingang nach dem Neustart");
    await app.use("Öffnen");
    await app.sees("Ohne Antwort, DEVwerft wurde vorher beendet");
    await measure("Unterbrochene Sitzung");
    assert.equal(existsSync(join(place.path("Liste"), "gruss.txt")), false, "Die alte Freigabe gilt nicht mehr");
    await app.use("Jetzt fortsetzen");
    await app.ready("Erlauben");
  });

  way("Feature bauen", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    await app.use("Sitzungen");
    await app.reach("Was soll entstehen?");
    await app.type("Ein Zähler");
    await measure("Feature bauen, Eingabe");
    await app.use("Feature bauen");
    await app.sees("Das Feature ist fertig und geprüft.", 120_000);
    await measure("Feature bauen, fertig");
    assert.equal(git(place.path("Liste"), "branch", "--show-current"), "roadmap/t-001-zaehlen");
    assert.match(git(place.path("Liste"), "log", "-1", "--format=%s"), /^chore: Roadmap-Aufgabe T-001 erledigt/);
    assert.equal(git(place.path("Liste"), "status", "--porcelain"), "");
  });

  way("Mein Produkt", {}, async (app, place, measure) => {
    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await measure("Mein Produkt, Idee");
    await app.use("Los geht's");
    await app.ready("Genau so bauen");
    await measure("Mein Produkt, Bild");
    await app.use(/^Einfach erklären/);
    await app.sees("Wie ein leeres Blatt.");
    await measure("Mein Produkt, Erklärung");
    await app.use("Genau so bauen");
    const ready = () => app.page.run(`return !!document.querySelector(".stations") && document.querySelectorAll(".stations li").length === document.querySelectorAll(".stations li.done").length`);
    await app.until("das fertige Produkt", ready, 180_000);
    await app.ready("Ansehen");
    await measure("Mein Produkt, fertig");
  });

  way("Prüfen", { projects: { Liste: { "liste.txt": "eins\n", "ablage.md": "# Ablage\n" } } }, async (app, place, measure) => {
    const dir = place.path("Liste");
    writeFileSync(join(dir, "liste.txt"), "eins\nzwei\n");
    writeFileSync(join(dir, "ablage.md"), "# Falsch\n");
    await app.use("Prüfen");
    await app.sees("0 von 2");
    await measure("Prüfen");

    // ablage.md steht zuerst, mit und ohne Beachtung der Großschreibung: kommentieren, dann ablehnen.
    await app.press("c");
    await app.until("das Feld für den Kommentar", async () => (await app.focus())?.tag === "textarea");
    await app.type("Bitte nicht");
    await measure("Prüfen, Kommentar");
    await app.press(KEY.ctrl, KEY.enter);
    await app.sees("Bitte nicht");
    await app.press("r");
    await app.until("die abgelehnte Änderung", () => place.read("Liste", "ablage.md") === "# Ablage\n");
    await app.sees("0 von 1");
    await app.press("a");
    await app.until("die angenommene Änderung", () => git(dir, "diff", "--cached", "--name-only") === "liste.txt");
    await app.sees("Alles geprüft");
    await measure("Prüfen, fertig");
    assert.equal(git(dir, "diff", "--name-only"), "");
  });

  // Die Prüfung des Projekts lehnt Kaputtes ab.
  const TEILE = {
    "package.json": `${JSON.stringify({ name: "teile", private: true, scripts: { test: "node --test" } }, null, 2)}\n`,
    "test/teile.test.js": `const test = require("node:test");
const assert = require("node:assert");
const { existsSync, readFileSync, readdirSync } = require("node:fs");
const { join } = require("node:path");

const dir = join(__dirname, "..", "teile");
test("kein Teil ist kaputt", () => {
  for (const name of existsSync(dir) ? readdirSync(dir) : []) assert.match(readFileSync(join(dir, name), "utf8"), /^Teil/);
});
`,
  };
  way("Projektleitung mit zehn Threads", { projects: { Teile: TEILE } }, async (app, place, measure) => {
    const dir = place.path("Teile");
    const halt = join(place.home, ".claude", "halt");
    mkdirSync(join(place.home, ".claude"), { recursive: true });
    writeFileSync(halt, "");

    await app.use("Projektleitung");
    await app.ready(/^Agent und Berechtigungen/);
    await measure("Projektleitung, leer");
    await app.reach("Nachricht an die Projektleitung");
    await app.type("Schreib zehn Teile und ein Verzeichnis");
    await app.press(KEY.ctrl, KEY.enter);
    await app.sees("10 arbeiten, 1 warten, 0 fertig", 60_000);
    await app.sees("Wartet auf #1, #2, #3");
    await measure("Projektleitung, zehn Threads");

    // Mitten in der Arbeit endet die App. Danach geht alles in den alten Kopien weiter.
    await app.restart(place);
    await app.use("Projektleitung");
    await app.ready("Alle fortsetzen");
    await measure("Projektleitung nach dem Neustart");
    rmSync(halt);
    await app.use("Alle fortsetzen");
    await app.sees("Alles ist fertig: zehn Teile und das Verzeichnis.", 180_000);
    await measure("Projektleitung, fertig");

    const names = Array.from({ length: 10 }, (_, i) => `teil-${i + 1}.txt`);
    for (const [i, name] of names.entries()) assert.equal(place.read("Teile", "teile", name), `Teil ${i + 1}\n`);
    assert.equal(place.read("Teile", "verzeichnis.txt"), `${[...names].sort().join("\n")}\n`);
    assert.equal(git(dir, "status", "--porcelain"), "");
    assert.equal(git(dir, "worktree", "list").split("\n").length, 1, "Die Kopien sind weg");
    // Jede Datei kam genau einmal ins Projekt.
    for (const name of names) assert.equal(git(dir, "log", "--no-merges", "--format=%h", "--", `teile/${name}`).split("\n").length, 1, name);
  });

  way("Dialoge halten den Fokus", { projects: { Liste: LISTE, Zweites: LISTE } }, async (app, place, measure) => {
    /** Fokus geht hinein, bleibt beim Durchgehen drin und kehrt nach Escape zurück. */
    const holds = async (name, open) => {
      await open();
      const inside = () => inDialog(app);
      await app.until(`der Fokus in „${name}“`, inside);
      await measure(name);
      for (const back of [false, true]) {
        for (let i = 0; i < 12; i++) {
          await app.tab(back);
          assert.ok(await inside(), `„${name}“ verliert den Fokus an ${JSON.stringify(await app.focus())}`);
        }
      }
      await app.press(KEY.escape);
      await app.until(`das Ende von „${name}“`, () => app.page.run(`return !document.querySelector('[role="dialog"]')`));
    };
    const back = async (name) => assert.equal((await app.focus())?.name, name, "Der Fokus kehrt nicht zurück");

    await app.reach("Prüfen");
    await holds("Befehlspalette", () => app.press(KEY.ctrl, "k"));
    await back("Prüfen");

    await holds("Alle Projekte", async () => {
      await app.press(KEY.ctrl, "k");
      await app.type("Alle Projekte");
      await app.press(KEY.enter);
    });
    await back("Prüfen");

    await app.use("Dateien");
    await app.sees("liste.txt");
    await holds("Datei öffnen", () => app.press(KEY.ctrl, "p"));
    await back("Dateien");
  });

  way("Jeder Bereich ohne schwere Hürden", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    const sections = await app.page.run(`return [...document.querySelectorAll(".shell > nav > button:not(.view-btn):not(.palette-btn)")].map((b) => b.textContent.trim())`);
    assert.ok(sections.length > 20, sections.join());
    for (const [i, name] of sections.entries()) {
      await app.page.run(`document.querySelectorAll(".shell > nav > button:not(.view-btn):not(.palette-btn)")[arguments[0]].click()`, i);
      await app.until(`Inhalt in „${name}“`, () => app.page.run(`const text = document.querySelector("main").innerText.trim(); return text.length > 10 && !text.includes("Lädt")`));
      await measure(name);
    }
  });

  way("Beschädigte Dateien sperren nichts", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    const { config, data } = place;
    await app.close();
    mkdirSync(data, { recursive: true });
    const broken = { [join(config, "budget.json")]: '{"monthly_usd": 2', [join(config, "autopilot.json")]: "", [join(data, "journeys.json")]: "[]" };
    for (const [file, text] of Object.entries(broken)) writeFileSync(file, text);
    await app.reopen(place);

    // Der Bereich öffnet sich, und der Agent wartet, weil das Budget fehlt.
    await app.sees("Ein Teil deiner Daten war beschädigt");
    await app.sees("Budget");
    await app.sees("Bis dahin startet kein Agent.");
    await measure("Hinweis auf beschädigte Dateien");
    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.sees("Kein Agent startet, bis du den Hinweis oben in DEVwerft am Rechner bestätigt hast.");

    const kept = () => [config, data].flatMap((dir) => readdirSync(join(dir, "beschaedigt")).filter((n) => n.endsWith(".json")).map((n) => join(dir, "beschaedigt", n)));
    const texts = kept().map((file) => readFileSync(file, "utf8"));
    for (const text of Object.values(broken)) assert.ok(texts.includes(text), `Nicht aufgehoben: ${text}`);
    await app.use("Verstanden");
    await app.until("das Ende des Hinweises", async () => !(await app.text()).includes("Ein Teil deiner Daten"));
    assert.deepEqual(kept(), []);
    // Jetzt arbeitet der Agent, auch nach einem Neustart.
    await app.use("Weitermachen");
    await app.ready("Genau so bauen");
    await app.restart(place);
    await app.use("Mein Produkt");
    await app.ready("Genau so bauen");
    assert.ok(!(await app.text()).includes("Ein Teil deiner Daten"), "Bestätigtes meldet sich noch einmal");
  });

  // Unter Windows ginge hier der echte Browser auf, deshalb nur mit einem nachgestellten.
  if (process.platform === "linux") {
    way("Links öffnen sich im Browser", { projects: { Liste: { ...LISTE, "index.html": "<p>Hallo</p>" } } }, async (app, place) => {
      const opened = join(place.home, "geoeffnet");
      writeFileSync(join(place.home, "bin", "xdg-open"), `#!/bin/sh\necho "$1" >> '${opened}'\n`, { mode: 0o755 });
      const last = () => (existsSync(opened) ? readFileSync(opened, "utf8").trim().split("\n").at(-1) : "");
      await app.use("Handbuch");
      await app.use("Code ansehen, prüfen und sichern");
      await app.use("Git LFS");
      await app.until("die Seite im Browser", () => last() === "https://git-lfs.com/");
      assert.ok(await app.page.run("return location.href.startsWith('tauri://')"), "Die App hat sich selbst verlassen");
      await app.page.runAsync(`window.__TAURI_INTERNALS__.invoke("journey_open_page", { project: arguments[0] }).then(arguments[1], arguments[1])`, place.path("Liste"));
      assert.equal(last(), join(place.path("Liste"), "index.html"));
      // So öffnet die Einrichtung auch die Anmeldung bei einem Agenten.
      await app.page.runAsync(`window.__TAURI_INTERNALS__.invoke("toolbox_open", { page: { page: "tool", tool: "git" } }).then(arguments[0], arguments[0])`);
      assert.match(last(), /^https:\/\/git-scm\.com/);
    });
  }

  way("Fehler auf Englisch", { projects: { Liste: LISTE } }, async (app, place) => {
    await app.page.run(`localStorage.setItem("devwerft.locale", "en"); window.vorher = true; location.reload();`);
    await app.until("die englische Oberfläche", () => app.page.run(`return !window.vorher && !!document.querySelector("nav .palette-btn")`));

    const taken = join(place.home, "Projekte", "Liste");
    await app.use("New project");
    await app.reach("Name");
    await app.type("Liste");
    await app.use("Create project");
    await app.sees(`There is already a folder with this name: ${taken}`);

    const repo = place.path("Liste");
    const calls = [
      ["git_open", { repo: place.home }],
      ["git_switch_branch", { repo, name: "fehlt" }],
      ["git_commit", { repo, message: "" }],
      ["git_commit", { repo, message: "chore: nichts" }],
      ["git_push", { repo }],
      ["git_cherry_pick", { repo, commit: "fehlt" }],
      ["git_add_remote", { repo, name: "origin", url: "" }],
      ["files_read", { root: repo, file: "fehlt.txt" }],
      ["files_create", { root: repo, path: "../daneben.txt", dir: false }],
      ["roadmap_undo", { repo }],
      ["history_get", { id: "../fremd" }],
      ["models_probe", { api: "openai", baseUrl: "http://example.com", key: null, id: null }],
    ];
    const said = JSON.parse(await app.page.runAsync(`const done = arguments[1];
      Promise.all(arguments[0].map(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args)
        .then(() => command + " ist nicht gescheitert", String))).then((l) => done(JSON.stringify(l)));`, calls));
    for (const [i, german] of said.entries()) {
      const english = await translate(german);
      assert.notEqual(english, german, `${calls[i][0]} bleibt deutsch`);
      assert.doesNotMatch(english, /[äöüßÄÖÜ„]|\b(nicht|der|die|das|ist|kein|keine|und)\b/, english);
    }
  });
});
