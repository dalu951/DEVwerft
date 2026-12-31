import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { i18n } from "#lib/i18n/index.svelte";
import { applying, productNames, tasteApi, topicText } from "#lib/taste";

describe("Vorlieben", () => {
  beforeEach(() => i18n.set("de"));

  it("nennt die neuesten Produkte, jedes einmal", () => {
    expect(productNames(["Rezepte", "Garten"])).toBe("„Rezepte“ und „Garten“");
    expect(productNames(["A", "B", "B", "C", "D"])).toBe("„B“, „C“ und „D“");
    i18n.set("en");
    expect(productNames(["Rezepte", "Garten"])).toBe("“Rezepte” and “Garten”");
  });

  it("wendet nur an, was niemand abgewählt hat", () => {
    const likings = [
      { id: "v1", text: "Große Schrift", topic: "large-text" },
      { id: "v2", text: "Preise in Euro" },
    ];
    expect(applying(likings, [])).toEqual(["v1", "v2"]);
    expect(applying(likings, ["v1", "weg"])).toEqual(["v2"]);
  });

  it("merkt sich den Satz in der Sprache der Oberfläche", () => {
    expect(topicText("no-login")).toBe("Keine Anmeldung");
    i18n.set("en");
    expect(topicText("no-login")).toBe("No login");
  });

  it("ruft die passenden Befehle auf", async () => {
    invoke.mockResolvedValue([]);
    await tasteApi.get("/p");
    await tasteApi.add("Neu");
    await tasteApi.edit("v1", "Anders");
    await tasteApi.remove("v1");
    await tasteApi.decline("dark");
    expect(invoke.mock.calls.map(([name, args]) => [name, args])).toEqual([
      ["taste_get", { project: "/p" }],
      ["taste_add", { text: "Neu" }],
      ["taste_edit", { id: "v1", text: "Anders" }],
      ["taste_remove", { id: "v1" }],
      ["taste_decline", { topic: "dark" }],
    ]);
  });
});
