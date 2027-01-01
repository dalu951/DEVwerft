import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { ProductStep } from "#lib/afar.svelte";
import type { SessionSummary } from "#lib/companion";
import type { Entry, SessionStatus } from "#lib/history";
import { joinDrafts } from "#lib/queue.svelte";

// Eine Unterhaltung am Handy: lesen und weiterschreiben (ADR-0078). Spiegel der
// Rust-Typen aus src-tauri/src/commands/remote.rs.

/** Eine frühere Unterhaltung in der Liste eines Projekts. */
export interface Past {
  id: string;
  title: string;
  agent: string;
  status: SessionStatus;
  updated_at: number;
  turns: number;
}

/** Ein Stück einer Unterhaltung und wie es um sie steht. */
export interface Page {
  id: string;
  title: string;
  project: string;
  agent: string;
  status: SessionStatus;
  /** Nummer des laufenden Auftrags, zum Antworten und Anhalten. */
  session: number | null;
  can_follow: boolean;
  /** Nachrichten, die der Agent noch nicht hat. */
  waiting: { id: string; text: string }[];
  /** Nummer des ersten Eintrags in `entries`. */
  first: number;
  total: number;
  entries: Entry[];
  /** Der Verlauf ist voll, Nummern verschieben sich. */
  shifting: boolean;
}

export type Ask =
  | { what: "history"; project: string }
  | { what: "conversation"; id: string; from?: number; before?: number }
  | { what: "follow-up"; conversation: string; text: string }
  | { what: "withdraw"; conversation: string; message: string }
  | { what: "send-waiting"; conversation: string }
  | { what: "resume"; id: string; text: string }
  | { what: "product"; project: string }
  | { what: "product-picture"; project: string; name: string; from: number }
  | { what: "product-step"; project: string; step: ProductStep }
  | { what: "changes" | "checks"; project: string }
  | { what: "change"; project: string; key: string }
  | { what: "explain-request"; session: number; request: string; question: number; language: string }
  | { what: "explain-picture"; project: string; seen: string; question: number; language: string }
  | { what: "begin"; key: string; name: string; idea: string; language: string; photos: string[] }
  | { what: "begin-photo"; key: string; photo: string; from: number; total: number; data: string }
  | { what: "pins"; project: string }
  | { what: "pin-note"; project: string; pin: number; text: string }
  | { what: "pin-stop" | "pin-go-on"; project: string; pin: number | null };

export type Asker = <T>(ask: Ask) => Promise<T>;

/** Mehr passt nicht sicher in eine Nachricht an den Rechner. */
export const MAX_MESSAGE = 20_000;
/** Höchstens so oft holt das Handy während der Arbeit nach. */
const PAUSE = 800;

/** Legt ein neues Stück über das, was schon da ist. */
export function merge(seen: Page | null, page: Page): Page {
  if (!seen || seen.id !== page.id || page.shifting) return page;
  const seenEnd = seen.first + seen.entries.length;
  const pageEnd = page.first + page.entries.length;
  if (page.first > seenEnd || pageEnd < seen.first) return page;
  const before = seen.entries.slice(0, Math.max(0, page.first - seen.first));
  const after = seen.entries.slice(pageEnd - seen.first, Math.max(0, page.total - seen.first));
  return { ...page, first: Math.min(seen.first, page.first), entries: [...before, ...page.entries, ...after] };
}

/** Ab wo sich ein Eintrag noch ändern kann. `null`: alles neu holen. */
export function refreshFrom(seen: Page): number | null {
  if (seen.shifting) return null;
  const spots = [seen.total - 3];
  const open = seen.entries.findIndex((e) => e.type === "request" && e.answered === null);
  const tool = seen.entries.findLastIndex((e) => e.type === "tool");
  for (const at of [open, tool]) if (at >= 0) spots.push(seen.first + at);
  return Math.max(seen.first, Math.min(...spots));
}

/** Jeder Auftrag hat am Rechner eine eigene Nummer. Hier zählt die Unterhaltung. */
export function rows(sessions: SessionSummary[]): SessionSummary[] {
  const known = new SvelteSet<string>();
  return sessions.filter((s) => {
    if (!s.conversation) return true;
    if (known.has(s.conversation)) return false;
    known.add(s.conversation);
    return true;
  });
}

const reason = (err: unknown) => String(err).replace(/^Error: /, "");

export class Talk {
  view = $state.raw<Page | null>(null);
  error = $state<string | null>(null);
  busy = $state(false);
  draft = $state("");
  #id: string | null = null;
  #drafts = new SvelteMap<string, string>();
  #ask: Asker;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #loading = false;
  #again = false;

  constructor(ask: Asker) {
    this.#ask = ask;
  }

  async open(id: string | null) {
    if (id === this.#id) return;
    if (this.#id) this.#drafts.set(this.#id, this.draft);
    clearTimeout(this.#timer);
    this.#timer = undefined;
    this.#id = id;
    this.#loading = this.#again = false;
    this.view = null;
    this.error = null;
    this.draft = (id && this.#drafts.get(id)) || "";
    await this.refresh();
  }

  /** Es gibt vermutlich Neues. Viele Anstöße werden zu einer Anfrage. */
  touch() {
    if (!this.#id) return;
    if (this.#loading) this.#again = true;
    else
      this.#timer ??= setTimeout(() => {
        this.#timer = undefined;
        this.refresh();
      }, PAUSE);
  }

  async refresh() {
    const id = this.#id;
    if (!id) return;
    const from = this.view ? refreshFrom(this.view) : null;
    this.#loading = true;
    await this.#load(id, from === null ? {} : { from });
    if (id !== this.#id) return;
    this.#loading = false;
    if (this.#again) {
      this.#again = false;
      this.touch();
    }
  }

  async earlier() {
    if (this.#id && this.view && this.view.first > 0) await this.#load(this.#id, { before: this.view.first });
  }

  async #load(id: string, part: { from?: number; before?: number }) {
    try {
      const page = await this.#ask<Page>({ what: "conversation", id, ...part });
      if (id !== this.#id) return;
      this.view = merge(this.view, page);
      this.error = null;
    } catch (err) {
      if (id === this.#id) this.error = reason(err);
    }
  }

  /** Schickt den Entwurf. Kommt er nicht an, steht er wieder da. */
  async send() {
    const id = this.#id;
    const text = this.draft;
    if (!id || !text.trim()) return;
    // Sofort leeren: Wer schon weiterschreibt, soll nichts verlieren.
    this.draft = "";
    if (await this.#act({ what: "follow-up", conversation: id, text: text.trim() })) return;
    if (id === this.#id) this.draft = joinDrafts(text, this.draft);
    else this.#drafts.set(id, joinDrafts(text, this.#drafts.get(id) ?? ""));
  }

  async withdraw(message: string) {
    if (this.#id) await this.#act({ what: "withdraw", conversation: this.#id, message });
  }

  async sendWaiting() {
    if (this.#id) await this.#act({ what: "send-waiting", conversation: this.#id });
  }

  async #act(ask: Ask): Promise<boolean> {
    this.busy = true;
    try {
      await this.#ask(ask);
      await this.refresh();
      return true;
    } catch (err) {
      this.error = reason(err);
      return false;
    } finally {
      this.busy = false;
    }
  }
}
