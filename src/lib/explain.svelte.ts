// Auswahlfragen in einfachen Worten erklären (ADR-0107). Spiegel der Rust-Typen
// aus crates/devwerft-core/src/explain.
import { SvelteMap } from "svelte/reactivity";
import { withBudget } from "#lib/budget.svelte";
import type { HarnessKind } from "#lib/harness";
import { i18n } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

export interface Choice {
  question: string;
  options: { label: string; description?: string }[];
}

/** Wer gefragt hat, wo und worum es dort geht. */
export interface Asker {
  project: string;
  harness: HarnessKind | null;
  /** Kennung der Unterhaltung, falls der Agent hier nicht bekannt ist. */
  record?: string | null;
  topic: string;
}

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
    return JSON.stringify([i18n.locale, by.project, by.topic, choice.question, options]);
  }

  get(choice: Choice, by: Asker): Entry | undefined {
    return this.#entries.get(this.#key(choice, by));
  }

  /** Fragt den Agenten, außer die Erklärung ist da oder schon unterwegs. */
  async ask(choice: Choice, by: Asker): Promise<void> {
    const key = this.#key(choice, by);
    const known = this.#entries.get(key);
    if (known && known.state !== "failed") return;
    this.#entries.set(key, { state: "busy" });
    const { project, harness, record = null, topic } = by;
    const language = i18n.locale;
    try {
      const explanation = await withBudget(project, (overBudget) =>
        invoke<Explanation>("explain_choice", { project, harness, record, choice: { ...choice, topic }, language, overBudget }),
      );
      this.#entries.set(key, { state: "done", explanation });
    } catch (err) {
      this.#entries.set(key, { state: "failed", error: String(err).replace(/^Error: /, "") });
    }
  }
}

export const explanations = new Explanations();
