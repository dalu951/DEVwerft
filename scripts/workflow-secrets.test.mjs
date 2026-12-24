// Secrets gehören in den einzelnen Schritt, nie in die Umgebung eines Jobs oder Workflows:
// Dort sähe sie jeder Schritt, auch `npm ci` mit Skripten fremder Pakete.

import { readdirSync, readFileSync } from "node:fs";
import { expect, test } from "vitest";

const folder = new URL("../.github/workflows/", import.meta.url);
const files = readdirSync(folder).filter((name) => /\.ya?ml$/.test(name));
const read = (name) => readFileSync(new URL(name, folder), "utf8");

/** Zeilen mit einem Secret, die in keinem Schritt stehen. */
export function outsideSteps(text) {
  const found = [];
  let steps = false;
  for (const line of text.split(/\r?\n/)) {
    if (/^\s*(#|$)/.test(line)) continue;
    const indent = line.search(/\S/);
    if (indent <= 4) steps = /^ {4}steps:/.test(line);
    if (!steps && /\bsecrets\b/.test(line)) found.push(line.trim());
  }
  return found;
}

/** Namen der Schritte, die den Inhalt des Secrets bekommen (nicht nur, ob es da ist). */
function stepsWith(text, secret) {
  return text
    .split(/^ {6}- /m)
    .filter((step) => step.includes(`\${{ secrets.${secret} }}`))
    .map((step) => step.match(/^name: (.*)$/m)?.[1]);
}

test("erkennt ein Secret in der Umgebung eines Jobs", () => {
  const job = "jobs:\n  a:\n    env:\n      KEY: ${{ secrets.KEY }}\n    steps:\n      - run: x\n";
  expect(outsideSteps(job)).toEqual(["KEY: ${{ secrets.KEY }}"]);
  const step = "jobs:\n  a:\n    steps:\n      - run: x\n        env:\n          KEY: ${{ secrets.KEY }}\n";
  expect(outsideSteps(step)).toEqual([]);
});

test.each(files)("%s gibt Secrets nur an einzelne Schritte", (name) => {
  expect(outsideSteps(read(name))).toEqual([]);
});

test("den Schlüssel für App-Updates bekommt nur der Schritt, der signiert", () => {
  const text = read("release.yml");
  for (const secret of ["TAURI_SIGNING_PRIVATE_KEY", "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"]) {
    expect(stepsWith(text, secret)).toEqual(["Bauen, signieren und hochladen"]);
  }
});
