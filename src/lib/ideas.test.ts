import { describe, expect, it } from "vitest";
import { ago, byStatus, type Idea } from "./ideas";

const idea = (id: string, status: Idea["status"], created: number, decided?: number): Idea => ({
  id,
  kind: "next_step",
  title: id,
  detail: "",
  why: "",
  effort: "small",
  phase: null,
  acceptance: [],
  status,
  trigger: "manual",
  created,
  decided,
});

describe("byStatus", () => {
  it("filtert und sortiert die neuesten zuerst", () => {
    const list = [idea("a", "new", 1), idea("b", "new", 3), idea("c", "later", 2), idea("d", "dismissed", 1, 9)];
    expect(byStatus(list, "new").map((i) => i.id)).toEqual(["b", "a"]);
    expect(byStatus(list, "dismissed").map((i) => i.id)).toEqual(["d"]);
  });
});

describe("ago", () => {
  it("beschreibt Abstände", () => {
    expect(ago(1000, 1030)).toBe("gerade eben");
    expect(ago(0, 600)).toBe("vor 10 Min.");
    expect(ago(0, 7200)).toBe("vor 2 Std.");
    expect(ago(0, 90_000)).toBe("gestern");
    expect(ago(0, 3 * 86_400)).toBe("vor 3 Tagen");
  });
});
