import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { HALTED, areaOf, damagedApi } from "./damaged";
import { i18n, said } from "./i18n/index.svelte";

beforeEach(() => i18n.set("de"));

describe("areaOf", () => {
  it("nennt den Bereich in der Sprache der Oberfläche", () => {
    expect(areaOf("projects.json")).toBe("Projektliste");
    expect(areaOf("0011223344556677.json")).toBe("Ideen eines Projekts");
    i18n.set("en");
    expect(areaOf("projects.json")).toBe("Project list");
  });

  it("zeigt bei unbekannten Dateien den Namen", () => {
    expect(areaOf("neu.json")).toBe("neu.json");
    expect(areaOf("constructor")).toBe("constructor");
  });
});

describe("damagedApi", () => {
  it("reicht die gezeigten Kopien weiter", async () => {
    await damagedApi.list();
    await damagedApi.confirm(["/a/beschaedigt/1-projects.json"]);
    expect(invoke.mock.calls).toEqual([["damaged_list"], ["damaged_confirm", { copies: ["/a/beschaedigt/1-projects.json"] }]]);
  });
});

describe("HALTED", () => {
  it("ist der Satz des Kerns", () => {
    i18n.set("en");
    expect(said(HALTED)).toContain("No agent will start");
  });
});
