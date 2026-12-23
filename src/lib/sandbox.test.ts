import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { protection, sandboxApi, withFolder, type Level } from "./sandbox";

describe("Schutz der Agenten", () => {
  beforeEach(() => invoke.mockReset().mockResolvedValue(null));

  const on = { enabled: true, folders: [] };

  it("beschreibt jede Stufe", () => {
    const label = (level: Level) => protection({ level, project: on }).label;
    expect(label("full")).toBe("sandbox.on");
    expect(label("basic")).toBe("sandbox.on");
    expect(label("limited")).toBe("sandbox.limited");
    expect(protection({ level: "full", project: null }).tone).toBe("ui-ok");
  });

  it("ausgeschaltet zählt mehr als die Stufe", () => {
    expect(protection({ level: "full", project: { ...on, enabled: false } })).toMatchObject({
      label: "sandbox.off",
      tone: "ui-warn",
    });
  });

  it("fügt Ordner nur einmal und zuerst nur lesbar hinzu", () => {
    const once = withFolder(on, "/daten");
    expect(once.folders).toEqual([{ path: "/daten", write: false }]);
    expect(withFolder(once, "/daten")).toBe(once);
  });

  it("ruft die Befehle mit den richtigen Namen auf", async () => {
    await sandboxApi.status(null);
    await sandboxApi.save("/p", on);
    expect(invoke.mock.calls).toEqual([
      ["sandbox_status", { project: null }],
      ["sandbox_save", { project: "/p", settings: on }],
    ]);
  });
});
