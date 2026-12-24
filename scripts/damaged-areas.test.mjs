// Der Hinweis auf beschädigte Dateien nennt den Bereich, nicht den Dateinamen (ADR-0105).
// Schlägt der Test an: die neue Zustandsdatei in src/lib/damaged.ts eintragen.
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { expect, it } from "vitest";
import { AREAS } from "../src/lib/damaged";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri/src");
/** Keine Zustandsdateien der App. */
const OTHER = ["conf.json", "latest.json", "vor-dem-einspielen.json"];

it("jede Zustandsdatei der App hat einen Namen in der Oberfläche", () => {
  const names = readdirSync(root, { recursive: true })
    .map(String)
    .filter((name) => name.endsWith(".rs"))
    .flatMap((name) => [...readFileSync(join(root, name), "utf8").matchAll(/"([\w-]+\.json)"/g)].map((m) => m[1]));
  expect(names.length).toBeGreaterThan(25);
  expect([...new Set(names)].filter((name) => !(name in AREAS) && !OTHER.includes(name))).toEqual([]);
});
