import { describe, expect, it } from "vitest";
import { mergeHidden, type Hidden } from "./foreign";

const item = (text: string): Hidden => ({ source: "issue", kind: "text", text });

describe("mergeHidden", () => {
  it("führt Forschung und Ablauf ohne Doppelte zusammen", () => {
    const note: Hidden = { source: "knowledge", kind: "text", text: "a" };
    expect(mergeHidden([item("a"), note], [item("a"), item("b")])).toEqual([item("a"), note, item("b")]);
  });
});
