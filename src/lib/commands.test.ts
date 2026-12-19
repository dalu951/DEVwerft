import { describe, expect, it } from "vitest";
import { isPaletteShortcut, remember, score, search, type Command } from "./commands";

const cmd = (id: string, title: string, extra: Partial<Command> = {}): Command => ({
  id,
  title,
  group: "Gehe zu",
  run: () => {},
  ...extra,
});

describe("score", () => {
  it("findet Teilfolgen und lehnt Fehlendes ab", () => {
    expect(score("rpf", "Repo-Pflege")).not.toBeNull();
    expect(score("xyz", "Repo-Pflege")).toBeNull();
  });
  it("ignoriert Groß-/Kleinschreibung und Umlaute", () => {
    expect(score("ubersicht", "Übersicht")).not.toBeNull();
    expect(score("STRASSE", "Straße")).not.toBeNull();
  });
  it("bevorzugt Wortanfänge und direkte Treffer", () => {
    expect(score("pfl", "Repo-Pflege")!).toBeGreaterThan(score("pfl", "Apfelpflaume")!);
    expect(score("git", "Git")!).toBeGreaterThan(score("git", "Digitales Tagebuch")!);
  });
  it("leere Anfrage passt immer", () => {
    expect(score("  ", "egal")).toBe(0);
  });
});

describe("search", () => {
  const list = [cmd("a", "Übersicht"), cmd("b", "Sitzungen"), cmd("c", "Git", { keywords: ["Version control"] })];

  it("zeigt ohne Anfrage zuletzt genutzte zuerst", () => {
    expect(search(list, "", ["c"]).map((c) => c.id)).toEqual(["c", "a", "b"]);
  });
  it("sucht in Stichwörtern", () => {
    expect(search(list, "version").map((c) => c.id)).toEqual(["c"]);
  });
  it("sucht im Gruppennamen", () => {
    expect(search([cmd("p", "devwerft", { group: "Projekte" })], "projekte dev").map((c) => c.id)).toEqual(["p"]);
  });
  it("sortiert nach Güte", () => {
    expect(search(list, "si")[0].id).toBe("b");
  });
});

describe("remember", () => {
  it("setzt nach vorn, ohne Doppelte, höchstens acht", () => {
    expect(remember(["a", "b"], "b")).toEqual(["b", "a"]);
    expect(remember(["1", "2", "3", "4", "5", "6", "7", "8"], "x")).toHaveLength(8);
  });
});

describe("isPaletteShortcut", () => {
  const ev = (key: string, mods: Partial<KeyboardEvent> = {}) => ({
    key,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    altKey: false,
    ...mods,
  });
  it("erkennt Strg+K, ⌘+K und Strg+Umschalt+P", () => {
    expect(isPaletteShortcut(ev("k", { ctrlKey: true }))).toBe(true);
    expect(isPaletteShortcut(ev("K", { metaKey: true }))).toBe(true);
    expect(isPaletteShortcut(ev("P", { ctrlKey: true, shiftKey: true }))).toBe(true);
  });
  it("lässt anderes durch", () => {
    expect(isPaletteShortcut(ev("k"))).toBe(false);
    expect(isPaletteShortcut(ev("p", { ctrlKey: true }))).toBe(false);
    expect(isPaletteShortcut(ev("k", { ctrlKey: true, altKey: true }))).toBe(false);
  });
});
