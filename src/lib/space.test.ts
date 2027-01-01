import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, listen } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));

import { freeable, spaceApi, totalOf, type SpaceArea, type SpaceKind } from "./space";

const area = (kind: SpaceKind, bytes: number, spare = 0): SpaceArea => ({ kind, bytes, spare, parts: [] });

describe("Speicherplatz", () => {
  beforeEach(() => invoke.mockReset().mockResolvedValue(null));

  it("bietet Löschen nur an, wo es gefahrlos ist und sich lohnt", () => {
    expect(freeable(area("copies", 9e6, 5e6))).toBe("copies");
    expect(freeable(area("copies", 9e6, 5e3))).toBeNull();
    expect(freeable(area("browser", 9e6, 9e6))).toBe("browser");
    // Selbst wenn der Kern dort etwas Entbehrliches nennte.
    expect(freeable(area("history", 9e6, 9e6))).toBeNull();
    expect(freeable(area("backups", 9e6, 9e6))).toBeNull();
  });

  it("zählt zusammen", () => {
    expect(totalOf([])).toBe(0);
    expect(totalOf([area("models", 3), area("other", 4)])).toBe(7);
  });

  it("ruft die Befehle mit den richtigen Namen auf", async () => {
    await spaceApi.room();
    await spaceApi.room("/p");
    await spaceApi.overview();
    await spaceApi.auto(false);
    await spaceApi.free("agent-cache");
    expect(invoke.mock.calls).toEqual([
      ["space_room", { project: null }],
      ["space_room", { project: "/p" }],
      ["space_overview"],
      ["space_auto", { enabled: false }],
      ["space_free", { kind: "agent-cache" }],
    ]);
    const changed = () => {};
    await spaceApi.onChanged(changed);
    expect(listen).toHaveBeenCalledWith("space-changed", changed);
  });
});
