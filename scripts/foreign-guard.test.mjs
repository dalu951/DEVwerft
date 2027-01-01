// Fremde Texte dürfen nur bereinigt in Aufträge (ADR-0046). Dieser Test kennt
// jede Stelle, an der ein Auftrag an einen Agenten entsteht. Schlägt er an:
// Prüfen, ob dort Texte von Dritten hineinkommen (Issues, Pull Requests,
// Kommentare, Protokolle, Notizen). Wenn ja, `devwerft_core::foreign` nutzen und
// den Weg in crates/devwerft-core/tests/foreign.rs aufnehmen. Dann hier eintragen.
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const KNOWN = [
  "crates/devwerft-core/src/automation/work.rs", // Issues, Kommentare, CI: foreign
  "crates/devwerft-core/src/ciwatch/repair.rs", // CI-Protokolle: foreign
  "crates/devwerft-core/src/evals/agent.rs", // eigene Übungsaufgaben
  "crates/devwerft-core/src/explain/mod.rs", // Fragen eines Agenten: foreign
  "crates/devwerft-core/src/flow/agent.rs", // reicht fertige Aufträge weiter
  "crates/devwerft-core/src/flow/engine.rs", // Issues: foreign
  "crates/devwerft-core/src/journey/thrift.rs", // Aufträge der Werkstatt, Berichte der Agenten: foreign
  "crates/devwerft-core/src/journey/workshop.rs", // Worte des Nutzers
  "crates/devwerft-core/src/lead/plan.rs", // Worte des Nutzers und Berichte eigener Threads
  "crates/devwerft-core/src/research/engine.rs", // Issues und Wissen: foreign
  "crates/devwerft-core/src/review/run.rs", // Pull Requests: foreign
  "crates/devwerft-core/src/upgrade/run.rs", // Umstiegsanleitungen: foreign
  "src-tauri/src/commands/ideas.rs", // Commits: foreign
  "src-tauri/src/commands/sessions.rs", // eingereihte Worte des Nutzers
];

const rustFiles = (dir) =>
  readdirSync(join(root, dir), { recursive: true })
    .map((name) => join(root, dir, String(name)))
    .filter((path) => path.endsWith(".rs"));

it("Aufträge an Agenten entstehen nur an bekannten Stellen", () => {
  const found = [...rustFiles("crates/devwerft-core/src"), ...rustFiles("src-tauri/src")]
    .filter((path) => /(?<!struct )\b(AgentStep|SessionRequest) \{/.test(readFileSync(path, "utf8")))
    .map((path) => relative(root, path).replaceAll("\\", "/"));
  expect(found.sort()).toEqual(KNOWN);
});
