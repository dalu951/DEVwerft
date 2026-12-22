import { afterEach, describe, expect, it } from "vitest";
import { i18n } from "./i18n/index.svelte";
import { findFileLinks, groupScripts, statusText, xtermTheme, type Script, type TerminalInfo } from "./terminal";

afterEach(() => i18n.set("de"));

const script = (id: string, source: Script["source"]): Script => ({
  id,
  source,
  name: id,
  command: id,
  detail: "",
  program: id,
  args: [],
  dev_server: false,
});

const info = (overrides: Partial<TerminalInfo> = {}): TerminalInfo => ({
  id: 1,
  title: "Shell",
  script: null,
  command: null,
  dev_server: false,
  running: false,
  exit_code: null,
  stopped: false,
  url: null,
  ...overrides,
});

describe("terminal", () => {
  it("gruppiert Skripte in fester Reihenfolge und lässt leere Gruppen weg", () => {
    const groups = groupScripts([script("build", "make"), script("dev", "npm"), script("test", "npm")]);
    expect(groups.map((g) => g.source)).toEqual(["npm", "make"]);
    expect(groups[0].scripts.map((s) => s.id)).toEqual(["dev", "test"]);
    expect(groupScripts([])).toEqual([]);
  });

  it("liefert alle sechs Statusmeldungen in Deutsch und Englisch", () => {
    i18n.set("de");
    expect(statusText(info({ running: true, url: "http://localhost:5173" }))).toBe("läuft · Vorschau bereit");
    expect(statusText(info({ running: true }))).toBe("läuft");
    expect(statusText(info({ stopped: true }))).toBe("angehalten");
    expect(statusText(info({ exit_code: 0 }))).toBe("fertig");
    expect(statusText(info({ exit_code: null }))).toBe("beendet");
    expect(statusText(info({ exit_code: 2 }))).toBe("beendet (Code 2)");

    i18n.set("en");
    expect(statusText(info({ running: true, url: "http://localhost:5173" }))).toBe("running · preview ready");
    expect(statusText(info({ running: true }))).toBe("running");
    expect(statusText(info({ stopped: true }))).toBe("stopped");
    expect(statusText(info({ exit_code: 0 }))).toBe("done");
    expect(statusText(info({ exit_code: null }))).toBe("exited");
    expect(statusText(info({ exit_code: 2 }))).toBe("exited (code 2)");
  });

  it("liefert unterschiedliche Farbschemata für Hell und Dunkel", () => {
    const light = xtermTheme("light");
    const dark = xtermTheme("dark");
    expect(light.background).toBe("#ffffff");
    expect(dark.background).toBe("#09090b");
    expect(light.foreground).not.toBe(dark.foreground);
    expect(light.cursor).not.toBe(dark.cursor);
    expect(light.selectionBackground).not.toBe(dark.selectionBackground);
  });

  it("erkennt datei:zeile[:spalte]-Verweise und ignoriert URLs und Versionen", () => {
    const links = findFileLinks(
      "Fehler in src/lib/app.ts:42:7 und ./main.rs:12 — siehe https://example.org/a.ts:1:2 oder 1.2:3",
    );
    expect(links.map((l) => ({ path: l.path, line: l.line, column: l.column }))).toEqual([
      { path: "src/lib/app.ts", line: 42, column: 7 },
      { path: "./main.rs", line: 12, column: 1 },
    ]);
    expect(findFileLinks("Um 12:34:56 gestartet")).toEqual([]);
  });
});
