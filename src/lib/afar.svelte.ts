import type { Effort } from "#lib/effort";
import { fromPhone, type Asker as Explainer } from "#lib/explain.svelte";
import type { JourneyBrief, JourneyState, ProductPicture } from "#lib/journey";
import type { Asker } from "#lib/talk.svelte";

// „Mein Produkt“ am Handy (ADR-0078): ansehen, antworten, wünschen. Spiegel der
// Rust-Typen aus crates/devwerft-core/src/journey/afar.rs.

export interface RemoteJourney extends Pick<JourneyState, "running" | "live" | "steps"> {
  journey: JourneyBrief;
  /** Kennzeichen des Bildes, das bestätigt werden soll. */
  seen: string | null;
  /** Fehlt bei älteren Rechnern (ADR-0111). */
  effort?: Effort | null;
}

export type ProductStep =
  | { do: "confirm"; seen: string; keep: number[]; answers: number[] }
  | { do: "revise" | "wish"; text: string }
  | { do: "retry"; hint: string; ways?: Record<string, number> }
  | { do: "skip" | "continue" | "pause" };

interface Piece {
  data: string;
  total: number;
  mark: string;
}

/** So oft sieht das Handy nach, während gebaut wird und wenn alles ruht. */
const BUSY = 4_000;
const QUIET = 15_000;
/** Bytes je Stück, wie im Rust-Teil. */
const PIECE = 120_000;

/** Übersetzt die Auswahl auf der Karte in Nummern aus dem gezeigten Bild. */
export function choice(shown: ProductPicture, chosen: ProductPicture): { keep: number[]; answers: number[] } {
  return {
    keep: shown.features.flatMap((f, i) => (chosen.features.some((c) => c.title === f.title) ? [i] : [])),
    answers: shown.questions.map((q, i) => {
      const at = q.options.indexOf(chosen.questions[i]?.answer ?? "");
      return at < 0 ? q.recommended : at;
    }),
  };
}

const reason = (err: unknown) => String(err).replace(/^Error: /, "");

export class RemoteProduct {
  view = $state.raw<RemoteJourney | null>(null);
  error = $state<string | null>(null);
  busy = $state(false);
  #project: string | null = null;
  #ask: Asker;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Zählt Anfragen, damit eine späte Antwort keine neuere überschreibt. */
  #round = 0;
  #pictures = new Map<string, Promise<string>>();

  constructor(ask: Asker) {
    this.#ask = ask;
  }

  async open(project: string | null) {
    if (project === this.#project) return;
    this.#project = project;
    this.#pictures.clear();
    this.view = null;
    this.error = null;
    await this.refresh();
  }

  async refresh() {
    clearTimeout(this.#timer);
    const project = this.#project;
    if (!project) return;
    const round = ++this.#round;
    try {
      const view = await this.#ask<RemoteJourney>({ what: "product", project });
      if (round === this.#round) this.#show(view);
    } catch (err) {
      if (round === this.#round && project === this.#project) this.error = reason(err);
    }
    if (round === this.#round) this.#later();
  }

  #show(view: RemoteJourney) {
    // Nach einem neuen Probelauf heißen die Bilder gleich und zeigen Neues.
    if (view.journey.trial?.at !== this.view?.journey.trial?.at) this.#pictures.clear();
    this.view = view;
    this.error = null;
  }

  #later() {
    clearTimeout(this.#timer);
    if (this.#project) this.#timer = setTimeout(() => this.refresh(), this.view?.running ? BUSY : QUIET);
  }

  /** Schickt eine Entscheidung. `false`, wenn sie nicht galt. */
  async act(step: ProductStep): Promise<boolean> {
    const project = this.#project;
    if (!project || this.busy) return false;
    const round = ++this.#round;
    clearTimeout(this.#timer);
    this.busy = true;
    try {
      const view = await this.#ask<RemoteJourney>({ what: "product-step", project, step });
      if (round === this.#round) this.#show(view);
      return true;
    } catch (err) {
      if (project === this.#project) {
        // Meist hat sich der Stand geändert. Der neue soll neben dem Grund stehen.
        const why = reason(err);
        await this.refresh();
        if (project === this.#project) this.error = why;
      }
      return false;
    } finally {
      this.busy = false;
      if (round === this.#round) this.#later();
    }
  }

  async confirm(chosen: ProductPicture): Promise<boolean> {
    const view = this.view;
    if (!view?.seen || !view.journey.picture) return false;
    return this.act({ do: "confirm", seen: view.seen, ...choice(view.journey.picture, chosen) });
  }

  /** Erklärt die Fragen zum gezeigten Bild (ADR-0107). */
  get explainer(): Explainer | null {
    const project = this.#project;
    const seen = this.view?.seen;
    return project && seen ? fromPhone(this.#ask, { what: "explain-picture", project, seen }) : null;
  }

  /** Ein Bild als `data:`-Adresse. Jedes wird nur einmal geholt. */
  picture = (name: string): Promise<string> => {
    const project = this.#project;
    if (!project) return Promise.reject(new Error("closed"));
    let picture = this.#pictures.get(name);
    if (!picture) {
      picture = this.#fetch(project, name).catch(() => this.#fetch(project, name));
      this.#pictures.set(name, picture);
      picture.catch(() => this.#pictures.delete(name));
    }
    return picture;
  };

  async #fetch(project: string, name: string): Promise<string> {
    let data = "";
    let mark: string | null = null;
    for (let from = 0; ; from += PIECE) {
      const piece: Piece = await this.#ask<Piece>({ what: "product-picture", project, name, from });
      if (mark !== null && piece.mark !== mark) throw new Error("changed");
      mark = piece.mark;
      data += piece.data;
      if (from + PIECE >= piece.total) return `data:image/png;base64,${data}`;
    }
  }
}
