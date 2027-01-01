import { describe, expect, it } from "vitest";
import { nextTime, nightTime, readTime, shownTime } from "#lib/journeyHours";

describe("Uhrzeiten für den Bau", () => {
  it("liest und zeigt Zeitfelder", () => {
    expect(readTime("23:05")).toEqual({ hour: 23, minute: 5 });
    expect(readTime("07:30:00")).toEqual({ hour: 7, minute: 30 });
    for (const bad of ["", "24:00", "12:60", "abends"]) expect(readTime(bad)).toBeNull();
    expect(shownTime({ hour: 6, minute: 0 })).toBe("06:00");
  });

  it("schlägt eine Zeit vor, die noch in dieser Nacht liegt", () => {
    const hour = (h: number, m = 0) => nightTime(new Date(2026, 11, 31, h, m)).hour;
    expect([hour(9), hour(21, 59), hour(22, 30), hour(23), hour(3)]).toEqual([23, 23, 0, 1, 5]);
  });

  it("nennt das nächste Mal", () => {
    const now = new Date(2026, 11, 31, 18, 0);
    const next = (h: number) => new Date(nextTime({ hour: h, minute: 0 }, now) * 1000);
    expect(next(23)).toEqual(new Date(2026, 11, 31, 23, 0));
    expect(next(2)).toEqual(new Date(2027, 0, 1, 2, 0));
    expect(next(18)).toEqual(new Date(2027, 0, 1, 18, 0));
  });
});
