import { describe, expect, it } from "vitest";
import { detectLocale, interpolate, placeholders, render } from "./core";

describe("detectLocale", () => {
  it("nimmt die gespeicherte Wahl", () => {
    expect(detectLocale("en", ["de-DE"])).toBe("en");
  });
  it("ignoriert unbekannte gespeicherte Werte", () => {
    expect(detectLocale("fr", ["en-US"])).toBe("en");
  });
  it("folgt der Systemsprache", () => {
    expect(detectLocale(null, ["fr-FR", "en-GB"])).toBe("en");
    expect(detectLocale(null, ["de-AT"])).toBe("de");
  });
  it("fällt auf Deutsch zurück", () => {
    expect(detectLocale(undefined, ["ja"])).toBe("de");
  });
});

describe("interpolate", () => {
  it("setzt Werte ein und lässt Unbekanntes stehen", () => {
    expect(interpolate("{a} und {b}", { a: "x" })).toBe("x und {b}");
  });
  it("formatiert Zahlen nach Sprache", () => {
    expect(interpolate("{n}", { n: 1234 }, "de")).toBe("1.234");
    expect(interpolate("{n}", { n: 1234 }, "en")).toBe("1,234");
  });
});

describe("render", () => {
  const m = { zero: "keine", one: "{count} Datei", other: "{count} Dateien" };
  it("wählt die Pluralform", () => {
    expect(render(m, { count: 0 })).toBe("keine");
    expect(render(m, { count: 1 })).toBe("1 Datei");
    expect(render(m, { count: 2 })).toBe("2 Dateien");
  });
  it("nutzt other für 0 ohne zero-Form", () => {
    expect(render({ one: "{count} file", other: "{count} files" }, { count: 0 }, "en")).toBe("0 files");
  });
});

describe("placeholders", () => {
  it("sammelt Namen aus allen Formen", () => {
    expect(placeholders({ one: "{count} {x}", other: "{count} {y}" })).toEqual(["count", "x", "y"]);
  });
});
