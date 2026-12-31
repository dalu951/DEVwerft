import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, listen } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));

import { awakeApi, awakeNote } from "./awake";

describe("Rechner wach halten", () => {
  beforeEach(() => invoke.mockReset().mockResolvedValue(null));

  it("nennt nur, was gerade zählt", () => {
    expect(awakeNote(null)).toBeNull();
    expect(awakeNote({ enabled: true, state: "idle" })).toBeNull();
    expect(awakeNote({ enabled: false, state: "awake" })).toBeNull();
    expect(awakeNote({ enabled: true, state: "awake" })?.key).toBe("awake.on");
    expect(awakeNote({ enabled: true, state: "battery" })?.key).toBe("awake.battery");
    expect(awakeNote({ enabled: true, state: "failed" })?.key).toBe("awake.failed");
  });

  it("ruft die Befehle mit den richtigen Namen auf", async () => {
    await awakeApi.status();
    await awakeApi.save(false);
    expect(invoke.mock.calls).toEqual([["awake_status"], ["awake_save", { enabled: false }]]);
    const changed = () => {};
    await awakeApi.onChanged(changed);
    expect(listen).toHaveBeenCalledWith("awake-changed", changed);
  });
});
