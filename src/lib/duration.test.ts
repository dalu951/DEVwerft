import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { duration } from "#lib/duration";
import { i18n } from "#lib/i18n/index.svelte";

describe("duration", () => {
  beforeEach(() => i18n.set("de"));
  afterEach(() => i18n.set("de"));

  it("meldet Werte unter einer Minute als kurz", () => {
    expect(duration(0)).toBe("unter 1 Min.");
    expect(duration(0.4)).toBe("unter 1 Min.");
    expect(duration(0.99)).toBe("unter 1 Min.");
    expect(duration(-5)).toBe("unter 1 Min.");
  });

  it("formatiert Minuten unter einer Stunde gerundet", () => {
    expect(duration(1)).toBe("1 Min.");
    expect(duration(1.4)).toBe("1 Min.");
    expect(duration(15)).toBe("15 Min.");
    expect(duration(59.4)).toBe("59 Min.");
  });

  it("formatiert volle Stunden und Rundungen über die Stundengrenze", () => {
    expect(duration(59.5)).toBe("1 Std.");
    expect(duration(60)).toBe("1 Std.");
    expect(duration(119.6)).toBe("2 Std.");
    expect(duration(120)).toBe("2 Std.");
  });

  it("formatiert Stunden und Restminuten kombiniert", () => {
    expect(duration(61)).toBe("1 Std. 1 Min.");
    expect(duration(80)).toBe("1 Std. 20 Min.");
    expect(duration(135.6)).toBe("2 Std. 16 Min.");
  });

  it("beachtet die eingestellte Sprache", () => {
    i18n.set("en");
    expect(duration(0.5)).toBe("under 1 min");
    expect(duration(12)).toBe("12 min");
    expect(duration(60)).toBe("1 h");
    expect(duration(80)).toBe("1 h 20 min");
  });
});
