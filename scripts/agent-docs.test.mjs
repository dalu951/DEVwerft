// Hält den Einstieg für Coding-Agenten aktuell (ADR-0040): Was AGENTS.md und
// docs/ beschreiben, muss es im Quellcode geben, und umgekehrt.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const read = (path) => readFileSync(join(root, path), "utf8");
const modules = (path) => [...read(path).matchAll(/^pub mod (\w+);/gm)].map((m) => m[1]);

/** Namen aus der ersten Spalte der Tabelle unter einer Überschrift. */
function tableNames(text, heading) {
  const section = text.split(/^## /m).find((part) => part.startsWith(heading)) ?? "";
  return [...section.matchAll(/^\| `(\w+)` \|/gm)].map((m) => m[1]);
}

describe("Einstieg für Agenten", () => {
  const agents = read("AGENTS.md");
  const architecture = read("docs/architektur.md");

  it("CLAUDE.md und GEMINI.md binden nur AGENTS.md ein", () => {
    expect(read("CLAUDE.md").trim()).toBe("@AGENTS.md");
    expect(read("GEMINI.md").trim()).toBe("@./AGENTS.md");
  });

  it("AGENTS.md bleibt kurz genug für jedes Modell", () => {
    expect(agents.split("\n").length).toBeLessThan(200);
  });

  it("jedes Kernmodul steht in der Landkarte", () => {
    expect(tableNames(architecture, "Kernmodule").sort()).toEqual(modules("crates/devwerft-core/src/lib.rs").sort());
  });

  it("jeder Befehlsbereich steht in der Landkarte", () => {
    expect(tableNames(architecture, "Befehlsbereiche").sort()).toEqual(modules("src-tauri/src/commands/mod.rs").sort());
  });

  it("jede ADR steht in der Übersicht", () => {
    const files = readdirSync(join(root, "docs/adr")).filter((name) => /^\d{4}-.*\.md$/.test(name));
    const listed = [...read("docs/adr/README.md").matchAll(/\]\((\d{4}-[^)]+\.md)\)/g)].map((m) => m[1]);
    expect(listed.sort()).toEqual(files.sort());
  });

  it("genannte npm-Skripte gibt es", () => {
    const scripts = Object.keys(JSON.parse(read("package.json")).scripts);
    const used = [...`${agents}\n${read("README.md")}`.matchAll(/npm run ([\w:-]+)/g)].map((m) => m[1]);
    expect(used.length).toBeGreaterThan(0);
    expect(used.filter((name) => !scripts.includes(name))).toEqual([]);
  });

  it("alle lokalen Links führen zu Dateien", () => {
    const broken = ["AGENTS.md", "README.md", "docs/architektur.md", "docs/adr/README.md"].flatMap((file) =>
      [...read(file).matchAll(/\]\((?!https?:|#)([^)#]+)[^)]*\)/g)]
        .filter((m) => !existsSync(join(root, dirname(file), m[1])))
        .map((m) => `${file}: ${m[1]}`),
    );
    expect(broken).toEqual([]);
  });
});
