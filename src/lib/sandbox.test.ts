import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { protection, sandboxApi, withFolder, withHost, withoutHost, type Level } from "./sandbox";

describe("Schutz der Agenten", () => {
  beforeEach(() => invoke.mockReset().mockResolvedValue(null));

  const on = { enabled: true, folders: [], net: { limited: false, hosts: [] } };
  const rest = { net: true, blocked: [], setup: false };

  it("beschreibt jede Stufe", () => {
    const label = (level: Level) => protection({ level, project: on, ...rest }).label;
    expect(label("full")).toBe("sandbox.on");
    expect(label("basic")).toBe("sandbox.on");
    expect(label("limited")).toBe("sandbox.limited");
    expect(protection({ level: "full", project: null, ...rest }).tone).toBe("ui-ok");
  });

  it("ausgeschaltet zählt mehr als die Stufe", () => {
    expect(protection({ level: "full", project: { ...on, enabled: false }, ...rest })).toMatchObject({
      label: "sandbox.off",
      tone: "ui-warn",
    });
  });

  it("sagt unter Windows, dass eine Einrichtung fehlt", () => {
    const limited = { level: "limited" as const, project: on, ...rest };
    expect(protection(limited).text).toBe("sandbox.limitedText");
    expect(protection({ ...limited, setup: true }).text).toBe("sandbox.setupText");
  });

  it("erlaubt Ziele nur einmal und nimmt sie wieder weg", () => {
    const once = withHost(on, " docs.rs ");
    expect(once.net.hosts).toEqual(["docs.rs"]);
    expect(withHost(once, "docs.rs")).toBe(once);
    expect(withHost(once, "  ")).toBe(once);
    expect(withoutHost(once, "docs.rs")).toEqual(on);
  });

  it("fügt Ordner nur einmal und zuerst nur lesbar hinzu", () => {
    const once = withFolder(on, "/daten");
    expect(once.folders).toEqual([{ path: "/daten", write: false }]);
    expect(withFolder(once, "/daten")).toBe(once);
  });

  it("ruft die Befehle mit den richtigen Namen auf", async () => {
    await sandboxApi.status(null);
    await sandboxApi.save("/p", on);
    await sandboxApi.setup("/p", true);
    expect(invoke.mock.calls).toEqual([
      ["sandbox_status", { project: null }],
      ["sandbox_save", { project: "/p", settings: on }],
      ["sandbox_setup", { project: "/p", on: true }],
    ]);
  });
});
