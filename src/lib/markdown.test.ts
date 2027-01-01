import { describe, expect, it } from "vitest";
import { emphasisEnd, parseInline, parseMarkdown, safeHref } from "./markdown";

describe("markdown parser", () => {
  it("parses headings, lists, quotes, code fences, and hr", () => {
    const doc = parseMarkdown(
      "# Titel\n\nEin **fetter** *Text* mit `code`.\n\n- eins\n- zwei\n\n1. alpha\n\n> Zitat\n\n```ts\nconst x = 1;\n```\n\n---",
    );
    expect(doc.map((b) => b.type)).toEqual(["heading", "paragraph", "list", "list", "quote", "code", "hr"]);
    expect(doc[0]).toMatchObject({ type: "heading", level: 1 });
    expect(doc[2]).toMatchObject({ type: "list", ordered: false });
    expect(doc[3]).toMatchObject({ type: "list", ordered: true });
    expect(doc[5]).toMatchObject({ type: "code", lang: "ts", text: "const x = 1;" });
  });

  it("blocks unsafe link schemes and preserves raw html as plain text", () => {
    expect(safeHref("https://example.org")).toBe("https://example.org");
    expect(safeHref("http://localhost:3000")).toBe("http://localhost:3000");
    expect(safeHref("javascript:alert(1)")).toBeNull();
    expect(safeHref("data:text/html,<script>alert(1)</script>")).toBeNull();
    expect(safeHref("file:///etc/passwd")).toBeNull();

    const nodes = parseInline('[klick](javascript:alert(1)) und [ok](https://example.org) <script>x</script>');
    expect(nodes[0]).toEqual({ type: "text", text: "klick" });
    expect(nodes[2]).toEqual({ type: "link", label: "ok", href: "https://example.org" });
    expect(nodes[3]).toEqual({ type: "text", text: " <script>x</script>" });
  });
});

describe("emphasisEnd", () => {
  it("findet das Ende einer Auszeichnung", () => {
    expect(emphasisEnd("*kursiv*, weiter", 0, "*")).toBe(7);
    expect(emphasisEnd("**fett**", 0, "**")).toBe(6);
    expect(emphasisEnd("*a * b* c", 0, "*")).toBe(6);
  });

  it("lässt Muster und Rechnungen stehen", () => {
    expect(parseInline("Prüfe *.ts und *.rs")).toEqual([{ type: "text", text: "Prüfe *.ts und *.rs" }]);
    expect(parseInline("2 * 3 * 4")).toEqual([{ type: "text", text: "2 * 3 * 4" }]);
  });
});
