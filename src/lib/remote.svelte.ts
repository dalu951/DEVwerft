import type { Ask, Asker } from "#lib/talk.svelte";

/** So oft sieht das Handy nach, während gearbeitet wird und wenn alles ruht. */
const BUSY = 4_000;
const QUIET = 15_000;

const reason = (err: unknown) => String(err).replace(/^Error: /, "");

/** Ein Stand am Rechner, den das Handy offen hat und nachlädt (ADR-0078). */
export abstract class Remote<View> {
  view = $state.raw<View | null>(null);
  error = $state<string | null>(null);
  busy = $state(false);
  protected project: string | null = null;
  protected ask: Asker;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Zählt Anfragen, damit eine späte Antwort keine neuere überschreibt. */
  #round = 0;

  constructor(ask: Asker) {
    this.ask = ask;
  }

  protected abstract look(project: string): Ask;
  /** Ändert sich gerade viel? */
  protected abstract works(view: View): boolean;

  async open(project: string | null) {
    if (project === this.project) return;
    this.project = project;
    this.view = null;
    this.error = null;
    await this.refresh();
  }

  async refresh() {
    clearTimeout(this.#timer);
    const project = this.project;
    if (!project) return;
    const round = ++this.#round;
    try {
      const view = await this.ask<View>(this.look(project));
      if (round === this.#round) this.show(view);
    } catch (err) {
      if (round === this.#round && project === this.project) this.error = reason(err);
    }
    if (round === this.#round) this.#later();
  }

  protected show(view: View) {
    this.view = view;
    this.error = null;
  }

  #later() {
    clearTimeout(this.#timer);
    if (this.project) this.#timer = setTimeout(() => this.refresh(), this.view && this.works(this.view) ? BUSY : QUIET);
  }

  /** Schickt eine Entscheidung, deren Antwort der neue Stand ist. `false`, wenn sie nicht galt. */
  protected async decide(ask: (project: string) => Ask): Promise<boolean> {
    const project = this.project;
    if (!project || this.busy) return false;
    const round = ++this.#round;
    clearTimeout(this.#timer);
    this.busy = true;
    try {
      const view = await this.ask<View>(ask(project));
      if (round === this.#round) this.show(view);
      return true;
    } catch (err) {
      if (project === this.project) {
        // Meist hat sich der Stand geändert. Der neue soll neben dem Grund stehen.
        const why = reason(err);
        await this.refresh();
        if (project === this.project) this.error = why;
      }
      return false;
    } finally {
      this.busy = false;
      if (round === this.#round) this.#later();
    }
  }
}
