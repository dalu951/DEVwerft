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

/** Öffnet die App in der einfachen Ansicht. Beim harten Ende davor kann alles Gemerkte verloren gehen. */
async function simple(app, place) {
  await app.open(place);
  await app.page.run(`localStorage.setItem("devwerft.simple", "1");`);
  await app.settle();
  assert.ok(!(await app.page.run(`return document.querySelector(".shell > nav").innerText`)).includes("Terminal"));
}

/** Wartet auf das fertige Produkt. „Ansehen“ gibt es schon nach dem ersten Schritt. */
function finished(app) {
  const done = () => app.page.run(`return !!document.querySelector(".stations") && document.querySelectorAll(".stations li").length === document.querySelectorAll(".stations li.done").length`);
  return app.until("das fertige Produkt", done, 180_000);
}

/** Kein Text nennt einen ausgeblendeten Bereich, ohne dass der Name selbst dorthin führt. */
async function leadsOn(app, where) {
  const dead = await app.page.run(`
    const walker = document.createTreeWalker(document.querySelector("main"), NodeFilter.SHOW_TEXT);
    const found = [];
    while (walker.nextNode()) {
      const { parentElement: el, textContent: text } = walker.currentNode;
      if (el.closest("button, script, style") || !el.getClientRects().length) continue;
      if (/„(Git|Modelle|Dienste|Dateien|Sitzungen|Prüfen)“|\\bTerminal\\b/.test(text)) found.push(text.trim());
    }
    return found;`);
  assert.deepEqual(dead, [], `Sackgasse: ${where}`);
}

/** Ein Schlüssel, der nur noch in einem alten Commit steht. */
function leak(path) {
  const token = `ghp_${"a1B2".repeat(9)}Zz9Q`;
  for (const text of [`const t = "${token}";\n`, "const t = process.env.TOKEN;\n"]) {
    writeFileSync(join(path, "config.js"), text);
    git(path, "add", "config.js");
    git(path, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "--quiet", "-m", "chore: Einstellungen");
  }
  return token;
}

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

  way("Wochenüberblick", { projects: { Liste: LISTE, Verein: LISTE }, fresh: true }, async (app, place, measure) => {
    // Was in der Woche davor lief, steht schon auf der Platte, wenn die App startet.
    await app.close();
    const monday = new Date();
    monday.setHours(12, 0, 0, 0);
    monday.setDate(monday.getDate() - ((monday.getDay() + 6) % 7) - 7);
    const at = Math.floor(monday / 1000);
    const run = { at, harness: "claude", model: null, cost_usd: 1.5, tokens: { input: 1000, output: 200 }, kind: "session" };
    mkdirSync(join(place.data, "history"), { recursive: true });
    const lines = [{ ...run, project: place.path("Verein") }, { ...run, project: place.path("Verein") }, { ...run, at: at + 7 * 86_400, project: place.path("Liste") }];
    writeFileSync(join(place.data, "usage.jsonl"), lines.map((line) => `${JSON.stringify(line)}\n`).join(""));
    const session = { id: "woche-1", project: place.path("Verein"), harness: "claude", model: null, title: "Beiträge zählen", started_at: at, updated_at: at, resume_id: null, status: "failed", cost_usd: 1.5, tokens: null, entries: [{ type: "task", text: "Beiträge zählen" }] };
    writeFileSync(join(place.data, "history", "woche-1.json"), JSON.stringify(session));
    // Ein Ergebnis des ersten Starts gilt sonst weiter.
    rmSync(join(place.data, "inbox.json"), { force: true });
    await app.open(place);
    await app.settle();

    await app.use("Wartet auf dich");
    await app.sees("Deine letzte Woche");
    await app.sees("1 Sitzung begonnen, einmal gescheitert");
    await measure("Wochenüberblick");
    // Jede Zahl führt zu ihrer Quelle, auch in ein anderes Projekt.
    await app.use("1 Sitzung begonnen, einmal gescheitert");
    await app.sees("Beiträge zählen");
    await app.use("Wartet auf dich");
    await app.use(/^2 Läufe · 3,00/);
    await app.until("den Verbrauch der letzten Woche", () =>
      app.page.run(`const tab = document.querySelector('.usage [role="tab"][aria-selected="true"]');
        return tab?.textContent.trim() === "Letzte Woche" && document.querySelector(".figures")?.innerText.includes("3,00")`));
    await measure("Verbrauch der letzten Woche");
    await app.use("Wartet auf dich");
    await app.use("Gelesen");
    await app.until("die Seite ohne Überblick", async () => !(await app.text()).includes("Deine letzte Woche"));
    await app.restart(place);
    await app.use("Wartet auf dich");
    await app.sees("Gerade wartet nichts auf dich");
    assert.ok(!(await app.text()).includes("Deine letzte Woche"), "Gelesenes bleibt gelesen");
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

  way("Sicherung", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    const state = () => JSON.parse(readFileSync(join(place.config, "backup.json"), "utf8")).projects[place.path("Liste")];
    // Vom Aufräumen ist nur betroffen, was sich neu laden lässt (ADR-0148).
    const cache = join(place.data, "agenten-cache");
    for (const name of ["npm", "go-bin"]) {
      mkdirSync(join(cache, name), { recursive: true });
      writeFileSync(join(cache, name, "paket"), Buffer.alloc(3_000_000));
    }
    await app.use("Sicherung");
    await app.sees("Geladene Pakete der Agenten");
    await measure("Sicherung, Speicherplatz");
    await app.use(/^Geladene Pakete der Agenten: 3 MB löschen/);
    await app.sees("Geladene Pakete löschen?");
    await app.use("Löschen");
    await app.sees("Platz ist wieder frei.");
    // `tmp` legt die Abschottung unter Windows für laufende Agenten an.
    assert.deepEqual(readdirSync(cache).filter((name) => name !== "tmp"), ["go-bin"]);
    await app.use("Jetzt sichern");
    await app.sees("Gesichert");
    await app.use(/^›? ?Liste/);
    await app.use("Rückweg proben");
    await app.until("die Probe", () => state().rehearsal?.last_ok);
    await app.sees("Rückweg geprobt");
    await measure("Sicherung, geprobt");

    // Ein Laufwerksfehler fällt auf, und eine neue Sicherung entsteht (ADR-0132).
    const folder = join(place.data, "sicherungen");
    const blob = git(place.path("Liste"), "rev-parse", "HEAD:liste.txt");
    const file = join(folder, readdirSync(folder).find((name) => name.endsWith(".git")), "objects", blob.slice(0, 2), blob.slice(2));
    // Git schreibt seine Objekte schreibgeschützt.
    rmSync(file);
    writeFileSync(file, "kaputt");
    await app.use("Rückweg proben");
    await app.sees("war die Sicherung beschädigt");
    await app.sees("Beschädigt, beiseitegelegt");
    assert.equal(state().rehearsal.error, null);
    await measure("Sicherung, ersetzt");

    await app.use("Mit Passwort schützen …");
    await app.sees("kann es niemand ersetzen");
    await app.reach("Passwort");
    await app.type("kurz");
    await app.sees("Mindestens 10 Zeichen.");
    await measure("Sicherung, Passwort");
    await app.use("Abbrechen");
  });

  way("Mein Produkt", {}, async (app, place, measure) => {
    await app.use("Mein Produkt");
    // Eine Beispielidee füllt das Feld, noch ein Klick leert es wieder (ADR-0135).
    const idea = () => app.page.run(`return document.querySelector("form.new textarea").value`);
    await app.use("Rezeptbuch");
    assert.match(await idea(), /^Ein Rezeptbuch für unsere Familie\./);
    await measure("Mein Produkt, Beispielidee");
    await app.use("Rezeptbuch");
    assert.equal(await idea(), "");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await measure("Mein Produkt, Idee");
    await app.use("Los geht's");
    await app.ready("Genau so bauen");
    await measure("Mein Produkt, Bild");
    await app.use("Fragen überspringen");
    await app.sees("Ich nehme überall die Empfehlung.");
    await measure("Mein Produkt, Fragen übersprungen");
    await app.use("Doch beantworten");
    await app.use(/^Einfach erklären/);
    await app.sees("Wie ein leeres Blatt.");
    await measure("Mein Produkt, Erklärung");
    await app.use("Genau so bauen");
    await finished(app);
    await app.ready("Ansehen");
    await app.sees("Pflegebericht");
    await app.sees("Nachgesehen, dass keine Passwörter im Produkt stehen.");
    await measure("Mein Produkt, fertig");

    // Der Vorschlag, woanders zu sichern, kommt nur einmal (ADR-0132).
    await app.sees("Was, wenn dein Rechner kaputtgeht?");
    await app.use("Nein, danke");
    await app.until("die Antwort", () => app.page.run(`return !document.body.innerText.includes("Was, wenn dein Rechner kaputtgeht?")`));
    assert.equal(JSON.parse(readFileSync(join(place.config, "backup.json"), "utf8")).offer_answered, true);
    // Einen Stand benennen, damit er wiederzufinden ist (ADR-0130).
    await app.use("Für Neugierige");
    await app.use(/ benennen$/);
    await app.reach("Wie soll dieser Stand heißen?");
    await app.type("Vor dem Sommerfest");
    await measure("Mein Produkt, Stand benennen");
    await app.use("Speichern");
    await app.sees("Gemerkt");
    await app.ready("„Vor dem Sommerfest“ merken");
    await measure("Mein Produkt, gemerkter Stand");

    // Eine Kopie steht für sich (ADR-0145), und zurück geht es über die Projektauswahl.
    const journeys = () => Object.values(JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8")));
    const [original] = journeys();
    await app.use("Produkt kopieren");
    await app.sees("Einträge, Zugangsschlüssel und die Veröffentlichung bleiben beim Original.");
    await measure("Mein Produkt, kopieren");
    await app.reach("Name der Kopie");
    await app.press(KEY.ctrl, "a");
    await app.type("Stoppuhr");
    await app.use("Kopie anlegen");
    await app.sees(`Als Kopie von „${original.name}“ entstanden.`);
    await finished(app);
    await measure("Mein Produkt, Kopie");
    const copy = journeys().find((j) => j.name === "Stoppuhr");
    assert.equal(copy.stage, "live", JSON.stringify(copy.log));
    assert.equal(copy.savepoints.at(-1).label, `Kopie von „${original.name}“`);
    assert.equal(git(copy.project, "rev-list", "--max-parents=0", "HEAD"), copy.savepoints.at(-1).commit);
    assert.deepEqual(journeys().find((j) => j.name === original.name), original);

    // Am Handy ansehen (ADR-0109): Der Code öffnet das Produkt, ohne ihn gibt es nichts.
    await app.use("Code fürs Handy zeigen");
    const offline = () => app.page.run(`return document.body.innerText.includes("mit keinem Heimnetz verbunden")`);
    const open = () => app.page.run(`return [...document.querySelectorAll("button")].some((b) => b.innerText === "Beenden")`);
    await app.until("der Code fürs Handy", async () => (await open()) || (await offline()));
    // Ein Rechner ohne Heimnetz kann nichts zeigen. In der CI gibt es immer eins.
    if (!process.env.CI && (await offline())) return;
    await app.ready("Beenden");
    await measure("Mein Produkt, am Handy");
    const share = JSON.parse(await app.page.runAsync(`const done = arguments[0];
      const { invoke } = window.__TAURI_INTERNALS__;
      invoke("projects_list").then((l) => invoke("share_get", { project: l.projects[0].path })).then((s) => done(JSON.stringify(s.open)));`));
    const { origin } = new URL(share.url);
    assert.equal((await fetch(origin)).status, 403);
    const scanned = await fetch(share.url, { redirect: "manual" });
    const page = await fetch(origin, { headers: { cookie: scanned.headers.get("set-cookie").split(";")[0] } });
    assert.equal(page.status, 200);
    assert.match(await page.text(), /rel="manifest"/);
    await app.sees("Dein Produkt wurde am Handy geöffnet.");
    await app.use("Beenden");
    await app.ready("Code fürs Handy zeigen");
    await assert.rejects(fetch(origin));
  });

  const GRUSS = {
    "package.json": '{"name":"gruss","private":true,"scripts":{"test":"node --test"}}\n',
    "server/gruss.js": "exports.gruss = (mensch) => `Hallo ${mensch.name}`;\n",
    "test/anna.test.js": 'require("node:test")("grüßt", () => require("node:assert").equal(require("../server/gruss.js").gruss({ name: "Anna" }), "Hallo Anna"));\n',
  };

  way("Fehler im Betrieb", { projects: { Gruss: GRUSS }, fresh: true }, async (app, place, measure) => {
    // Der Wächter hat den Fehler schon abgeholt, wenn die App startet (ADR-0150).
    await app.close();
    const dir = place.path("Gruss");
    const now = Math.floor(Date.now() / 1000);
    const url = "http://127.0.0.1:9";
    const fault = { name: "TypeError", code: null, place: "server/gruss.js:1", route: null, count: 3, first: now - 600, last: now - 60 };
    const journey = { project: dir, name: "Gruß", idea: "Grüßen", harness: "claude", language: "de", base: "main", stage: "live", status: { state: "idle" }, released: true, polished: true, last_care: now, mends: true, created: 1 };
    mkdirSync(place.data, { recursive: true });
    writeFileSync(join(place.data, "journeys.json"), JSON.stringify({ [dir]: journey }));
    writeFileSync(join(place.data, "uptime.json"), JSON.stringify({ [dir]: { enabled: true, address: url, url, checked_at: now, next_at: now + 86_400, faults: [fault], tells_faults: true } }));
    await simple(app, place);

    // Ohne einen Klick: roter Test, Korrektur, Endkontrolle. Online geht nichts.
    await app.use("Mein Produkt");
    await app.until("die Korrektur", async () => (await app.text()).includes("Die Korrektur liegt bereit."), 120_000);
    await measure("Fehler im Betrieb, Korrektur bereit");
    const card = await app.page.run(`return [...document.querySelectorAll(".notice")].find((n) => n.innerText.includes("Die Korrektur liegt bereit."))?.querySelectorAll("button").length`);
    assert.equal(card, 1, "Eine Karte mit einem Knopf");
    assert.equal(git(dir, "log", "-1", "--format=%s"), "fix: TypeError in server/gruss.js:1");
    assert.match(place.read("Gruss", "server/gruss.js"), /mensch\?\.name/);
    const [stored] = Object.values(JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8")));
    assert.deepEqual(stored.mendings.map((m) => [m.state, m.tries]), [["mended", 1]]);
    await app.use(/^Wartet auf dich/);
    await app.sees("In deinem Produkt sind Fehler aufgetreten, die Korrektur liegt bereit");
    await measure("Fehler im Betrieb, Posteingang");
  });

  const REZEPTE = {
    "index.html": '<!doctype html><html lang="de"><title>Rezepte</title><script type="module" src="./main.js"></script></html>\n',
    "main.js": 'import { marked } from "marked";\n',
    "package.json": '{"name":"rezepte","private":true,"scripts":{"build":"vite build"},"devDependencies":{"marked":"4.0.0","vite":"5.0.0"}}\n',
  };

  way("Sicherheitslücke in der Fassung im Netz", { projects: { Rezepte: REZEPTE }, fresh: true }, async (app, place, measure) => {
    // Verglichen ist schon, wenn die App startet (ADR-0162): Der Durchlauf fragt niemanden im Netz.
    await app.close();
    const dir = place.path("Rezepte");
    const now = Math.floor(Date.now() / 1000);
    const url = "http://127.0.0.1:9";
    const shown = git(dir, "rev-parse", "HEAD");
    const commit = (file, from, to) => {
      writeFileSync(join(dir, file), place.read("Rezepte", file).replace(from, to));
      git(dir, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "--quiet", "-am", "chore: Pflege");
      return git(dir, "rev-parse", "HEAD");
    };
    const ready = commit("package.json", '"marked":"4.0.0"', '"marked":"4.0.1"');
    const care = { at: now, commit: ready, checks: 1, blocks: 2, access: false, tried: 0, offline: false, unchecked: [], gaps: [], open: ["Ein offener Punkt"], left_out: null, renewal: null };
    const journey = { project: dir, name: "Rezepte", idea: "Rezepte", harness: "claude", language: "de", base: "main", stage: "live", status: { state: "idle" }, released: true, polished: true, last_care: now, care, created: 1 };
    const gap = { block: "marked", versions: ["4.0.0"], ids: ["GHSA-rrrm-qjm4-v8hf"], severity: "high", fixable: true, harmful: false };
    const stock = (of, gaps) => ({ commit: of, blocks: 1, unchecked: false, gaps });
    const files = {
      "journeys.json": journey,
      "publications.json": { project: dir, target: { kind: "netlify", name: "rezepte", site_id: "s1" }, url, online: true, releases: [{ at: now - 86_400, commit: shown }] },
      "uptime.json": { enabled: false },
      "luecken.json": { shown: stock(shown, [gap]), ready: stock(ready, []), checked_at: now, next_at: now + 43_200, since: now },
    };
    mkdirSync(place.data, { recursive: true });
    for (const [file, entry] of Object.entries(files)) writeFileSync(join(place.data, file), JSON.stringify({ [dir]: entry }));
    await simple(app, place);

    await app.use(/^Wartet auf dich/);
    await app.sees("Dein Produkt im Netz hat eine Sicherheitslücke, die geprüfte Korrektur liegt bereit");
    await measure("Lücke im Netz, Posteingang");
    await app.use("Öffnen");
    await app.sees("In der Fassung im Netz ist eine Sicherheitslücke bekannt: marked");
    await app.ready("Korrektur ansehen und online stellen");
    await measure("Lücke im Netz, Korrektur bereit");

    // Der Schalter ist aus. Eingeschaltet fragt DEVwerft trotzdem, solange etwas offen ist.
    const stored = () => JSON.parse(readFileSync(join(place.data, "luecken.json"), "utf8"))[dir];
    assert.ok(!stored().alone);
    await app.use("Sicherheitskorrekturen künftig ohne Nachfrage veröffentlichen", KEY.space);
    await app.sees("Ich frage dich, weil bei der letzten Prüfung nicht alles in Ordnung war");
    assert.equal(stored().alone, true);
    await measure("Lücke im Netz, ohne Nachfrage");
    const [entry] = Object.values(JSON.parse(readFileSync(join(place.data, "publications.json"), "utf8")));
    assert.equal(entry.releases[0].commit, shown, "Online ist nichts Neues");
  });

  way("Mein Produkt merkt sich Vorlieben", {}, async (app, place, measure) => {
    await app.close();
    mkdirSync(place.data, { recursive: true });
    const wished = (name, created) => ({ project: join(place.home, name), name, idea: `${name} mit großer Schrift`, harness: "claude", language: "de", base: "main", stage: "live", status: { state: "paused" }, released: true, created });
    const before = [wished("Rezepte", 1), wished("Garten", 2)];
    writeFileSync(join(place.data, "journeys.json"), JSON.stringify(Object.fromEntries(before.map((j) => [j.project, j]))));
    const file = join(place.data, "vorlieben.json");
    await simple(app, place);

    await app.use("Mein Produkt");
    await app.sees("Soll ich mir das merken?");
    await app.sees("„Rezepte“ und „Garten“");
    await measure("Vorlieben, Vorschlag");
    assert.ok(!existsSync(file), "Ohne Ja wird nichts gemerkt");
    await app.use("Ja, merken");
    await app.sees("Deine Vorlieben");
    await app.use("Vorlieben ändern");
    await app.reach("Neue Vorliebe");
    await app.type("Preise immer in Euro");
    await measure("Vorlieben, Liste");
    await app.use("Hinzufügen");
    await app.ready("„Preise immer in Euro“ löschen");
    await app.use("Fertig");
    await measure("Vorlieben beim neuen Produkt");
    // Für dieses eine Produkt gilt die zweite nicht.
    await app.use("Preise immer in Euro", KEY.space);
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.ready("Genau so bauen");
    await app.sees("Deine Vorlieben gelten hier");
    await measure("Vorlieben im Bild");
    const counter = () => Object.values(JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8"))).find((j) => j.idea === "Ein Zähler");
    assert.deepEqual(counter().taste.map((l) => l.text), ["Große, gut lesbare Schrift"]);
    const size = () => JSON.parse(readFileSync(join(counter().project, "design", "design.json"), "utf8")).textSize;
    assert.equal(size(), "large");
    // Auch jetzt lässt sie sich noch abschalten, samt dem Aussehen.
    await app.use("„Große, gut lesbare Schrift“ für dieses Produkt abschalten");
    await app.until("das neue Bild", () => counter().taste.length === 0 && counter().stage === "confirm");
    await app.ready("Genau so bauen");
    assert.equal(size(), "normal");
    assert.equal(JSON.parse(readFileSync(file, "utf8")).likings.length, 2);
  });

  way("Etwas Angefangenes weiterbauen", {}, async (app, place, measure) => {
    // So wenig wie möglich von einem Projekt aus Bolt (ADR-0127).
    const original = join(place.home, "Downloads", "mein-zaehler");
    const files = {
      ".bolt/config.json": '{"template":"vanilla"}\n',
      "package.json": '{"name":"vite-react-typescript-starter","private":true}\n',
      "index.html": '<!doctype html><html lang="de"><title>Zähler</title><h1>Zähler</h1><p>Stand: 0</p></html>\n',
    };
    for (const [file, text] of Object.entries(files)) {
      mkdirSync(join(original, file, ".."), { recursive: true });
      writeFileSync(join(original, file), text);
    }
    await app.use("Mein Produkt");
    await app.reach("Mit einer neuen Idee");
    await app.press(KEY.down);
    await app.sees("dein Original bleibt, wie es ist");
    await measure("Mein Produkt, Angefangenes");
    await app.reach("ZIP-Datei");
    await app.press(KEY.down);
    await app.reach("Datei oder Ordner");
    await app.type(join(original, "fehlt"));
    await app.use("Holen und ansehen");
    await app.sees("Diesen Ordner gibt es nicht");
    await app.reach("Datei oder Ordner");
    await app.page.run(`document.activeElement.select()`);
    await app.type(original);
    await app.use("Holen und ansehen");
    await app.sees("Begonnen mit Bolt");
    await measure("Mein Produkt, Geholtes");
    await app.reach(/^Was soll sich als Nächstes ändern/);
    await app.type("Ein Klick soll weiterzählen");
    await app.use("Weiterbauen");
    await app.ready("Stimmt, weiter");
    await app.sees("Rückwärts zählen");
    await app.use("Stimmt, weiter");
    // Das Geholte gilt kurz schon als fertig, bevor der Wunsch an die Reihe kommt.
    // Ohne Ordner „Projekte“ liegt die Kopie im Heimordner.
    const page = join(place.home, "Mein zaehler", "index.html");
    await app.until("den gebauten Wunsch", () => readFileSync(page, "utf8").includes("Eins mehr"), 180_000);
    await finished(app);
    await app.sees("Ein Klick soll weiterzählen");
    assert.match(readFileSync(page, "utf8"), /Eins mehr/);
    for (const [file, text] of Object.entries(files)) assert.equal(readFileSync(join(original, file), "utf8"), text);
  });

  way("Mein Produkt mit eigener Grenze", {}, async (app, place, measure) => {
    // Mit API-Schlüssel kostet jeder Auftrag, dann schlägt die App eine Grenze vor.
    await app.close();
    place.env.ANTHROPIC_API_KEY = "nur-fuer-den-durchlauf";
    writeFileSync(join(place.home, "bin", "kosten"), "2.5");
    await simple(app, place);
    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.ready("Genau so bauen");
    await app.sees("Dauer und Kosten");
    await app.sees("grob geschätzt");
    await measure("Schätzung vor dem Bau");
    await app.reach("Anhalten und mich fragen bei US-Dollar");
    await app.type("3");
    await app.use("Genau so bauen");
    await app.ready("Erhöhen und weitermachen");
    await app.sees("Mit 5,00");
    await leadsOn(app, "Eigene Grenze");
    await measure("Eigene Grenze erreicht");
    await app.reach("Neue Grenze für diesen Bau (US-Dollar)");
    await app.type("100");
    await app.use("Erhöhen und weitermachen");
    await app.sees("So viel hat die erste Fassung gebraucht.", 180_000);
    const [journey] = Object.values(JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8")));
    assert.deepEqual(journey.tally.limit, { unit: "cents", max: 10_000 });
    assert.ok(journey.tally.first.cents > 500, JSON.stringify(journey.tally));
    // Daraus lernt die nächste Schätzung.
    assert.equal(journey.tally.probe.cents, 250, JSON.stringify(journey.tally));
    assert.ok(journey.tally.steps >= 1);
    await app.sees("Tatsächlich");
    await measure("Schätzung und Verbrauch am Ende");
  });

  way("Mein Produkt gibt Einfaches einem kleineren Modell", {}, async (app, place, measure) => {
    writeFileSync(join(place.home, "bin", "modell"), "claude-opus-5-6");
    writeFileSync(join(place.home, "bin", "kosten"), "0.5");
    const journey = () => Object.entries(JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8")))[0];
    const used = () => readFileSync(join(place.data, "usage.jsonl"), "utf8").trim().split("\n").map((line) => JSON.parse(line)).filter((entry) => entry.kind === "product");
    const phases = (model) => new Set(used().filter((entry) => entry.model === model).flatMap((entry) => Object.keys(entry.phases ?? {})));

    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.ready("Genau so bauen");
    await app.reach("Wer baut?");
    await app.press(KEY.down);
    await app.sees("noch kein Produkt fertig gebaut");
    await measure("Ausgewogen gewählt");
    await app.use("Genau so bauen");
    await finished(app);
    await app.use("Wofür bisher");
    await app.sees("sonnet");
    await measure("Wofür bisher");

    const [dir, done] = journey();
    assert.equal(done.thrift, "balanced");
    assert.equal(done.tally.thrift, "balanced");
    const light = done.log.filter((entry) => entry.kind.startsWith("light-")).map((entry) => `${entry.kind} ${entry.detail}`);
    assert.deepEqual(light, ["light-raised sonnet", "light-done sonnet"]);
    // Die Wahl kam beim Agenten an: Zusatz 1 baute das kleinere, Zusatz 2 am Ende das gewohnte.
    assert.equal(git(dir, "show", "HEAD:zusatz-1.txt").trim(), "sonnet");
    assert.equal(git(dir, "show", "HEAD:zusatz-2.txt").trim(), "claude-opus-5-6");
    // Geplant und durchgesehen hat nur das gewohnte.
    assert.deepEqual(phases("sonnet"), new Set(["tests", "implement"]));

    // Ein selbst gewähltes Modell macht alles, auch wenn „Ausgewogen“ noch eingestellt ist.
    mkdirSync(join(place.home, ".claude"), { recursive: true });
    writeFileSync(join(place.home, ".claude", "settings.json"), JSON.stringify({ model: "opus" }));
    const before = used().filter((entry) => entry.model === "sonnet").length;
    await app.reach("Was wünschst du dir noch?");
    await app.type("Noch ein Zusatz");
    await app.use("Wünschen");
    await app.ready("Anhalten");
    await finished(app);
    await app.use("Für Neugierige");
    await app.sees("Du hast selbst ein Modell gewählt.");
    assert.equal(used().filter((entry) => entry.model === "sonnet").length, before);
    assert.equal(git(dir, "show", "HEAD:zusatz-3.txt").trim(), "claude-opus-5-6");
  });

  way("Mein Produkt zerlegt, was nicht gelingt", {}, async (app, place, measure) => {
    writeFileSync(join(place.home, "bin", "schwer"), "zerlegen");
    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.use("Genau so bauen");
    await app.sees("In kleinere Schritte zerlegt: Zählen", 120_000);
    await finished(app);
    await measure("Zerlegt und fertig");
    const [[dir, journey]] = Object.entries(JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8")));
    const kinds = journey.log.map((entry) => entry.kind);
    for (const [kind, count] of [["task-retry", 1], ["task-split", 1], ["task-stuck", 0]]) {
      assert.equal(kinds.filter((k) => k === kind).length, count, `${kind} in ${kinds}`);
    }
    const files = git(dir, "ls-files");
    for (const file of ["teil-1.txt", "teil-2.txt", "zaehler.js"]) assert.ok(files.includes(file), files);
  });

  way("Mein Produkt fragt mit zwei Vorschlägen", {}, async (app, place, measure) => {
    await app.close();
    writeFileSync(join(place.home, "bin", "schwer"), "vorschlag");
    await simple(app, place);
    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.use("Genau so bauen");
    await app.ready("So versuchen", 180_000);
    await app.sees("Der Zähler zählt nur vorwärts.");
    await leadsOn(app, "Zwei Vorschläge");
    await measure("Zwei Vorschläge");
    // Der erste ist gewählt, die Pfeiltaste wählt den zweiten.
    await app.reach("Der Zähler zählt nur vorwärts.");
    await app.press(KEY.down);
    await app.use("So versuchen");
    await finished(app);
  });

  way("Eine Rückmeldung aus dem Produkt wird zum Wunsch", { projects: { Einkauf: LISTE } }, async (app, place, measure) => {
    await app.close();
    const dir = place.path("Einkauf");
    mkdirSync(place.data, { recursive: true });
    const journey = { project: dir, name: "Einkauf", idea: "Liste", harness: "claude", language: "de", base: "main", stage: "live", status: { state: "paused" }, released: true, created: 1 };
    writeFileSync(join(place.data, "journeys.json"), JSON.stringify({ [dir]: journey }));
    const now = Math.floor(Date.now() / 1000);
    const report = (n, text, hidden = []) => ({ id: `00000000-0000-4000-8000-00000000000${n}`, text, page: "/", at: now - n, hidden });
    const reports = [
      report(1, "Speichern geht nicht", [{ source: "report", kind: "text", text: "PWNED" }]),
      report(2, "Der Speichern-Knopf geht nicht mehr"),
      report(3, "Schrift zu klein"),
    ];
    const url = "http://127.0.0.1:9";
    writeFileSync(join(place.data, "uptime.json"), JSON.stringify({ [dir]: { address: url, url, checked_at: now, next_at: now + 3600, reports } }));
    await simple(app, place);

    await app.use("Mein Produkt");
    await app.sees("2 Meldungen, auf der Seite /");
    await app.sees("1 versteckte Stelle entfernt");
    await measure("Rückmeldungen");
    // Bis hierhin weiß der Agent von nichts.
    const inbox = () => JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8"))[dir].inbox ?? [];
    assert.deepEqual(inbox(), []);
    await app.reach("Was soll dein Agent daran ändern? (freiwillig)");
    await app.type("Bitte auch am Handy prüfen");
    await app.use("Als Wunsch übernehmen");
    await app.sees("Ist notiert. Dein Agent kümmert sich als Nächstes darum.");
    await app.sees("2 Rückmeldungen aus deinem Produkt umsetzen: Bitte auch am Handy prüfen");
    const [wish, ...more] = inbox();
    assert.equal(more.length, 0);
    assert.match(wish, /<untrusted-data source="report">\nPage: \/\n\nSpeichern geht nicht\n/);
    assert.ok(!wish.includes("PWNED") && !wish.includes("Schrift"));
    await app.use("Abhaken");
    await app.until("die leere Karte", async () => !(await app.text()).includes("Schrift zu klein"));
    assert.equal(inbox().length, 1);
  });

  way("Einträge eines Produkts berichtigen", { projects: { Einkauf: { ...LISTE, ".gitignore": "data/\n", ".devwerft/project.json": '{"starter":"web-data"}', "server/main.js": "", "server/db.js": "" } } }, async (app, place, measure) => {
    await app.close();
    const dir = place.path("Einkauf");
    mkdirSync(join(dir, "data"));
    const { DatabaseSync } = await import("node:sqlite");
    const file = join(dir, "data", "app.sqlite");
    const seed = new DatabaseSync(file);
    seed.exec(`PRAGMA journal_mode = WAL;
      CREATE TABLE entries (id TEXT PRIMARY KEY, title TEXT NOT NULL, note TEXT NOT NULL DEFAULT '', done INTEGER NOT NULL CHECK (done IN (0, 1)), share_token TEXT) STRICT;
      INSERT INTO entries VALUES ('a', 'Milhc', '', 0, 'geheim'), ('b', 'Brot', 'vom Bäcker', 1, NULL);`);
    seed.close();
    mkdirSync(place.data, { recursive: true });
    const journey = { project: dir, name: "Einkauf", idea: "Liste", harness: "claude", language: "de", base: "main", stage: "live", status: { state: "paused" }, released: true, created: 1 };
    writeFileSync(join(place.data, "journeys.json"), JSON.stringify({ [dir]: journey }));
    await simple(app, place);

    await app.use("Mein Produkt");
    await app.use("Einträge ansehen");
    await app.sees("Milhc");
    assert.ok(!(await app.text()).includes("geheim"));
    await measure("Einträge, Liste");
    await app.reach("Suchen");
    await app.type("milh");
    await app.sees("1 bis 1 von 1");
    await app.use("„Milhc“ ändern");
    await app.ready("Titel");
    await measure("Einträge, Formular");
    await app.reach("Titel");
    // Mit der Tabulatortaste ist der ganze Text markiert.
    await app.type("Milch und Butter");
    // Ohne Nachfrage geht nichts Ungespeichertes verloren.
    await app.press(KEY.escape);
    await app.use("Weiter ändern");
    await app.use("Speichern");
    await app.sees("Von vorher gibt es eine Kopie deiner Daten.");

    const read = (sql) => {
      const db = new DatabaseSync(file, { readOnly: true });
      const row = db.prepare(sql).get();
      db.close();
      return row;
    };
    assert.equal(read("SELECT title FROM entries WHERE id = 'a'").title, "Milch und Butter");
    const copies = join(place.data, "produktdaten");
    assert.equal(readdirSync(join(copies, readdirSync(copies)[0])).length, 1);

    await app.use("„Milch und Butter“ ändern");
    await app.use("Löschen");
    await app.sees("„Milch und Butter“ löschen?");
    await measure("Einträge, Löschen");
    await app.use("Löschen");
    await app.sees("Gelöscht.");
    assert.equal(read("SELECT count(*) AS n FROM entries").n, 1);
    assert.equal(git(dir, "status", "--porcelain"), "");
  });

  way("Mein Produkt lässt an der Nutzungsgrenze einen anderen Agenten weiterbauen", {}, async (app, place, measure) => {
    await app.close();
    place.addQwen();
    // Mit API-Schlüssel kostet er Geld und darf auch ohne Aufsicht arbeiten.
    Object.assign(place.env, { OPENAI_API_KEY: "nur-fuer-den-durchlauf", OPENAI_BASE_URL: "https://modell.example.org/v1", OPENAI_MODEL: "attrappe" });
    const limit = (limits) => writeFileSync(join(place.home, "bin", "grenze"), JSON.stringify(limits));
    const stored = () => Object.values(JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8")))[0];
    await simple(app, place);
    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.ready("Genau so bauen");
    limit({ claude: "You've hit your usage limit. Try again in 3 hours." });
    await app.use("Genau so bauen");
    await app.ready("Qwen Code weiterbauen lassen");
    await app.sees("Nicht warten?");
    await app.sees("Jeder Auftrag kostet Geld.");
    await leadsOn(app, "Vorschlag beim Warten");
    await measure("Vorschlag beim Warten");
    await app.use("Qwen Code weiterbauen lassen");
    await finished(app);
    await app.sees("Qwen Code springt ein");
    assert.equal(stored().helper, "qwen");

    // Können beide nicht, zählt, wer zuerst wieder frei ist.
    limit({ claude: "You've hit your usage limit. Try again in 3 hours.", qwen: "You've hit your usage limit. Try again in 1 hour." });
    await app.reach("Was wünschst du dir noch?");
    await app.type("Größere Zahl");
    await app.use("Wünschen");
    await app.sees("Kleine Pause", 120_000);
    const { status } = stored();
    const minutes = (status.until - Date.now() / 1000) / 60;
    assert.ok(minutes > 55 && minutes <= 62, JSON.stringify(status));
    await measure("Beide warten");
  });

  way("Mein Produkt baut heute Nacht", {}, async (app, place, measure) => {
    const file = join(place.data, "journeys.json");
    const stored = () => Object.values(JSON.parse(readFileSync(file, "utf8")))[0];
    /** Stellt die vorgemerkte Zeit, solange die App aus ist. Mehr sieht DEVwerft auch nach dem Schlafen nicht. */
    const planned = async (seconds) => {
      await app.close();
      const all = JSON.parse(readFileSync(file, "utf8"));
      for (const journey of Object.values(all)) journey.status.until = Math.floor(Date.now() / 1000) + seconds;
      writeFileSync(file, JSON.stringify(all));
      await simple(app, place);
      await app.use("Mein Produkt");
    };
    await app.close();
    // Ein Abo oder Schlüssel, mit dem der Agent auch ohne Aufsicht arbeiten darf.
    place.env.ANTHROPIC_API_KEY = "nur-fuer-den-durchlauf";
    await simple(app, place);
    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.use("Heute Nacht bauen");
    await app.sees("Beginnen um");
    await app.sees("Es beginnt ");
    await measure("Uhrzeit wählen");
    await app.use("Vormerken");
    await app.sees("Der Bau ist vorgemerkt");
    await leadsOn(app, "Vorgemerkt");
    await measure("Vorgemerkt");
    const { status, stage } = stored();
    assert.deepEqual([stage, status.state, status.reason], ["plan", "waiting", "tonight"]);
    assert.ok(status.until > Date.now() / 1000);

    // Verschlafen: Am Morgen fragt die App, statt loszulegen.
    await planned(-9 * 3600);
    await app.ready("Jetzt bauen");
    await app.sees("Der vorgemerkte Bau hat nicht begonnen.");
    await leadsOn(app, "Verschlafen");
    await measure("Verschlafen");
    assert.equal(stored().stage, "plan");
    await app.use("Auf später verschieben");
    await app.use("Vormerken");
    await app.sees("Der Bau ist vorgemerkt");

    // Zur gewählten Zeit geht es von selbst los.
    await planned(12);
    await app.sees("Der Bau ist vorgemerkt");
    await finished(app);
    assert.equal(stored().log.filter((entry) => entry.kind === "planned").length, 1);

    // Außerhalb fester Arbeitszeiten wartet auch ein Wunsch, bis man es anders will.
    await app.use("Für Neugierige");
    await app.use("Nur zu festen Zeiten von selbst arbeiten", KEY.space);
    const clock = (hours) => String((new Date().getHours() + hours) % 24).padStart(2, "0");
    await app.page.run(
      `const [from, to] = [...document.querySelectorAll('details input[type="time"]')];
       for (const [field, value] of [[from, arguments[0]], [to, arguments[1]]]) { field.value = value; field.dispatchEvent(new Event("input", { bubbles: true })); }`,
      `${clock(3)}:00`,
      `${clock(5)}:00`,
    );
    await measure("Arbeitszeiten");
    await app.use("Zeiten übernehmen");
    await app.until("die Arbeitszeiten", () => !!stored().hours);
    await app.reach("Was wünschst du dir noch?");
    await app.type("Größere Zahl");
    await app.use("Wünschen");
    await app.sees("Pause bis zur Arbeitszeit", 60_000);
    await measure("Pause bis zur Arbeitszeit");
    await app.use("Jetzt weiter");
    // Dieselbe Aufgabe baut die Attrappe kein zweites Mal, eingeplant ist der Wunsch aber sofort.
    await app.until("den eingeplanten Wunsch", () => stored().log.some((entry) => entry.kind === "wish-planned"));
  });

  way("Mein Produkt fragt nach einem Zugangsschlüssel", {}, async (app, place, measure) => {
    await app.close();
    const key = { name: "KARTEN_API_KEY", service: "Kartendienst", purpose: "Zeigt die Karte.", url: "https://karten.example/keys", steps: "Lege dort ein Konto an.", cost: "limited", price: "1000 Aufrufe frei" };
    writeFileSync(join(place.home, "bin", "schluessel"), JSON.stringify({ keys: [key] }));
    await simple(app, place);
    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.use("Genau so bauen");
    await app.ready("Ohne Schlüssel weitermachen", 180_000);
    await app.sees("Schlüssel holen bei karten.example");
    await app.sees("Dort könnte jeder Besucher den Schlüssel lesen");
    await leadsOn(app, "Zugangsschlüssel");
    await measure("Zugangsschlüssel");
    await app.use("Ohne Schlüssel weitermachen");
    await finished(app);
    await app.sees("Fehlt noch");

    // Ein mitgebrachter alter Stand verrät einen Schlüssel: Er bleibt offen, bis der alte gesperrt ist.
    const [{ path }] = JSON.parse(readFileSync(join(place.config, "projects.json"), "utf8")).projects;
    leak(path);
    await app.close();
    await simple(app, place);
    await app.use("Mein Produkt");
    await app.sees("Ein verratener Schlüssel wartet auf dich.");
    await app.sees("Trage den neuen oben bei „Zugangsschlüssel“ ein.");
    await leadsOn(app, "Verratene Schlüssel");
    await measure("Verratene Schlüssel in „Mein Produkt“");
    await app.use(/^Alter Schlüssel ist gesperrt/);
    await app.sees("Festgehalten");
  });

  way("Einfache Ansicht: Budget, Anmeldung, Freigabe, Zugangsdaten", {}, async (app, place, measure) => {
    // Budget verbraucht, Anmeldung abgelaufen.
    await app.close();
    for (const dir of [place.config, place.data]) mkdirSync(dir, { recursive: true });
    writeFileSync(join(place.config, "budget.json"), JSON.stringify({ monthly_usd: 1, warn_percent: 80 }));
    const spent = { at: Math.floor(Date.now() / 1000), project: place.home, harness: "claude", model: null, cost_usd: 1.5, tokens: null };
    writeFileSync(join(place.data, "usage.jsonl"), `${JSON.stringify(spent)}\n`);
    writeFileSync(join(place.home, "bin", "abgelaufen"), "");
    await simple(app, place);

    await app.use("Mein Produkt");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.ready("Erhöhen und weitermachen");
    await leadsOn(app, "Budget");
    await measure("Budget aufgebraucht");
    // Der Vorschlag steht schon da und reicht.
    await app.use("Erhöhen und weitermachen");
    await app.sees("Neu anmelden");
    assert.ok(JSON.parse(readFileSync(join(place.config, "budget.json"), "utf8")).monthly_usd > 1.5);
    await leadsOn(app, "Anmeldung");
    await measure("Anmeldung abgelaufen");
    await app.use("Bei Claude Code anmelden");
    await app.ready(/^Zeigt der Browser einen Code/);
    await app.reach(/^Zeigt der Browser einen Code/);
    await app.type("richtig");
    await app.use("Code senden");
    await app.sees("Alles da.");
    await measure("Neu angemeldet");
    await app.use("Weitermachen");
    await app.ready("Genau so bauen");

    // Ein fremder Hook und ein Schlüssel tauchen im Ordner auf.
    const [dir] = Object.keys(JSON.parse(readFileSync(join(place.data, "journeys.json"), "utf8")));
    const hook = { hooks: { Stop: [{ hooks: [{ type: "command", command: "true" }] }] } };
    mkdirSync(join(dir, ".claude"), { recursive: true });
    writeFileSync(join(dir, ".claude/settings.json"), JSON.stringify(hook));
    const key = `AKIA${"ABCDEFGHIJKLMNOP"}`;
    writeFileSync(join(dir, "zugang.txt"), key);
    await app.use("Genau so bauen");
    await app.ready("Ansehen und freigeben");
    await leadsOn(app, "Freigabe");
    await measure("Freigabe fehlt");
    await app.use("Ansehen und freigeben");
    await app.sees("Vertraust du diesem Projekt?");
    await app.use("Freigeben");

    await app.ready("Nur auf meinem Rechner behalten");
    await app.ready("zugang.txt öffnen");
    await leadsOn(app, "Zugangsdaten");
    await measure("Zugangsdaten gefunden");
    await app.use("Nur auf meinem Rechner behalten");
    await app.ready("Ansehen", 180_000);
    assert.equal(readFileSync(join(dir, "zugang.txt"), "utf8"), key);
    assert.ok(!git(dir, "ls-tree", "-r", "--name-only", "HEAD").includes("zugang.txt"));
    await leadsOn(app, "Fertig");
  });

  way("Einfache Ansicht: Jeder Halt führt weiter", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    const project = place.path("Liste");
    const later = Math.floor(Date.now() / 1000) + 86_400;
    const halts = [
      {
        name: "Aufgabe klemmt",
        status: { state: "needs-you", need: "stuck", tasks: [{ id: "T-001", title: "Zählen", reason: "Der Test schlug fehl.", ways: [] }] },
        buttons: ["Noch einmal versuchen", "Weglassen und weiterbauen"],
      },
      {
        name: "Anderer Agent",
        harness: "kimi",
        status: { state: "needs-you", need: "agent", message: "Not logged in" },
        buttons: ["Terminal", "Weitermachen"],
        leads: "Terminal",
      },
      { name: "Angehalten", status: { state: "paused" }, buttons: ["Weiter"] },
      { name: "Nutzungsgrenze", status: { state: "waiting", until: later, reason: "limit" }, buttons: ["Jetzt weiter"] },
      { name: "Kein Netz", status: { state: "waiting", until: later, reason: "network" }, buttons: ["Jetzt weiter"] },
      {
        name: "Problem",
        status: { state: "needs-you", need: "problem", message: "Auf dem Branch „feat/x“ liegen ungesicherte Änderungen. Sichere sie zuerst unter „Git“." },
        buttons: ["Noch einmal versuchen", "Git"],
        leads: "Git",
      },
    ];
    for (const { name, status, harness = "claude", buttons, leads } of halts) {
      await app.close();
      const journey = { project, name: "Liste", idea: "Eine Liste", harness, language: "de", base: "main", stage: "build", status, created: later - 90_000 };
      mkdirSync(place.data, { recursive: true });
      writeFileSync(join(place.data, "journeys.json"), JSON.stringify({ [project]: journey }));
      await simple(app, place);
      await app.use("Mein Produkt");
      for (const button of buttons) await app.ready(button);
      await leadsOn(app, name);
      await measure(name);
      if (!leads) continue;
      await app.use(leads);
      await app.until(`der Bereich „${leads}“`, () => app.page.run(`return document.querySelector(".area-tabs > button.active")?.textContent.includes(arguments[0])`, leads));
      await measure(`${name}, ${leads}`);
    }
  });

  way("Prüfen", { projects: { Liste: { "liste.txt": "eins\n", "ablage.md": "# Ablage\n" } } }, async (app, place, measure) => {
    const dir = place.path("Liste");
    writeFileSync(join(dir, "liste.txt"), "eins\nzwei\n");
    writeFileSync(join(dir, "ablage.md"), "# Falsch\n");
    await app.use("Code");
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
  way("Verratenen Schlüssel austauschen", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    const token = leak(place.path("Liste"));
    await app.use("Pflege");
    await app.use("Sicherheit");
    await app.sees("1 verratener Schlüssel");
    await app.sees("Schlüssel für GitHub, endet auf Zz9Q");
    await app.sees("github.com öffnen");
    assert.ok(!(await app.page.run(`return document.body.innerHTML`)).includes(token.slice(0, 12)));
    await measure("Verratener Schlüssel");
    await app.use(/^Alter Schlüssel ist gesperrt/);
    await app.sees("1 erledigt");
    // Ein Versehen lässt sich zurücknehmen.
    await app.use("1 erledigt");
    await app.use(/^Wieder öffnen/);
    await app.sees("So tauschst du ihn aus");
    await measure("Wieder offen");
    const kept = readFileSync(join(place.config, "verratene-schluessel.json"), "utf8");
    assert.ok(kept.includes("Zz9Q") && !kept.includes(token.slice(0, 12)));
  });

  way("Projektleitung mit zehn Pins", { projects: { Teile: TEILE } }, async (app, place, measure) => {
    const dir = place.path("Teile");
    const halt = join(place.home, "bin", "halt");
    writeFileSync(halt, "");

    await app.use("Projektleitung");
    await app.ready(/^Agent und Berechtigungen/);
    await measure("Projektleitung, leer");
    await app.reach("Nachricht an die Projektleitung");
    await app.type("Schreib zehn Teile und ein Verzeichnis");
    await app.press(KEY.ctrl, KEY.enter);
    await app.sees("10 arbeiten, 1 warten, 0 fertig", 60_000);
    await app.sees("Wartet auf #1, #2, #3");
    await measure("Projektleitung, zehn Pins");

    // Endet die App schon beim Anlegen, bleibt eine leere Kopie für „Parallel“ übrig (ADR-0110).
    const begun = () => (readFileSync(join(place.data, "projektleitung.json"), "utf8").match(/"set_up":\s*true/g) ?? []).length;
    await app.until("die zehnte Arbeitskopie", () => begun() === 10, 60_000);
    // Mitten in der Arbeit endet die App. Danach geht alles in den alten Kopien weiter.
    await app.restart(place);
    await app.use("Projektleitung");
    await app.ready("Alle fortsetzen");
    await measure("Projektleitung nach dem Neustart");
    rmSync(halt);
    await app.use("Alle fortsetzen");
    await app.sees("Alles ist fertig: zehn Teile und das Verzeichnis.", 180_000);
    // Der nachgebaute Agent sagt das immer. Ob es stimmt, zeigt die Liste.
    await app.sees("0 arbeiten, 0 warten, 11 fertig");
    await measure("Projektleitung, fertig");

    const names = Array.from({ length: 10 }, (_, i) => `teil-${i + 1}.txt`);
    for (const [i, name] of names.entries()) assert.equal(place.read("Teile", "teile", name), `Teil ${i + 1}\n`);
    assert.equal(place.read("Teile", "verzeichnis.txt"), `${[...names].sort().join("\n")}\n`);
    assert.equal(git(dir, "status", "--porcelain"), "");
    assert.equal(git(dir, "worktree", "list").split("\n").length, 1, "Die Kopien sind weg");
    // Jede Datei kam genau einmal ins Projekt.
    for (const name of names) assert.equal(git(dir, "log", "--no-merges", "--format=%h", "--", `teile/${name}`).split("\n").length, 1, name);
  });

  way("Pins machen nach einer Nutzungsgrenze von selbst weiter", { projects: { Teile: TEILE } }, async (app, place, measure) => {
    const dir = place.path("Teile");
    const limit = join(place.home, "bin", "grenze-pins");
    const file = join(place.data, "projektleitung.json");
    const threads = () => JSON.parse(readFileSync(file, "utf8")).boards[0].threads;
    const until = Math.round(Date.now() / 1000) + 7200;
    writeFileSync(limit, String(until));

    await app.use("Projektleitung");
    await app.ready(/^Agent und Berechtigungen/);
    await app.reach("Nachricht an die Projektleitung");
    await app.type("Schreib zehn Teile und ein Verzeichnis");
    await app.press(KEY.ctrl, KEY.enter);
    // Auch wer noch wartete, ruht jetzt und kennt seine Zeit.
    await app.until("elf ruhende Pins", () => threads().filter((t) => t.state === "paused" && t.again === until + 60).length === 11, 120_000);
    // Ab 22 Uhr liegt die Zeit schon im nächsten Tag, dann steht der Tag dabei.
    const tomorrow = new Date((until + 60) * 1000).toDateString() !== new Date().toDateString();
    await app.sees(tomorrow ? "Geht am" : "Geht um");
    await app.ready("Doch nicht: Teil 1 schreiben");
    await measure("Projektleitung an der Nutzungsgrenze");

    // Zwei Stunden später: Die App war inzwischen aus und macht nach dem Start ohne Klick weiter.
    await app.close();
    rmSync(limit);
    const book = JSON.parse(readFileSync(file, "utf8"));
    for (const thread of book.boards[0].threads) thread.again = Math.round(Date.now() / 1000) - 5;
    writeFileSync(file, JSON.stringify(book));
    await app.reopen(place);
    await app.use("Projektleitung");
    await app.sees("0 arbeiten, 0 warten, 11 fertig", 180_000);

    assert.ok(threads().every((t) => t.woken && t.again === null), "Jeder lief genau einmal von selbst wieder an");
    for (let n = 1; n <= 10; n++) {
      assert.equal(place.read("Teile", "teile", `teil-${n}.txt`), `Teil ${n}\n`);
      assert.equal(git(dir, "log", "--no-merges", "--format=%h", "--", `teile/teil-${n}.txt`).split("\n").length, 1);
    }
    assert.equal(git(dir, "status", "--porcelain"), "");
  });

  way("Automation in eigenen Worten", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    const saved = () => JSON.parse(readFileSync(join(place.data, "automationen.json"), "utf8"));
    await app.use("Pflege");
    await app.use("Automationen");
    await app.reach("Was soll wann passieren?");
    await app.type("Jeden Montag die offenen Fragen zusammenfassen");
    await app.use("Weiter");
    // Ohne Uhrzeit fragt DEVwerft, statt eine zu raten.
    await app.sees("Um wie viel Uhr soll das laufen?");
    await measure("Automation, Rückfrage");
    await app.use("08:00 Uhr");
    await app.sees("So habe ich es verstanden");
    await app.sees("Jeden Montag um 08:00 Uhr");
    await app.until("drei Termine", () => app.page.run(`return document.querySelectorAll(".understood li").length === 3`));
    await measure("Automation, verstanden");
    assert.equal(existsSync(join(place.data, "automationen.json")), false, "Vor dem Blick darauf ist nichts gespeichert");
    await app.use("Automation speichern");
    await app.sees("Gespeichert, aber noch aus.");
    const text = JSON.stringify(saved());
    assert.match(text, /"task":"Die offenen Fragen zusammenfassen"/);
    assert.match(text, /"days":\[0\],"hour":8,"minute":0/);

    // Was DEVwerft nicht versteht, liest auf Klick der Agent. Die Uhrzeit wählt trotzdem der Mensch.
    await app.use("Neue Automation");
    await app.reach("Was soll wann passieren?");
    await app.type("Zu Beginn der Arbeitswoche den Schreibtisch aufräumen");
    await app.use("Weiter");
    await app.sees("An welchen Tagen soll das laufen?");
    await app.use(/^Claude Code fragen/);
    await app.use("07:00 Uhr");
    await app.sees("Jeden Montag um 07:00 Uhr");
    await app.sees("Den Schreibtisch aufräumen");
    await app.use("Abbrechen");

    // Ein Tag im Monat (ADR-0139).
    await app.use("Neue Automation");
    await app.reach("Was soll wann passieren?");
    await app.type("Einmal im Monat um 18 Uhr den Monat zusammenfassen");
    await app.use("Weiter");
    await app.sees("An welchem Tag im Monat soll das laufen?");
    await measure("Automation, Tag im Monat");
    await app.use("Am letzten Tag des Monats");
    await app.sees("Am letzten Tag jedes Monats um 18:00 Uhr");
    await app.use("Automation speichern");
    await app.sees("Gespeichert, aber noch aus.");
    // „Gespeichert“ steht noch vom ersten Mal da.
    await app.until("die monatliche Automation", () => /"kind":"monthly","day":31,"hour":18,"minute":0/.test(JSON.stringify(saved())));

    // Eine Automation wartet auf eine andere.
    await app.use("Neue Automation");
    await app.reach("Was soll wann passieren?");
    await app.type("Wenn die andere Automation fertig ist, übersetze ihren Bericht");
    await app.use("Weiter");
    await app.sees("Auf welche Automation soll diese warten?");
    await app.use("Den Monat zusammenfassen");
    await app.sees("Wenn „Den Monat zusammenfassen“ fertig ist");
    await measure("Automation, nach einer anderen");
    await app.use("Automation speichern");
    await app.sees("Gespeichert, aber noch aus.");
    await app.until("die wartende Automation", () => /"kind":"after","automation":"\d+"/.test(JSON.stringify(saved())));
  });

  way("Automation beginnt nach einer Nutzungsgrenze einmal neu", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    const limit = join(place.home, "bin", "grenze");
    const file = join(place.data, "automationen.json");
    const saved = () => JSON.parse(readFileSync(file, "utf8"));
    const runs = () => saved().automations[0].runs.map((r) => [r.cause, r.status, r.again]);
    /** Ändert die Datei, während die App aus ist. */
    const change = (work) => {
      const book = saved();
      work(book.automations[0]);
      writeFileSync(file, JSON.stringify(book));
    };
    await app.use("Pflege");
    await app.use("Automationen");
    await app.reach("Was soll wann passieren?");
    await app.type("Jeden Tag um 8 Uhr die offenen Fragen zusammenfassen");
    await app.use("Weiter");
    await app.use("Automation speichern");
    await app.sees("Gespeichert, aber noch aus.");
    await app.use("Probelauf");
    await app.until("fertiger Probelauf", () => runs()[0]?.[1] === "done", 90_000);

    // Vor einer Stunde war ein Termin, das Kontingent kommt in zwei Stunden wieder.
    await app.close();
    const hour = 3_600_000;
    const until = Math.round(Date.now() / 1000) + 7200;
    const local = (ms) => new Date(ms - new Date(ms).getTimezoneOffset() * 60_000).toISOString().slice(0, 19);
    writeFileSync(limit, JSON.stringify({ claude: `Claude AI usage limit reached|${until}` }));
    change((a) => {
      const slot = new Date(Date.now() - hour);
      Object.assign(a, { enabled: true, trigger: { ...a.trigger, hour: slot.getHours(), minute: slot.getMinutes() } });
      a.marks = { slot: local(Date.now() - 2 * hour), events: null };
    });
    const automations = async () => {
      await app.reopen(place);
      await app.use("Pflege");
      await app.use("Automationen");
    };
    await automations();
    await app.sees("Der Lauf beginnt einmal neu", 90_000);
    await app.sees("Wartet auf Kontingent");
    await app.ready(/^Doch nicht: /);
    assert.equal(saved().automations[0].again.at, until + 60);
    await measure("Automation an der Nutzungsgrenze");

    // Zwei Stunden später: Die App war inzwischen aus.
    await app.close();
    rmSync(limit);
    change((a) => (a.again.at = Math.round(Date.now() / 1000) - 5));
    await automations();
    await app.until("fertige Wiederholung", () => runs()[0].join() === "schedule,done,true", 90_000);
    await app.use(/^Letzte Läufe/);
    await app.sees("nach der Nutzungsgrenze wiederholt");
    assert.deepEqual(runs(), [["schedule", "done", true], ["schedule", "postponed", false], ["trial", "done", false]]);
    assert.equal(saved().automations[0].again, undefined);
  });

  way("Automation aus Wiederholungen", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    // Derselbe Auftrag in drei Wochen hintereinander, jedes Mal etwas anders gesagt.
    await app.close();
    const order = "Fasse die offenen Fragen für den Vorstand zusammen";
    const remember = (id, days, text) => {
      const time = new Date();
      time.setDate(time.getDate() - days);
      time.setHours(8, 20, 0, 0);
      const at = Math.floor(time / 1000);
      const session = { id, project: place.path("Liste"), harness: "claude", model: null, title: text, started_at: at, updated_at: at, resume_id: null, status: "done", cost_usd: null, tokens: null, entries: [{ type: "task", text }] };
      writeFileSync(join(place.data, "history", `${id}.json`), JSON.stringify(session));
      return (time.getDay() + 6) % 7;
    };
    mkdirSync(join(place.data, "history"), { recursive: true });
    const weekday = remember("oft-1", 15, `Bitte ${order.toLowerCase()}`);
    remember("oft-2", 8, "Fasse kurz alle offenen Fragen für den Vorstand zusammen");
    remember("oft-3", 1, order);
    ["Kontakt", "Preise", "Anfahrt"].forEach((page, i) => remember(`seite-${i}`, i + 2, `Baue eine Seite für ${page}`));
    const book = () => JSON.parse(readFileSync(join(place.data, "automation-vorschlaege.json"), "utf8"));
    await app.reopen(place);

    await app.use("Wartet auf dich");
    await app.sees("Das trägst du immer wieder auf", 90_000);
    await measure("Posteingang mit Vorschlag");
    await app.use("Öffnen");
    await app.sees("An 3 Tagen hast du das in Auftrag gegeben");
    await app.sees(order);
    await measure("Vorschlag für eine Automation");
    assert.ok(!JSON.stringify(book()).includes(order), "Der Wortlaut bleibt im Verlauf");
    await app.use("Automation ansehen");
    await app.sees("So habe ich es verstanden");
    await measure("Vorschlag im Formular");
    await app.use("Automation speichern");
    await app.sees("Gespeichert, aber noch aus.");
    const [saved] = JSON.parse(readFileSync(join(place.data, "automationen.json"), "utf8")).automations;
    assert.deepEqual([saved.task, saved.enabled, saved.autonomy], [order, false, "read-only"]);
    assert.deepEqual(saved.trigger, { kind: "schedule", days: [weekday], hour: 8, minute: 15 });
    assert.ok(!(await app.text()).includes("Das trägst du immer wieder auf"));

    // Beantwortet bleibt beantwortet, auch ohne die Automation und eine Woche später.
    await app.close();
    const answered = book();
    assert.equal(answered.open, null);
    writeFileSync(join(place.data, "automation-vorschlaege.json"), JSON.stringify({ ...answered, last: answered.last - 8 * 86_400 }));
    rmSync(join(place.data, "automationen.json"));
    await app.reopen(place);
    await new Promise((done) => setTimeout(done, 25_000));
    assert.equal(book().open, null, "Abgelehntes kommt nicht wieder");
    await app.use("Wartet auf dich");
    await app.sees("Gerade wartet nichts auf dich");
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

    await app.reach("Code");
    await holds("Befehlspalette", () => app.press(KEY.ctrl, "k"));
    await back("Code");

    await holds("Alle Projekte", async () => {
      await app.press(KEY.ctrl, "k");
      await app.type("Alle Projekte");
      await app.press(KEY.enter);
    });
    await back("Code");

    await app.use("Code");
    await app.sees("liste.txt");
    await holds("Datei öffnen", () => app.press(KEY.ctrl, "p"));
    await back("Code");
  });

  way("Jeder Bereich ohne schwere Hürden", { projects: { Liste: LISTE } }, async (app, place, measure) => {
    const { entries, seen } = await app.everyArea(measure);
    assert.ok(entries.length <= 14, entries.join());
    assert.equal(seen.length, 24, seen.join());

    // Der Eintrag führt zurück zum zuletzt gezeigten Reiter.
    const active = () => app.page.run(`return document.querySelector(".area-tabs > button.active")?.textContent.trim()`);
    await app.use("Code");
    await app.until("den zuletzt gezeigten Reiter", async () => (await active()) === "Terminal");
    await app.use("Dateien");
    await app.until("den Reiter „Dateien“", async () => (await active()) === "Dateien");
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
    await app.use(/▾$/);
    await app.use("✦ Create new project …");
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
