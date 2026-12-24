import { describe, expect, it } from "vitest";
import { isTab, wrap } from "./focusTrap";

describe("wrap", () => {
  const items = ["a", "b", "c"];

  it("springt am Ende an den Anfang und zurück", () => {
    expect(wrap(items, "c", false)).toBe("a");
    expect(wrap(items, "a", true)).toBe("c");
  });

  it("lässt dem Browser die Schritte dazwischen", () => {
    expect(wrap(items, "a", false)).toBeNull();
    expect(wrap(items, "b", false)).toBeNull();
    expect(wrap(items, "c", true)).toBeNull();
  });

  it("holt den Fokus rückwärts von außen oder vom Dialog selbst herein", () => {
    expect(wrap(items, null, true)).toBe("c");
    expect(wrap(items, "fremd", true)).toBe("c");
  });

  it("kommt mit einem und mit keinem Element zurecht", () => {
    expect(wrap(["a"], "a", false)).toBe("a");
    expect(wrap(["a"], "a", true)).toBe("a");
    expect(wrap([], null, false)).toBeNull();
  });
});

it("erkennt den Tabulator auch, wenn Linux Umschalt+Tab nicht benennt", () => {
  expect(isTab({ key: "Tab", code: "Tab" })).toBe(true);
  expect(isTab({ key: "Unidentified", code: "Tab" })).toBe(true);
  expect(isTab({ key: "a", code: "KeyA" })).toBe(false);
});
