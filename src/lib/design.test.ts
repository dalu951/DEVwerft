import { describe, expect, it } from "vitest";
import { applyStyle, nearestRadius, overrideCount, parseHex, sameChoice, shownDark, styleAttr, type DesignChoice } from "./design";

const base: DesignChoice = {
  schema: 1,
  style: "clear",
  primary: "#2563eb",
  tint: "cool",
  font: "sans",
  headingFont: "sans",
  textSize: "normal",
  radius: 10,
  density: "normal",
  shadow: "soft",
  motion: "calm",
  mode: "auto",
  width: "normal",
  highContrast: false,
};

describe("Design", () => {
  it("liest Farben in den üblichen Schreibweisen", () => {
    expect(parseHex("#2563EB")).toBe("#2563eb");
    expect(parseHex(" 26e ")).toBe("#2266ee");
    for (const bad of ["", "#12", "blau", "#12345g", "#12345678"]) expect(parseHex(bad)).toBeNull();
  });

  it("vergleicht nach Inhalt statt nach Reihenfolge", () => {
    const { schema, ...rest } = base;
    expect(sameChoice(base, { ...rest, schema })).toBe(true);
    expect(sameChoice(base, { ...base, overrides: {} })).toBe(true);
    expect(sameChoice(base, { ...base, overrides: { all: { a: "1px" } } })).toBe(false);
    expect(sameChoice(base, { ...base, radius: 0 })).toBe(false);
    expect(sameChoice(null, base)).toBe(false);
    expect(sameChoice(null, null)).toBe(true);
  });

  it("behält beim Stilwechsel nur eigene Werte, die den Stil nicht verdecken", () => {
    const current = {
      ...base,
      overrides: { all: { "sidebar-width": "16rem", "radius-md": "2px" }, light: { "color-bg": "#ffffff" } },
    };
    const next = applyStyle({ id: "warm", choice: { ...base, style: "warm" } }, current);
    expect(next.style).toBe("warm");
    expect(next.overrides).toEqual({ all: { "sidebar-width": "16rem" } });
    expect(applyStyle({ id: "warm", choice: base }, null).overrides).toBeUndefined();
    expect(overrideCount(current)).toBe(3);
    expect(overrideCount(base)).toBe(0);
  });

  it("zeigt im festen Modus immer diesen", () => {
    expect(shownDark("auto", "dark")).toBe(true);
    expect(shownDark("auto", "light")).toBe(false);
    expect(shownDark("dark", "light")).toBe(true);
    expect(shownDark("light", "dark")).toBe(false);
  });

  it("ordnet jede Rundung einer Stufe zu", () => {
    expect([0, 3, 4, 14, 32].map(nearestRadius)).toEqual([0, 0, 6, 16, 24]);
  });

  it("baut ein style-Attribut", () => {
    expect(styleAttr({ "--a": "1px", "--b": "red" })).toBe("--a: 1px; --b: red");
  });
});
