// Vom leeren Rechner bis „Genau so bauen“ (ADR-0104): kein Git, kein Node.js, kein Agent,
// keine Anmeldung. Jeder Schritt geht in der App, ohne Neustart und nur mit der Tastatur.
import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { App, KEY } from "./app.mjs";
import { emptyMachine } from "./leer.mjs";

/** Erreicht die App die echten Programme dieses Rechners, darf der Durchlauf nichts installieren. */
async function sealed(app) {
  const { parts, agents } = JSON.parse(await app.page.runAsync(`const done = arguments[0];
    window.__TAURI_INTERNALS__.invoke("toolbox_overview").then((o) => done(JSON.stringify(o)));`));
  assert.deepEqual(parts.map((p) => p.condition), ["missing", "missing"]);
  assert.deepEqual(agents.filter((a) => a.installed), []);
}

function way(name, options, walk) {
  test(name, { timeout: 480_000 }, async () => {
    const place = await emptyMachine(options);
    let app;
    try {
      app = await App.start(place, { fresh: true });
      const barriers = [];
      const measure = async (where) => {
        barriers.push(...(await app.barriers(where)));
        assert.doesNotMatch(await app.text(), /os error/, where);
      };
      await sealed(app);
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

describe("Leerer Rechner", { concurrency: 1 }, () => {
  way("Bis zur ersten Idee", {}, async (app, place, measure) => {
    await app.use("Deutsch");
    await app.use("Weiter");
    await app.sees("Was noch fehlt");
    await app.sees("Welche KI soll für dich arbeiten?");
    await measure("Was noch fehlt");
    await app.use("Für mich installieren");
    await app.sees("DEVwerft", 5_000);
    // Git und Node.js laden und auspacken, dann npm.
    await app.until(
      "die Anmeldung",
      async () => {
        const text = await app.text();
        assert.ok(!(await app.page.run(`return !!document.querySelector('.start [role="alert"]')`)), text);
        return text.includes("Bei Claude Code anmelden");
      },
      300_000,
    );
    await measure("Installiert, nicht angemeldet");

    await app.use("Bei Claude Code anmelden");
    await app.sees("Bestätige die Anmeldung im Browser");
    await measure("Anmeldung läuft");
    // Ein falscher Code nennt den nächsten Schritt.
    await app.reach(/^Zeigt der Browser einen Code/);
    await app.type("falsch");
    await app.press(KEY.enter);
    await app.sees("Die Anmeldung wurde nicht abgeschlossen");
    await app.use("Bei Claude Code anmelden");
    await app.ready(/^Zeigt der Browser einen Code/);
    await app.reach(/^Zeigt der Browser einen Code/);
    await app.type("richtig");
    await app.use("Code senden");
    await app.sees("Alles da. Du kannst loslegen.");
    await measure("Alles da");

    await app.use("Weiter");
    await app.use(/^Ich habe eine Idee/);
    await app.ready("Deine Idee");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.use("Los geht's");
    await app.ready("Genau so bauen");
    await measure("Bild vom Produkt");
  });

  way("Ohne Internet", { online: false }, async (app, place, measure) => {
    await app.use("Deutsch");
    await app.use("Weiter");
    await app.use("Für mich installieren");
    await app.sees("DEVwerft erreicht das Internet nicht. Prüfe deine Verbindung und versuch es noch einmal.");
    await app.ready("Für mich installieren");
    await app.ready("Git");
    await measure("Ohne Internet");

    // Auch ohne die Ersteinrichtung führt „Mein Produkt“ zum nächsten Schritt.
    await app.use("Weiter");
    await app.use(/^Ich habe eine Idee/);
    await app.ready("Deine Idee");
    await app.reach("Deine Idee");
    await app.type("Ein Zähler");
    await app.sees("Erst fehlt noch etwas");
    await app.ready("Für mich installieren");
    assert.ok(await app.page.run(`return [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Los geht's").disabled`));
    await measure("Mein Produkt, es fehlt noch etwas");
  });
});
