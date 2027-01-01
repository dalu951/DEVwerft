// Reiner Inline-Markdown-AST-Parser für die Roadmap-Übersicht (kein `{@html}`, kein XSS).
import { emphasisEnd, safeHref } from "#lib/markdown";

export type InlineMdNode =
  | { type: "text"; text: string }
  | { type: "strong"; children: InlineMdNode[] }
  | { type: "em"; children: InlineMdNode[] }
  | { type: "del"; children: InlineMdNode[] }
  | { type: "code"; text: string }
  | { type: "link"; label: string; href: string; external: boolean }
  /** Datei im Projekt, `path` ist relativ zu dessen Ordner. */
  | { type: "file"; label: string; path: string };

/**
 * Prüft Linkziele für Inline-Markdown:
 * erlaubt `http://`, `https://`, `mailto:` sowie relative `#`-Anker und Pfade.
 */
export function safeInlineHref(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  // Steuerzeichen (z. B. Tab/Newline in `java\tscript:`) abweisen.
  for (let i = 0; i < trimmed.length; i++) {
    const code = trimmed.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f) return null;
  }
  const httpUrl = safeHref(trimmed);
  if (httpUrl) return httpUrl;
  if (/^mailto:[^\s]+$/i.test(trimmed)) return trimmed;
  if (trimmed.startsWith("//") || trimmed.startsWith("\\\\")) return null;
  if (trimmed.startsWith("#")) return trimmed;
  // Relative Pfade ohne eigenes URI-Schema vor `/`, `?` oder `#`.
  const prefix = trimmed.split(/[/?#]/, 1)[0];
  if (!prefix.includes(":")) return trimmed;
  return null;
}

/** Datei im Projekt zu einem relativen Linkziel, sonst null (Anker, Adressen, Ziele außerhalb). */
export function projectFile(href: string): string | null {
  if (href.startsWith("#") || /^[a-z][a-z\d+.-]*:/i.test(href)) return null;
  let path = href.split(/[?#]/, 1)[0];
  try {
    path = decodeURIComponent(path);
  } catch {
    // Ein einzelnes % gehört zum Dateinamen.
  }
  const parts: string[] = [];
  for (const part of path.split(/[/\\]/)) {
    if (part === "..") {
      if (!parts.pop()) return null;
    } else if (part && part !== ".") parts.push(part);
  }
  return parts.join("/") || null;
}

export function parseInlineMd(input: string): InlineMdNode[] {
  const nodes: InlineMdNode[] = [];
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
    // Links [label](url) mit Unterstützung für ausgeglichene Klammern in URLs
    if (input[i] === "[") {
      const mid = input.indexOf("](", i + 1);
      if (mid > i + 1) {
        let depth = 1;
        let end = mid + 2;
        while (end < input.length && depth > 0) {
          if (input[end] === "(") depth++;
          else if (input[end] === ")") depth--;
          if (depth > 0) end++;
        }
        if (depth === 0 && end > mid + 2) {
          const label = input.slice(i + 1, mid);
          const href = safeInlineHref(input.slice(mid + 2, end));
          flush();
          const path = href && projectFile(href);
          if (path) {
            nodes.push({ type: "file", label, path });
          } else if (href && /^(#|[a-z]+:)/i.test(href)) {
            nodes.push({ type: "link", label, href, external: /^https?:\/\//i.test(href) });
          } else {
            nodes.push({ type: "text", text: label });
          }
          i = end + 1;
          continue;
        }
      }
    }
    // Durchgestrichen ~~...~~
    if (input.startsWith("~~", i)) {
      const end = input.indexOf("~~", i + 2);
      if (end > i + 2) {
        flush();
        nodes.push({ type: "del", children: parseInlineMd(input.slice(i + 2, end)) });
        i = end + 2;
        continue;
      }
    }
    // Fett **...**
    if (input.startsWith("**", i)) {
      const end = emphasisEnd(input, i, "**");
      if (end !== -1) {
        flush();
        nodes.push({ type: "strong", children: parseInlineMd(input.slice(i + 2, end)) });
        i = end + 2;
        continue;
      }
    }
    // Kursiv *...*
    if (input[i] === "*") {
      const end = emphasisEnd(input, i, "*");
      if (end !== -1) {
        flush();
        nodes.push({ type: "em", children: parseInlineMd(input.slice(i + 1, end)) });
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
