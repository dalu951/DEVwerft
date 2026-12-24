// Jede veröffentlichte Fassung legt ihren Datenordner ab, damit neue Fassungen ihn in der CI öffnen
// (ADR-0105). Wie das geht, steht in docs/release.md unter „Nach dem Release“.

import { existsSync, readFileSync } from "node:fs";
import { expect, test } from "vitest";

const root = new URL("../", import.meta.url);
const read = (path) => readFileSync(new URL(path, root), "utf8");

/** Fassungen ohne Datenordner: Vor 0.1.1 kannte noch niemand die App, 0.1.2 erschien nie. */
const WITHOUT = ["0.1.0", "0.1.2"];

/** Fassungen aus dem Änderungsprotokoll, die älter sind als `current`. */
export function released(changelog, current) {
  const all = [...changelog.matchAll(/^## \[(\d+\.\d+\.\d+)\]/gm)].map((match) => match[1]);
  return all.filter((version) => version.localeCompare(current, "en", { numeric: true }) < 0);
}

test("ältere Fassungen werden am Protokoll erkannt", () => {
  const changelog = "## [0.10.0] – in Vorbereitung\n## [0.9.0] – 1.1.2027\n## [0.1.1] – 23.12.2026\n";
  expect(released(changelog, "0.10.0")).toEqual(["0.9.0", "0.1.1"]);
  expect(released(changelog, "0.9.0")).toEqual(["0.1.1"]);
});

test("jede veröffentlichte Fassung hat einen Datenordner", () => {
  const { version } = JSON.parse(read("package.json"));
  const missing = released(read("CHANGELOG.md"), version)
    .filter((old) => !WITHOUT.includes(old))
    .filter((old) => !["config/projects.json", "data/journeys.json", "rest.tar.gz"].every((file) => existsSync(new URL(`e2e/altdaten/${old}/${file}`, root))));
  expect(missing, "docs/release.md, Abschnitt „Nach dem Release“").toEqual([]);
});
