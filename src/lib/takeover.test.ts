import { describe, expect, it, vi } from "vitest";
import { invoke } from "#lib/tauri";
import { foundTitle, nameFrom, takeoverApi, type Found } from "./takeover";

vi.mock("#lib/tauri", () => ({ invoke: vi.fn(async () => null) }));

const found: Found = { builder: "lovable", starts: true, ties: [], missing: [], kept: [] };

describe("Angefangenes übernehmen", () => {
  it("schlägt einen Namen vor", () => {
    expect(nameFrom("/home/mia/Downloads/mein-buch-main.zip")).toBe("Mein buch");
    expect(nameFrom("C:\\Users\\Mia\\project (3).zip")).toBe("Project");
    expect(nameFrom("https://github.com/mia/rezepte.git")).toBe("Rezepte");
    expect(nameFrom("git@github.com:mia/rezepte.git/")).toBe("Rezepte");
    expect(nameFrom("  ")).toBe("");
  });

  it("nennt den Baukasten, wenn er bekannt ist", () => {
    expect(foundTitle(found)).toContain("Lovable");
    expect(foundTitle({ ...found, builder: null })).not.toContain("Lovable");
  });

  it("schickt je nach Quelle Pfad oder Adresse", async () => {
    await takeoverApi.bring("git", "https://x/y.git", "/p", "Y");
    expect(invoke).toHaveBeenLastCalledWith("takeover_bring", { source: { from: "git", url: "https://x/y.git" }, parent: "/p", name: "Y" });
    await takeoverApi.bring("zip", "/a.zip", "/p", "Y");
    expect(invoke).toHaveBeenLastCalledWith("takeover_bring", { source: { from: "zip", path: "/a.zip" }, parent: "/p", name: "Y" });
    await takeoverApi.look("/p");
    expect(invoke).toHaveBeenLastCalledWith("takeover_look", { project: "/p" });
  });
});
