import { beforeEach, describe, expect, it, vi } from "vitest";
import { restText, shareApi } from "./share";
import { i18n } from "#lib/i18n/index.svelte";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("#lib/tauri", () => ({ invoke }));

beforeEach(() => {
  i18n.locale = "de";
  invoke.mockReset().mockResolvedValue(null);
});

describe("Am Handy ansehen", () => {
  it("zeigt die Restzeit und endet bei null", () => {
    expect(restText(1000, 1000_000 - 725_000)).toBe("12:05");
    expect(restText(1000, 999_400)).toBe("0:01");
    expect(restText(1000, 2000_000)).toBe("0:00");
  });

  it("gibt den Hinweis für Geräte ohne Code in der Sprache der App mit", async () => {
    await shareApi.open("/p");
    expect(invoke).toHaveBeenLastCalledWith("share_open", { project: "/p", address: null, text: expect.stringContaining("scanne"), copy: false });
    await shareApi.open("/p", "192.168.1.5");
    expect(invoke.mock.lastCall![1].address).toBe("192.168.1.5");
    await shareApi.open("/p", null, true);
    expect(invoke.mock.lastCall![1].copy).toBe(true);
    await shareApi.renew("/p");
    expect(invoke).toHaveBeenLastCalledWith("share_renew", { project: "/p" });
    await shareApi.get("/p");
    await shareApi.close("/p");
    expect(invoke.mock.calls.slice(-2).map((c) => c[0])).toEqual(["share_get", "share_close"]);
  });
});
