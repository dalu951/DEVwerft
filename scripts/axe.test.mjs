import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

// Der Kern bettet axe-core ein (ADR-0072). Nach einer Aktualisierung kopieren:
// cp node_modules/axe-core/axe.min.js crates/devwerft-core/src/trial/axe/
it("die eingebettete Datei entspricht der Version aus package.json", () => {
  const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
  expect(read("crates/devwerft-core/src/trial/axe/axe.min.js") === read("node_modules/axe-core/axe.min.js")).toBe(true);
});
