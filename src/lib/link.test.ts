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
    await link.saveSettings(true, "  https://relay.example.org  ");
    expect(invoke).toHaveBeenLastCalledWith("link_settings_save", {
      remoteControl: true,
      relayUrl: "https://relay.example.org",
    });

    await link.saveSettings(false, "   ");
    expect(invoke).toHaveBeenLastCalledWith("link_settings_save", {
      remoteControl: false,
      relayUrl: null,
    });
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
