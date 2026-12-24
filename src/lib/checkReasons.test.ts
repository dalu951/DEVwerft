import { describe, expect, it } from "vitest";
import { reasons } from "./checkReasons";

describe("reasons", () => {
  it("nennt jeden Grund einmal und nur für Prüfungen, die nicht liefen", () => {
    expect(
      reasons([
        { name: "Tests (Node)", outcome: "unavailable", why: "npm fehlt" },
        { name: "Build (Node)", outcome: "unavailable", why: "npm fehlt" },
        { name: "Tests (Go)", outcome: "unavailable" },
        { name: "Lint", outcome: "passed", why: "egal" },
      ]),
    ).toEqual(["npm fehlt"]);
  });
});
