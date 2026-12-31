import { beforeEach, describe, expect, it, vi } from "vitest";
import { i18n, said } from "#lib/i18n/index.svelte";
import {
  agentFor,
  downloadSize,
  freshnessText,
  guided,
  megabytes,
  renewable,
  settled,
  standing,
  toolbox,
  type Agent,
  type Held,
  type Overview,
  type Part,
} from "./toolbox";

const calls = vi.hoisted(() => [] as unknown[][]);
vi.mock("#lib/tauri", () => ({
  invoke: (...args: unknown[]) => {
    calls.push(args);
    return Promise.resolve(null);
  },
}));

const part = (tool: Part["tool"], condition: Part["condition"] = "ready"): Part => ({
  tool,
  condition,
  version: condition === "missing" ? null : "1",
  download: condition === "ready" ? 0 : 66_400_000,
  manual: false,
});
const agent = (kind: Agent["kind"], change: Partial<Agent> = {}): Agent => ({
  kind,
  label: kind,
  installed: true,
  guided: true,
  signed: "in",
  builds: true,
  ...change,
});
const seen = (agents: Agent[], parts = [part("git"), part("node")]): Overview => ({ parts, agents });

beforeEach(() => {
  calls.length = 0;
  i18n.set("de");
});

describe("standing", () => {
  it("nennt auf einem leeren Rechner alles", () => {
    const now = standing(seen([agent("claude", { installed: false, signed: "unknown" })], [part("git", "missing"), part("node", "old")]));
    expect(now.tools.map((p) => p.tool)).toEqual(["git", "node"]);
    expect(now).toMatchObject({ agent: null, login: false, ready: false });
  });

  it("zählt für ein angefangenes Produkt nur dessen Agenten", () => {
    const there = seen([agent("claude"), agent("codex", { installed: false })]);
    expect(standing(there, true, "codex").agent?.kind).toBe("claude");
    expect(standing(there, true, "codex", true)).toMatchObject({ agent: null, ready: false });
    expect(standing(there, true, "claude", true).ready).toBe(true);
    expect([guided("codex"), guided("kimi")]).toEqual([true, false]);
  });

  it("hält nur ein klares Nein bei der Anmeldung auf", () => {
    expect(standing(seen([agent("claude", { signed: "unknown" })])).ready).toBe(true);
    expect(standing(seen([agent("claude", { signed: "out" })]))).toMatchObject({ login: true, ready: false });
  });

  it("nimmt den ausgewählten Agenten, sonst einen, der arbeiten kann", () => {
    const both = seen([agent("claude", { signed: "out" }), agent("codex")]);
    expect(standing(both).agent?.kind).toBe("codex");
    expect(standing(both, false, "claude")).toMatchObject({ login: true, ready: false });
  });

  it("zählt für ein Produkt nur Agenten, die dafür taugen", () => {
    const only = seen([agent("gemini", { builds: false })]);
    expect(standing(only).ready).toBe(true);
    expect(standing(only, true).agent).toBeNull();
  });
});

describe("Karte", () => {
  it("rechnet die Downloads zusammen", () => {
    const parts = [part("git", "missing"), part("node", "missing")];
    expect(megabytes(downloadSize(parts))).toBe("133 MB");
    expect(megabytes(10)).toBe("1 MB");
  });

  it("installiert für ein eigenes Modell Codex", () => {
    expect((["claude", "codex", "own"] as const).map(agentFor)).toEqual(["claude", "codex", "codex"]);
  });

  it("ruft die Befehle mit den Namen aus Rust auf", async () => {
    await toolbox.overview();
    await toolbox.install("claude", true);
    await toolbox.status();
    await toolbox.stop();
    await toolbox.login("claude", false);
    await toolbox.loginStatus();
    await toolbox.code("x");
    await toolbox.stopLogin();
    await toolbox.open({ page: "tool", tool: "git" });
    expect(calls).toEqual([
      ["toolbox_overview"],
      ["toolbox_install", { agent: "claude", hooks: true }],
      ["toolbox_status"],
      ["toolbox_stop"],
      ["toolbox_login", { agent: "claude", usage: false }],
      ["toolbox_login_status"],
      ["toolbox_login_code", { code: "x" }],
      ["toolbox_login_stop"],
      ["toolbox_open", { page: { page: "tool", tool: "git" } }],
    ]);
  });
});

describe("rohe Systemmeldungen", () => {
  it("werden zu einem Satz, der Rest verliert nur die Nummer", () => {
    expect(said("git: No such file or directory (os error 2)")).toBe("git: Datei, Ordner oder Programm nicht gefunden");
    expect(said("Das System kann die Datei nicht finden. (os error 2)")).toBe("Das System kann die Datei nicht finden.");
    expect(said("Permission denied (os error 13); Connection timed out (os error 110)")).toBe(
      "Der Zugriff ist nicht erlaubt; Keine Antwort innerhalb der Zeit",
    );
    expect(said("Alles gut.")).toBe("Alles gut.");
    i18n.set("en");
    expect(said("No space left on device (os error 28)")).toBe("The disk is full");
  });
});

describe("Erneuern", () => {
  const held = (freshness: Held["freshness"], version: string | null = "26.15.0"): Held => ({ label: "Node.js", version, wanted: "26.15.1", freshness });

  it("bietet an, was ansteht", () => {
    expect(renewable([held("current")])).toBeNull();
    expect(renewable([held("refused"), held("current")])).toBe("again");
    expect(renewable([held("refused"), held("old")])).toBe("renew");
  });

  it("merkt auch einen Versuch, der zwischen zwei Nachfragen begann und endete", () => {
    const at = (running: boolean, waiting = false) => ({ running, waiting, error: null });
    expect(settled(null, at(false))).toBe(false);
    expect(settled(at(false), at(true))).toBe(false);
    expect(settled(at(true), at(false))).toBe(true);
    expect(settled(at(false, true), at(false))).toBe(true);
    expect(settled(at(false, true), at(true))).toBe(false);
    expect(settled(at(false, true), at(false, true))).toBe(false);
  });

  it("sagt in beiden Sprachen, wie aktuell es ist", () => {
    expect(freshnessText(held("current"))).toBe("Aktuell");
    expect(freshnessText(held("old"))).toBe("Neu: 26.15.1");
    expect(freshnessText(held("old", null))).toContain("Startet nicht");
    i18n.set("en");
    expect(freshnessText(held("refused"))).toBe("26.15.1 does not run here");
  });

  it("ruft die Befehle auf", async () => {
    await toolbox.held();
    await toolbox.renewal();
    await toolbox.renew();
    expect(calls).toEqual([["toolbox_held"], ["toolbox_renewal"], ["toolbox_renew"]]);
  });
});
