import type { Effort } from "#lib/effort";
import { fromPhone, type Asker as Explainer } from "#lib/explain.svelte";
import type { JourneyBrief, JourneyState, ProductPicture } from "#lib/journey";
import { Remote } from "#lib/remote.svelte";
import type { UptimeState } from "#lib/uptime";

// „Mein Produkt“ am Handy (ADR-0078): ansehen, antworten, wünschen. Spiegel der
// Rust-Typen aus crates/devwerft-core/src/journey/afar.rs.

export interface RemoteJourney extends Pick<JourneyState, "running" | "live" | "steps"> {
  journey: JourneyBrief;
  /** Kennzeichen des Bildes, das bestätigt werden soll. */
  seen: string | null;
  /** Fehlt bei älteren Rechnern (ADR-0111). */
  effort?: Effort | null;
  /** Läuft das veröffentlichte Produkt noch? Fehlt bei älteren Rechnern (ADR-0144). */
  uptime?: UptimeState | null;
}

export type ProductStep =
  | { do: "confirm"; seen: string; keep: number[]; answers: number[] }
  | { do: "revise" | "wish"; text: string }
  | { do: "retry"; hint: string; ways?: Record<string, number> }
  | { do: "skip" | "continue" | "pause" | "mend" };

interface Piece {
  data: string;
  total: number;
  mark: string;
}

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

export class RemoteProduct extends Remote<RemoteJourney> {
  #pictures = new Map<string, Promise<string>>();

  protected look = (project: string) => ({ what: "product", project }) as const;
  protected works = (view: RemoteJourney) => view.running;

  override async open(project: string | null) {
    if (project !== this.project) this.#pictures.clear();
    await super.open(project);
  }

  protected override show(view: RemoteJourney) {
    // Nach einem neuen Probelauf heißen die Bilder gleich und zeigen Neues.
    if (view.journey.trial?.at !== this.view?.journey.trial?.at) this.#pictures.clear();
    super.show(view);
  }

  /** Schickt eine Entscheidung. `false`, wenn sie nicht galt. */
  act(step: ProductStep): Promise<boolean> {
    return this.decide((project) => ({ what: "product-step", project, step }));
  }

  async confirm(chosen: ProductPicture): Promise<boolean> {
    const view = this.view;
    if (!view?.seen || !view.journey.picture) return false;
    return this.act({ do: "confirm", seen: view.seen, ...choice(view.journey.picture, chosen) });
  }

  /** Erklärt die Fragen zum gezeigten Bild (ADR-0107). */
  get explainer(): Explainer | null {
    const project = this.project;
    const seen = this.view?.seen;
    return project && seen ? fromPhone(this.ask, { what: "explain-picture", project, seen }) : null;
  }

  /** Ein Bild als `data:`-Adresse. Jedes wird nur einmal geholt. */
  picture = (name: string): Promise<string> => {
    const project = this.project;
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
      const piece: Piece = await this.ask<Piece>({ what: "product-picture", project, name, from });
      if (mark !== null && piece.mark !== mark) throw new Error("changed");
      mark = piece.mark;
      data += piece.data;
      if (from + PIECE >= piece.total) return `data:image/png;base64,${data}`;
    }
  }
}
