import { describe, expect, it } from "vitest";
import { parseInlineMd, projectFile, safeInlineHref } from "./inlineMd";

describe("safeInlineHref", () => {
  it("erlaubt http, https, mailto sowie relative Anker und Pfade", () => {
    expect(safeInlineHref("https://example.org/docs")).toBe("https://example.org/docs");
    expect(safeInlineHref("http://localhost:3000")).toBe("http://localhost:3000");
    expect(safeInlineHref("  https://example.org  ")).toBe("https://example.org");
    expect(safeInlineHref("mailto:info@example.org")).toBe("mailto:info@example.org");
    expect(safeInlineHref("MAILTO:info@example.org")).toBe("MAILTO:info@example.org");
    expect(safeInlineHref("#rm-phasen")).toBe("#rm-phasen");
    expect(safeInlineHref("/docs/guide")).toBe("/docs/guide");
    expect(safeInlineHref("./guide.md")).toBe("./guide.md");
    expect(safeInlineHref("../guide.md")).toBe("../guide.md");
    expect(safeInlineHref("docs/guide.md")).toBe("docs/guide.md");
  });

  it("blockiert unsichere Schemata, protokollrelative Ziele und Steuerzeichen", () => {
    expect(safeInlineHref("")).toBeNull();
    expect(safeInlineHref("   ")).toBeNull();
    expect(safeInlineHref("javascript:alert(1)")).toBeNull();
    expect(safeInlineHref("JAVASCRIPT:alert(1)")).toBeNull();
    expect(safeInlineHref("java\tscript:alert(1)")).toBeNull();
    expect(safeInlineHref("java\nscript:alert(1)")).toBeNull();
    expect(safeInlineHref("data:text/html,<script>alert(1)</script>")).toBeNull();
    expect(safeInlineHref("vbscript:msgbox(1)")).toBeNull();
    expect(safeInlineHref("file:///etc/passwd")).toBeNull();
    expect(safeInlineHref("ftp://example.org/file")).toBeNull();
    expect(safeInlineHref("//evil.example/path")).toBeNull();
    expect(safeInlineHref("\\\\evil.example\\share")).toBeNull();
  });
});

describe("projectFile", () => {
  it("findet die Datei im Projekt, auch mit Anker, Leerzeichen und Umwegen", () => {
    expect(projectFile("docs/plan.md")).toBe("docs/plan.md");
    expect(projectFile("./docs/../plan.md#ziele")).toBe("plan.md");
    expect(projectFile("/docs/mein%20plan.md?x=1")).toBe("docs/mein plan.md");
    expect(projectFile("100%.md")).toBe("100%.md");
  });

  it("lässt Anker, Adressen und Ziele außerhalb des Projekts aus", () => {
    for (const href of ["#ziel", "https://example.org/a.md", "mailto:a@b.de", "../geheim.md", "docs/../../geheim.md", "./"]) {
      expect(projectFile(href), href).toBeNull();
    }
  });
});

describe("parseInlineMd", () => {
  it("macht aus relativen Links Dateien im Projekt und aus Zielen außerhalb Text", () => {
    expect(parseInlineMd("Siehe [Plan](docs/plan.md) und [fremd](../geheim.md)")).toEqual([
      { type: "text", text: "Siehe " },
      { type: "file", label: "Plan", path: "docs/plan.md" },
      { type: "text", text: " und " },
      { type: "text", text: "fremd" },
    ]);
  });

  it.each(["Prüfe *.ts und *.rs", "src/*.ts, lib/*.rs", "**/*.ts und **/*.rs", "2 * 3 * 4 Stunden", "a*b*c"])(
    "lässt Sternchen in Mustern und Rechnungen stehen: %s",
    (text) => expect(parseInlineMd(text)).toEqual([{ type: "text", text }]),
  );

  it("parst fett, kursiv, durchgestrichen, Inline-Code und sichere Links", () => {
    const nodes = parseInlineMd(
      "Ein **fetter**, *kursiver*, ~~alter~~ `code`-Text mit [Doku](https://example.org) und [Anker](#ziel).",
    );
    expect(nodes).toEqual([
      { type: "text", text: "Ein " },
      { type: "strong", children: [{ type: "text", text: "fetter" }] },
      { type: "text", text: ", " },
      { type: "em", children: [{ type: "text", text: "kursiver" }] },
      { type: "text", text: ", " },
      { type: "del", children: [{ type: "text", text: "alter" }] },
      { type: "text", text: " " },
      { type: "code", text: "code" },
      { type: "text", text: "-Text mit " },
      { type: "link", label: "Doku", href: "https://example.org", external: true },
      { type: "text", text: " und " },
      { type: "link", label: "Anker", href: "#ziel", external: false },
      { type: "text", text: "." },
    ]);
  });

  it("lässt rohes HTML als reinen Text stehen und entschärft unsichere Links", () => {
    const nodes = parseInlineMd(
      '<img src=x onerror=alert(1)> [klick](javascript:alert(1)) [mail](mailto:a@b.de) <script>x</script>',
    );
    expect(nodes).toEqual([
      { type: "text", text: "<img src=x onerror=alert(1)> " },
      { type: "text", text: "klick" },
      { type: "text", text: " " },
      { type: "link", label: "mail", href: "mailto:a@b.de", external: false },
      { type: "text", text: " <script>x</script>" },
    ]);
  });

  it("unterstützt verschachtelte Auszeichnung und behält ungeschlossene Marker als Text", () => {
    const nodes = parseInlineMd("**fett mit `code` und *kursiv* innen** sowie 2 * 3 ~~offen");
    expect(nodes).toEqual([
      {
        type: "strong",
        children: [
          { type: "text", text: "fett mit " },
          { type: "code", text: "code" },
          { type: "text", text: " und " },
          { type: "em", children: [{ type: "text", text: "kursiv" }] },
          { type: "text", text: " innen" },
        ],
      },
      { type: "text", text: " sowie 2 * 3 ~~offen" },
    ]);
  });

  it("unterstützt ausgeglichene Klammern in URLs und lässt unvollständige Links als Text stehen", () => {
    const nodes = parseInlineMd("[Rust](https://de.wikipedia.org/wiki/Rust_(Programmiersprache)) und [offen](https://example.org");
    expect(nodes).toEqual([
      {
        type: "link",
        label: "Rust",
        href: "https://de.wikipedia.org/wiki/Rust_(Programmiersprache)",
        external: true,
      },
      { type: "text", text: " und [offen](https://example.org" },
    ]);
  });
});
