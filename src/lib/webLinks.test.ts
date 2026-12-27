import { describe, expect, it } from "vitest";
import { clickedLink } from "./webLinks";

function click(link: { protocol: string; href: string } | null, event: Partial<MouseEvent> = {}) {
  const target = { closest: (selector: string) => (selector === 'a[target="_blank"]' ? link : null) };
  return clickedLink({ defaultPrevented: false, button: 0, target, ...event } as unknown as MouseEvent);
}

describe("clickedLink", () => {
  const link = { protocol: "https:", href: "https://example.org/a?b=c" };

  it("findet Links nach draußen", () => {
    expect(click(link)).toBe(link.href);
    expect(click({ protocol: "http:", href: "http://example.org/" })).toBe("http://example.org/");
  });

  it("lässt alles andere in Ruhe", () => {
    expect(click(null)).toBeNull();
    expect(click({ protocol: "file:", href: "file:///etc/passwd" })).toBeNull();
    expect(click(link, { defaultPrevented: true })).toBeNull();
    expect(click(link, { button: 2 })).toBeNull();
  });
});
