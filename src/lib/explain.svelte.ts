// Auswahlfragen in einfachen Worten erklären (ADR-0107). Spiegel der Rust-Typen
// aus crates/devwerft-core/src/explain.
import { SvelteMap } from "svelte/reactivity";
import { withBudget } from "#lib/budget.svelte";
import type { HarnessKind } from "#lib/harness";
import { i18n } from "#lib/i18n/index.svelte";
import type { Asker as AskDesktop } from "#lib/talk.svelte";
import { invoke } from "#lib/tauri";

export interface Choice {
  question: string;
  options: { label: string; description?: string }[];
}

/** Wer gefragt hat, wo und worum es dort geht. */
export type Asker = Near | Afar;

interface Near {
  project: string;
  harness: HarnessKind | null;
  /** Kennung der Unterhaltung, falls der Agent hier nicht bekannt ist. */
  record?: string | null;
  topic: string;
}

/** Am Handy. Es nennt dem Rechner nur, welche Frage gemeint ist. */
interface Afar {
  id: string;
  ask: (nr: number, language: string) => Promise<Explanation>;
}

type About = { what: "explain-request"; session: number; request: string } | { what: "explain-picture"; project: string; seen: string };

export const fromPhone = (ask: AskDesktop, about: About): Asker => ({
  id: JSON.stringify(about),
  ask: (question, language) => ask<Explanation>({ ...about, question, language }),
});

export interface Explanation {
  about: string;
  /** Je Möglichkeit eine, in derselben Reihenfolge. */
  options: { meaning: string; good: string; mind: string }[];
  advice: string;
}

export type Entry = { state: "busy" } | { state: "done"; explanation: Explanation } | { state: "failed"; error: string };

/**
 * Merkt sich Erklärungen, solange die App läuft. Wer die Ansicht wechselt, wartet
 * und bezahlt nicht noch einmal.
 */
class Explanations {
  #entries = new SvelteMap<string, Entry>();

  #key(choice: Choice, by: Asker): string {
    const options = choice.options.map((o) => [o.label, o.description ?? ""]);
    const place = "ask" in by ? [by.id] : [by.project, by.topic];
    return JSON.stringify([i18n.locale, place, choice.question, options]);
  }

  get(choice: Choice, by: Asker): Entry | undefined {
    return this.#entries.get(this.#key(choice, by));
  }

  /** Fragt den Agenten, außer die Erklärung ist da oder schon unterwegs. `nr` zählt die Fragen einer Karte. */
  async ask(choice: Choice, by: Asker, nr = 0): Promise<void> {
    const key = this.#key(choice, by);
    const known = this.#entries.get(key);
    if (known && known.state !== "failed") return;
    this.#entries.set(key, { state: "busy" });
    const language = i18n.locale;
    try {
      const explanation = await ("ask" in by ? by.ask(nr, language) : this.#near(choice, by, language));
      this.#entries.set(key, { state: "done", explanation });
    } catch (err) {
      this.#entries.set(key, { state: "failed", error: String(err).replace(/^Error: /, "") });
    }
  }

  #near(choice: Choice, { project, harness, record = null, topic }: Near, language: string): Promise<Explanation> {
    return withBudget(project, (overBudget) =>
      invoke<Explanation>("explain_choice", { project, harness, record, choice: { ...choice, topic }, language, overBudget }),
    );
  }
}

export const explanations = new Explanations();
