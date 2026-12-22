import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

import { autoCheckEnabled, percent, setAutoCheck, skipVersion, skippedVersion, updatesApi } from "./updates";

describe("updates helpers", () => {
  const storage = new Map<string, string>();
  beforeEach(() => {
    invoke.mockReset();
    storage.clear();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => storage.get(k) ?? null,
      setItem: (k: string, v: string) => storage.set(k, v),
      removeItem: (k: string) => storage.delete(k),
    });
  });

  it("steuert autoCheck und skippedVersion in localStorage", () => {
    expect(autoCheckEnabled()).toBe(true);
    setAutoCheck(false);
    expect(autoCheckEnabled()).toBe(false);
    setAutoCheck(true);
    expect(autoCheckEnabled()).toBe(true);

    expect(skippedVersion()).toBeNull();
    skipVersion("1.2.3");
    expect(skippedVersion()).toBe("1.2.3");
  });

  it("berechnet Fortschrittsprozent begrenzt auf 100", () => {
    expect(percent({ downloaded: 50, total: null, installing: false })).toBeNull();
    expect(percent({ downloaded: 0, total: 0, installing: false })).toBeNull();
    expect(percent({ downloaded: 25, total: 100, installing: false })).toBe(25);
    expect(percent({ downloaded: 150, total: 100, installing: true })).toBe(100);
  });

  it("ruft Tauri-Update-Kommandos auf", async () => {
    await updatesApi.check();
    expect(invoke).toHaveBeenLastCalledWith("updates_check");
    await updatesApi.progress();
    expect(invoke).toHaveBeenLastCalledWith("updates_progress");
    await updatesApi.install();
    expect(invoke).toHaveBeenLastCalledWith("updates_install");
  });
});
