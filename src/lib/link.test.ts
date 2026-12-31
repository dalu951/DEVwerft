import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

import { link } from "./link";

describe("link API", () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockResolvedValue({});
  });

  it("trimmt Relay-URL und wandelt Leerstrings in null um", async () => {
    const settings = { remote_control: true, history: true, follow_up: false, product: true, decide: false, begin: false, pins: true, steer: false, folder: null, changes: true };
    await link.saveSettings({ ...settings, relay_url: "  https://relay.example.org  " });
    expect(invoke).toHaveBeenLastCalledWith("link_settings_save", {
      settings: { ...settings, relay_url: "https://relay.example.org" },
    });

    await link.saveSettings({ ...settings, relay_url: "   " });
    expect(invoke).toHaveBeenLastCalledWith("link_settings_save", { settings: { ...settings, relay_url: null } });

    await link.saveSettings({ ...settings, folder: " /home/a/Projekte ", relay_url: null });
    expect(invoke).toHaveBeenLastCalledWith("link_settings_save", { settings: { ...settings, folder: "/home/a/Projekte", relay_url: null } });
  });

  it("ruft Status-, Kopplungs- und Entfern-Kommandos auf", async () => {
    await link.status();
    expect(invoke).toHaveBeenLastCalledWith("link_status");
    await link.pair();
    expect(invoke).toHaveBeenLastCalledWith("link_pair");
    await link.cancel();
    expect(invoke).toHaveBeenLastCalledWith("link_cancel_pairing");
    await link.removeDevice("dev-1");
    expect(invoke).toHaveBeenLastCalledWith("link_remove_device", { id: "dev-1" });
  });
});
