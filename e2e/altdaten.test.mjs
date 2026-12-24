// Öffnet die Daten jeder veröffentlichten Fassung mit der gebauten App (ADR-0105).
// Sie stammen von der alten Fassung selbst, siehe altdaten/fuellen.mjs.
import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { App } from "./app.mjs";
import { VERSIONS, unpack } from "./altdaten/ordner.mjs";
import { everything, settings } from "./altdaten/pruefen.mjs";

describe("Daten älterer Fassungen", { concurrency: process.platform === "win32" ? 1 : 3 }, () => {
  test("mindestens eine Fassung liegt bereit", () => assert.ok(VERSIONS.length));

  for (const version of VERSIONS) {
    test(`Update von ${version}`, { timeout: 240_000 }, async () => {
      const place = unpack(version);
      const app = new App();
      try {
        // Der Agent war mitten im Bauen, als die alte App endete.
        place.release();
        await app.open(place);
        // Die Projekte in der Vorlage gehören zu einem Rechner mit Linux.
        await (process.platform === "linux" ? everything : settings)(app, place);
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
