import { describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import {
  address,
  addressOpen,
  emptyWebspace,
  progressText,
  publishApi,
  releaseLabel,
  sizeText,
  type PublishState,
} from "./publish";

const state = (over: Partial<PublishState> = {}): PublishState => ({
  target: { kind: "netlify", name: "rezepte", site_id: null },
  url: null,
  online: false,
  releases: [],
  newer: false,
  netlify_account: null,
  suggested_name: "rezepte",
  progress: null,
  review: null,
  ...over,
});

describe("Veröffentlichen", () => {
  it("zeigt die Adresse ohne Vorsatz und kennzeichnet Wünsche", () => {
    expect(address(state())).toBe("rezepte.netlify.app");
    expect(addressOpen(state())).toBe(true);
    const online = state({ url: "https://rezepte-1a.netlify.app" });
    expect(address(online)).toBe("rezepte-1a.netlify.app");
    expect(addressOpen(online)).toBe(false);
    expect(address(state({ target: null }))).toBe("");
  });

  it("nennt Größen verständlich", () => {
    expect(sizeText(0, "de")).toBe("0,1 KB");
    expect(sizeText(1536, "de")).toBe("1,5 KB");
    expect(sizeText(25 * 1024 * 1024, "en")).toBe("25 MB");
  });

  it("beschreibt jeden Schritt anders", () => {
    const texts = [
      progressText({ step: "preparing" }),
      progressText({ step: "taking-offline" }),
      progressText({ step: "uploading", done: 0, total: 0 }),
      progressText({ step: "uploading", done: 2, total: 5 }),
      progressText({ step: "uploading", done: 5, total: 5 }),
    ];
    expect(new Set(texts).size).toBe(5);
    expect(texts[3]).toContain("2");
  });

  it("benennt frühere Fassungen nach dem gesicherten Schritt", () => {
    expect(releaseLabel("abcdef123", [{ commit: "abcdef123", label: "Suche" }])).toBe("Suche");
    expect(releaseLabel("abcdef123", [])).toContain("abcdef1");
  });

  it("überträgt nur mit der Kennung des bestätigten Stands", async () => {
    await publishApi.go("/p", 7, false);
    expect(invoke).toHaveBeenLastCalledWith("publish_go", { project: "/p", id: 7, replace: false });
    await publishApi.prepare("/p");
    expect(invoke).toHaveBeenLastCalledWith("publish_prepare", { project: "/p", commit: null });
    await publishApi.connectWebspace("/p", emptyWebspace(), "x");
    expect(invoke.mock.lastCall?.[1].target.port).toBe(22);
  });

  it("ruft für jede Handlung genau den passenden Befehl auf", async () => {
    const calls: [() => Promise<unknown>, string, object?][] = [
      [() => publishApi.get("/p"), "publish_get", { project: "/p" }],
      [() => publishApi.netlifyLogin("k"), "publish_netlify_login", { token: "k" }],
      [() => publishApi.netlifyLogout(), "publish_netlify_logout"],
      [() => publishApi.netlifyHelp(), "publish_netlify_help"],
      [() => publishApi.chooseNetlify("/p", "n"), "publish_choose_netlify", { project: "/p", name: "n" }],
      [() => publishApi.cancel("/p"), "publish_cancel", { project: "/p" }],
      [() => publishApi.discard("/p"), "publish_discard", { project: "/p" }],
      [() => publishApi.export("/p", 3, "/o"), "publish_export", { project: "/p", id: 3, folder: "/o" }],
      [() => publishApi.offline("/p"), "publish_offline", { project: "/p" }],
      [() => publishApi.forget("/p"), "publish_forget", { project: "/p" }],
      [() => publishApi.open("/p"), "publish_open", { project: "/p" }],
    ];
    for (const [call, ...expected] of calls) {
      await call();
      expect(invoke.mock.lastCall).toEqual(expected);
    }
  });
});
