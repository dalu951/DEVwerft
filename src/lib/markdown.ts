// Reiner Markdown-AST-Parser ohne HTML-Ausgabe (kein `{@html}`, kein XSS).

export type InlineNode =
  | { type: "text"; text: string }
  | { type: "strong"; children: InlineNode[] }
  | { type: "em"; children: InlineNode[] }
  | { type: "code"; text: string }
  | { type: "link"; label: string; href: string };

export type BlockNode =
  | { type: "heading"; level: number; children: InlineNode[] }
  | { type: "paragraph"; children: InlineNode[] }
  | { type: "code"; lang: string; text: string }
  | { type: "quote"; children: InlineNode[] }
  | { type: "list"; ordered: boolean; items: InlineNode[][] }
  | { type: "hr" };

/** Erlaubt ausschließlich http:// und https:// als Link-Ziel. */
export function safeHref(raw: string): string | null {
  const trimmed = raw.trim();
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  return null;
}

/**
 * Ende einer Auszeichnung, die bei `start` mit `mark` (`*` oder `**`) beginnt, sonst -1.
 * Sternchen in Dateimustern (`*.ts und *.rs`) und Rechnungen (`2 * 3 * 4`) bleiben Text.
 */
export function emphasisEnd(input: string, start: number, mark: "*" | "**"): number {
  const from = start + mark.length;
  const word = /[\p{L}\p{N}]/u;
  // Auszeichnung beginnt am Wortanfang, ein Muster mitten im Wort oder Pfad.
  if (/[\s./\\,;:!?)]/.test(input[from] ?? " ")) return -1;
  if (mark === "*" && input[from] === "*") return -1;
  if (mark === "*" && /[\p{L}\p{N}/\\]/u.test(input[start - 1] ?? " ")) return -1;
  for (let end = input.indexOf(mark, from + 1); end !== -1; end = input.indexOf(mark, end + mark.length)) {
    if (/[\s/\\]/.test(input[end - 1])) continue;
    if (mark === "*" && word.test(input[end + 1] ?? " ")) continue;
    return end;
  }
  return -1;
}

export function parseInline(input: string): InlineNode[] {
  const nodes: InlineNode[] = [];
  let i = 0;
  let plain = "";

  const flush = () => {
    if (plain) {
      nodes.push({ type: "text", text: plain });
      plain = "";
    }
  };

  while (i < input.length) {
    // Inline-Code `...`
    if (input[i] === "`") {
      const end = input.indexOf("`", i + 1);
      if (end > i + 1) {
        flush();
        nodes.push({ type: "code", text: input.slice(i + 1, end) });
        i = end + 1;
        continue;
      }
    }
    // Links [label](url)
    if (input[i] === "[") {
      const mid = input.indexOf("](", i + 1);
      if (mid > i + 1) {
        const end = input.indexOf(")", mid + 2);
        if (end > mid + 2) {
          const label = input.slice(i + 1, mid);
          const url = safeHref(input.slice(mid + 2, end));
          flush();
          if (url) {
            nodes.push({ type: "link", label, href: url });
          } else {
            nodes.push({ type: "text", text: label });
          }
          i = end + 1;
          continue;
        }
      }
    }
    // Fett **...**
    if (input.startsWith("**", i)) {
      const end = emphasisEnd(input, i, "**");
      if (end !== -1) {
        flush();
        nodes.push({ type: "strong", children: parseInline(input.slice(i + 2, end)) });
        i = end + 2;
        continue;
      }
    }
    // Kursiv *...*
    if (input[i] === "*") {
      const end = emphasisEnd(input, i, "*");
      if (end !== -1) {
        flush();
        nodes.push({ type: "em", children: parseInline(input.slice(i + 1, end)) });
        i = end + 1;
        continue;
      }
    }
    plain += input[i];
    i++;
  }
  flush();
  return nodes;
}

export function parseMarkdown(source: string): BlockNode[] {
  const lines = source.replace(/\r\n/g, "\n").split("\n");
  const blocks: BlockNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // Leerzeilen überspringen
    if (!line.trim()) {
      i++;
      continue;
    }

    // Codeblock ```
    const fence = /^```([^\s`]*)\s*$/.exec(line);
    if (fence) {
      const lang = fence[1] ?? "";
      const body: string[] = [];
      i++;
      while (i < lines.length && !lines[i].startsWith("```")) {
        body.push(lines[i]);
        i++;
      }
      if (i < lines.length) i++;
      blocks.push({ type: "code", lang, text: body.join("\n") });
      continue;
    }

    // Trennlinie
    if (/^\s*(?:-{3,}|\*{3,}|_{3,})\s*$/.test(line)) {
      blocks.push({ type: "hr" });
      i++;
      continue;
    }

    // Überschrift
    const heading = /^(#{1,6})\s+(.*)$/.exec(line);
    if (heading) {
      blocks.push({ type: "heading", level: heading[1].length, children: parseInline(heading[2].trim()) });
      i++;
      continue;
    }

    // Zitat
    if (/^>\s?/.test(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length && /^>\s?/.test(lines[i])) {
        quoteLines.push(lines[i].replace(/^>\s?/, ""));
        i++;
      }
      blocks.push({ type: "quote", children: parseInline(quoteLines.join(" ").trim()) });
      continue;
    }

    // Ungeordnete Liste
    if (/^\s*[-*+]\s+/.test(line)) {
      const items: InlineNode[][] = [];
      while (i < lines.length && /^\s*[-*+]\s+/.test(lines[i])) {
        items.push(parseInline(lines[i].replace(/^\s*[-*+]\s+/, "").trim()));
        i++;
      }
      blocks.push({ type: "list", ordered: false, items });
      continue;
    }

    // Geordnete Liste
    if (/^\s*\d+\.\s+/.test(line)) {
      const items: InlineNode[][] = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(parseInline(lines[i].replace(/^\s*\d+\.\s+/, "").trim()));
        i++;
      }
      blocks.push({ type: "list", ordered: true, items });
      continue;
    }

    // Absatz
    const para: string[] = [line.trim()];
    i++;
    while (
      i < lines.length &&
      lines[i].trim() &&
      !/^(?:```|#{1,6}\s|>\s?|\s*[-*+]\s+|\s*\d+\.\s+|\s*(?:-{3,}|\*{3,}|_{3,})\s*$)/.test(lines[i])
    ) {
      para.push(lines[i].trim());
      i++;
    }
    blocks.push({ type: "paragraph", children: parseInline(para.join(" ")) });
  }
  return blocks;
}
