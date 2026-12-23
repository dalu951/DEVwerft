import { resetText } from "#lib/checkpoint";
import { invoke } from "@tauri-apps/api/core";
import type { FlowEvent, FlowRecord, FlowSummary } from "#lib/flow";
import type { HarnessKind } from "#lib/harness";
import type { Entry, SessionRecord, SessionSummary } from "#lib/history";
import type { Locale } from "#lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/history/archive.rs (ADR-0066)

export type ItemKind = "session" | "flow";

export interface ItemRef {
  kind: ItemKind;
  id: string;
}

export interface SnippetPart {
  text: string;
  hit: boolean;
}

interface Found {
  size: number;
  snippet: SnippetPart[];
}

export type ArchiveItem = Found & ({ kind: "session"; summary: SessionSummary } | { kind: "flow"; summary: FlowSummary });

export interface Page {
  items: ArchiveItem[];
  total: number;
}

export interface Amount {
  items: number;
  bytes: number;
}

export interface ArchiveSettings {
  after_days: number | null;
  amounts: { history: Amount; trash: Amount };
}

/** Unterhaltung aus dem Terminal, die sich übernehmen lässt. */
export interface Offer {
  harness: HarnessKind;
  id: string;
  title: string;
  started_at: number;
  updated_at: number;
}

export interface Handoff {
  project: string;
  from: HarnessKind;
  brief: string;
}

export const archiveApi = {
  list: (project: string | null, limit: number) => invoke<Page>("archive_list", { project, limit }),
  search: (query: string, project: string | null) => invoke<ArchiveItem[]>("archive_search", { query, project }),
  /** Legt in den Papierkorb, löscht nichts. */
  discard: (item: ItemRef) => invoke<void>("archive_discard", { item }),
  trash: () => invoke<Page>("archive_trash"),
  restore: (item: ItemRef) => invoke<void>("archive_restore", { item }),
  /** Löscht endgültig, `null`: den ganzen Papierkorb. Vorher nachfragen. */
  purge: (items: ItemRef[] | null) => invoke<number>("archive_purge", { items }),
  settings: () => invoke<ArchiveSettings>("archive_settings"),
  due: (afterDays: number) => invoke<Amount>("archive_due", { afterDays }),
  setRule: (afterDays: number | null) => invoke<number>("archive_set_rule", { afterDays }),
  handoff: (item: ItemRef, language: Locale) => invoke<Handoff>("archive_handoff", { item, language }),
  offers: (project: string) => invoke<Offer[]>("terminal_offers", { project }),
  adopt: (project: string, offer: Offer, historyId: string) =>
    invoke<SessionSummary>("terminal_adopt", { project, harness: offer.harness, id: offer.id, historyId }),
};

export const refOf = (item: ArchiveItem): ItemRef => ({ kind: item.kind, id: item.summary.id });
export const keyOf = (item: ArchiveItem): string => `${item.kind}:${item.summary.id}`;

/** Fristen zur Auswahl. Eine von Hand eingetragene Frist bleibt wählbar. */
export function dayChoices(current: number | null): number[] {
  const days = [30, 90, 180, 365];
  return current === null || days.includes(current) ? days : [...days, current].sort((a, b) => a - b);
}

/** Suchwörter wie im Rust-Kern: Text in Anführungszeichen bleibt zusammen. */
export function searchWords(query: string): string[] {
  return query
    .split(/["„“”]/)
    .flatMap((part, i) => (i % 2 ? [part.trim()] : part.split(/\s+/)))
    .filter(Boolean)
    .slice(0, 12);
}

/** Kleinbuchstaben ohne Akzente, dazu die Stelle jedes Zeichens im Original. */
function fold(text: string): { plain: string; at: number[] } {
  let plain = "";
  const at: number[] = [];
  let index = 0;
  for (const char of text) {
    const simple = char.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
    for (let i = 0; i < simple.length; i++) at.push(index);
    plain += simple;
    index += char.length;
  }
  at.push(index);
  return { plain, at };
}

/** Teilt einen Text an den Fundstellen, ohne ihn zu verändern. */
export function marks(text: string, words: string[]): SnippetPart[] {
  const { plain, at } = fold(text);
  const spans: [number, number][] = [];
  for (const word of words) {
    const needle = fold(word).plain;
    if (!needle) continue;
    for (let from = plain.indexOf(needle); from !== -1; from = plain.indexOf(needle, from + needle.length)) {
      spans.push([at[from], at[from + needle.length]]);
    }
  }
  spans.sort((a, b) => a[0] - b[0]);
  const parts: SnippetPart[] = [];
  let done = 0;
  for (const [from, to] of spans) {
    if (to <= done) continue;
    const start = Math.max(from, done);
    if (start > done) parts.push({ text: text.slice(done, start), hit: false });
    parts.push({ text: text.slice(start, to), hit: true });
    done = to;
  }
  if (done < text.length) parts.push({ text: text.slice(done), hit: false });
  return parts;
}

export type Line =
  | { type: "task" | "text" | "note" | "plan"; text: string; /** Namen der Anhänge (ADR-0065). */ files?: string[] }
  | { type: "tool"; name: string; text: string; failed: boolean }
  | { type: "result"; success: boolean; text: string };

function sessionLine(entry: Entry): Line[] {
  switch (entry.type) {
    case "task":
      return [entry.files?.length ? { type: "task", text: entry.text, files: entry.files } : { type: "task", text: entry.text }];
    case "text":
      return [{ type: entry.type, text: entry.text }];
    case "tool":
      return [{ type: "tool", name: entry.name, text: entry.detail, failed: entry.failed }];
    case "notice":
      return [{ type: "note", text: entry.text }];
    case "request": {
      const event = entry.event;
      const asked =
        event.kind === "question"
          ? event.questions.map((q) => q.question).join("\n")
          : event.kind === "approval"
            ? `${event.tool} ${event.detail}`.trim()
            : "";
      return [{ type: "note", text: [asked, entry.answered].filter(Boolean).join("\n") }];
    }
    case "reset":
      return [{ type: "note", text: resetText(entry.task) }];
    case "result":
      return [{ type: "result", success: entry.success, text: entry.summary }];
  }
}

function flowLine(event: FlowEvent): Line[] {
  switch (event.kind) {
    case "plan":
      return [{ type: "plan", text: event.text }];
    case "phase":
      return event.state !== "running" && event.detail ? [{ type: "text", text: event.detail }] : [];
    case "retry":
      return event.reason ? [{ type: "note", text: event.reason }] : [];
    case "activity":
      return [{ type: "tool", name: event.tool, text: event.detail, failed: false }];
    case "finished":
      return [{ type: "result", success: event.success, text: event.summary }];
    default:
      return [];
  }
}

/** Eine Sitzung oder ein Ablauf als lesbare Zeilen. */
export function sessionLines(record: SessionRecord): Line[] {
  return record.entries.flatMap(sessionLine);
}

export function flowLines(record: FlowRecord): Line[] {
  const goal = [record.title, record.goal].filter((text, i, all) => text && all.indexOf(text) === i);
  return [{ type: "task", text: goal.join("\n\n") }, ...record.events.flatMap(flowLine)];
}
