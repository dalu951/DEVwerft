// Ändern per Klick in der Vorschau (ADR-0071). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/preview und src-tauri/src/commands/preview.rs.
import { SvelteMap } from "svelte/reactivity";
import { invoke } from "#lib/tauri";
import { attachmentsApi, type Attachment } from "#lib/attachments.svelte";
import { designApi, type ContrastProblem, type DesignChoice, type FontKind } from "#lib/design";
import { newHistoryId } from "#lib/history";
import { t, said } from "#lib/i18n/index.svelte";
import type { JourneyState } from "#lib/journey";

export type ElementKind = "button" | "link" | "heading" | "image" | "field" | "page" | "text" | "area";

/** Ein sichtbares Element. Maße in Bildpunkten der Seite. */
export interface SceneElement {
  id: number;
  kind: ElementKind;
  label: string;
  selector: string;
  x: number;
  y: number;
  w: number;
  h: number;
  parent: number | null;
}

export interface Scene {
  picture: string;
  width: number;
  height: number;
  scroll: number;
  full: number;
  page: string;
  phone: boolean;
  elements: SceneElement[];
}

export interface Paint {
  part: "text" | "background" | "border" | "font" | "corners";
  token: string;
  value: string;
}

export interface Spot {
  kind: ElementKind;
  label: string;
  selector: string;
  html: string;
  page: string;
  phone: boolean;
  dark: boolean;
  clues: { text: string | null } & Record<string, unknown>;
  paints: Paint[];
  places: { file: string; line: number }[];
  /** `null`, wenn das Element keinen eigenen Text hat. */
  direct: "ready" | "several" | "tests" | "missing" | null;
}

export type Failure =
  | { reason: "closed" | "no-browser" | "no-page" | "needs-setup" | "gone" }
  | { reason: "start" | "browser" | "other"; message: string };

export type Action =
  | { do: "look" | "restart" | "refresh" }
  | { do: "click"; x: number; y: number }
  | { do: "enter"; text: string }
  | { do: "press"; key: string }
  | { do: "scroll"; by: number }
  | { do: "show-as"; phone: boolean };

export type Knob =
  | { knob: "color"; token: string; value: string; dark: boolean }
  | { knob: "corners"; value: number }
  | { knob: "font"; heading: boolean; value: FontKind };

export type Change = { what: "text"; clues: Spot["clues"]; new: string } | { what: "design"; knobs: Knob[] };

/** Ein angehefteter Wunsch. */
export interface Pin {
  number: number;
  spot: Spot;
  name: string;
  wish: string;
  picture: string;
}

/** So viele Bilder nimmt ein Auftrag an, wie `MAX_PINS` im Kern. */
export const MAX_PINS = 10;

export const previewApi = {
  open: (project: string) => invoke<Scene>("preview_open", { project }),
  close: (project: string) => invoke<void>("preview_close", { project }),
  act: (project: string, action: Action) => invoke<Scene>("preview_act", { project, action }),
  inspect: (project: string, id: number) => invoke<Spot>("preview_inspect", { project, id }),
  mark: (project: string, id: number, number: number, set: string) =>
    invoke<Attachment>("preview_mark", { project, id, number, set }),
  send: (project: string, set: string, pins: Pin[]) => invoke<JourneyState | null>("preview_send", { project, set, pins }),
  tryOut: (project: string, knobs: Knob[]) =>
    invoke<{ scene: Scene; problems: ContrastProblem[] }>("preview_try", { project, knobs }),
  save: (project: string, change: Change, label: string) =>
    invoke<{ view: JourneyState | null; scene: Scene | null; shown: boolean }>("preview_save", { project, change, label }),
};

/** Ein Wunsch kann hinten Angaben für den Agenten tragen, wie `preview::split` und `uptime::split_reports` im Kern. */
export function wishText(wish: string): string {
  for (const part of ["marked-places", "user-reports"]) {
    const seam = wish.indexOf(`\n\n<${part}>\n`);
    if (seam >= 0 && wish.endsWith(`\n</${part}>`)) return wish.slice(0, seam);
  }
  return wish;
}

export function spotName({ kind, label }: Pick<SceneElement, "kind" | "label">): string {
  const name = t(`preview.kind.${kind}`);
  return label && kind !== "page" ? t("preview.named", { kind: name, label }) : name;
}

function asFailure(err: unknown): Failure {
  return err && typeof err === "object" && "reason" in err
    ? (err as Failure)
    : { reason: "other", message: err instanceof Error ? err.message : String(err) };
}

export function failureText(failure: Failure): string {
  return failure.reason === "other" ? said(failure.message) : t(`preview.fail.${failure.reason}`);
}

/** Danach gibt es nichts mehr zu zeigen. */
function ends(failure: Failure): boolean {
  return failure.reason !== "gone" && failure.reason !== "other";
}

/** Stellt denselben Regler nur einmal, der letzte Wert gilt. */
export function turn(knobs: Knob[], next: Knob): Knob[] {
  const id = (k: Knob) =>
    k.knob === "color" ? `${k.token} ${k.dark}` : k.knob === "font" ? `font ${k.heading}` : "corners";
  return [...knobs.filter((k) => id(k) !== id(next)), next];
}

/** Welche Taste an die Seite geht. `null`: Sie gehört DEVwerft. */
export function keyAction(event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">): Action | null {
  // AltGr meldet unter Windows Strg und Alt zusammen, etwa für @.
  const command = event.metaKey || event.ctrlKey !== event.altKey;
  if ([...event.key].length === 1) return command ? null : { do: "enter", text: event.key };
  const named = ["Enter", "Backspace", "Delete", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"];
  return named.includes(event.key) ? { do: "press", key: event.key } : null;
}

/** Kleine Elemente liegen über großen, sonst wären sie nicht zu treffen. */
export function layers(elements: SceneElement[]): Map<number, number> {
  const bySize = [...elements].sort((a, b) => b.w * b.h - a.w * a.h || a.id - b.id);
  return new SvelteMap(bySize.map((e, i) => [e.id, i + 1]));
}

/** Fasst zusammen, was noch wartet: Geblättertes und Getipptes geht in einem Zug. */
function merge(waiting: Action, next: Action): boolean {
  if (waiting.do === "scroll" && next.do === "scroll") waiting.by += next.by;
  else if (waiting.do === "enter" && next.do === "enter") waiting.text += next.text;
  else return false;
  return true;
}

/** Eine offene Vorschau mit allem, was gerade gewählt, angeheftet und ausprobiert ist. */
export class PreviewSession {
  scene = $state.raw<Scene | null>(null);
  /** Was gewählt ist. Bleibt, auch wenn es gerade nicht zu sehen ist. */
  spot = $state.raw<Spot | null>(null);
  pins = $state<Pin[]>([]);
  knobs = $state.raw<Knob[]>([]);
  problems = $state.raw<ContrastProblem[]>([]);
  /** Das gespeicherte Aussehen. */
  choice = $state.raw<DesignChoice | null>(null);
  text = $state("");
  wish = $state("");
  failure = $state.raw<Failure | null>(null);
  error = $state<string | null>(null);
  note = $state<string | null>(null);

  #running = $state(0);
  #set = newHistoryId();
  #last: Promise<unknown> = Promise.resolve();
  /** Der letzte Auftrag, solange er noch nicht begonnen hat. */
  #waiting: Action | "try" | null = null;
  #numbers = 0;

  constructor(readonly project: string) {}

  get busy() {
    return this.#running > 0;
  }

  /** Das gewählte Element auf dem jetzigen Bild. */
  get selected(): SceneElement | null {
    return this.#find(this.spot);
  }

  /** Es gibt etwas, das beim Schließen verloren ginge. */
  get dirty() {
    return this.pins.length > 0 || this.knobs.length > 0 || this.wish.trim() !== "";
  }

  get canPin() {
    return this.selected !== null && this.wish.trim() !== "" && this.pins.length < MAX_PINS;
  }

  get canSaveText() {
    const text = this.text.trim();
    return this.spot?.direct === "ready" && text !== "" && text !== this.spot.clues.text;
  }

  pinsHere(element: SceneElement): Pin[] {
    return this.pins.filter((p) => this.#find(p.spot)?.id === element.id);
  }

  #find(spot: Spot | null): SceneElement | null {
    const { scene } = this;
    if (!spot || !scene || scene.page !== spot.page || scene.phone !== spot.phone) return null;
    return scene.elements.find((e) => e.selector === spot.selector) ?? null;
  }

  /** Alles geht nacheinander, denn es gibt nur eine Seite. */
  #queue(work: () => Promise<void>, waiting: Action | "try" | null = null): Promise<void> {
    this.#running += 1;
    this.#waiting = waiting;
    const run = this.#last.then(async () => {
      if (this.#waiting === waiting) this.#waiting = null;
      try {
        await work();
      } catch (err) {
        const failure = asFailure(err);
        if (ends(failure)) this.failure = failure;
        else this.error = failureText(failure);
      } finally {
        this.#running -= 1;
      }
    });
    this.#last = run;
    return run;
  }

  open(): Promise<void> {
    this.failure = null;
    this.error = null;
    return this.#queue(async () => {
      this.scene = await previewApi.open(this.project);
      if (this.knobs.length) await this.#show();
      await this.#loadChoice();
    });
  }

  async #loadChoice() {
    this.choice = await designApi.overview(this.project).then((o) => o.choice, () => null);
  }

  async #show() {
    const { scene, problems } = await previewApi.tryOut(this.project, this.knobs);
    this.scene = scene;
    this.problems = problems;
  }

  act(action: Action): Promise<void> {
    const waiting = this.#waiting;
    if (waiting && waiting !== "try" && merge(waiting, action)) return this.#last as Promise<void>;
    if (this.failure || !this.scene) return Promise.resolve();
    this.error = null;
    this.note = null;
    return this.#queue(async () => {
      this.scene = await previewApi.act(this.project, action);
      // Eine neu geladene Seite kennt das ausprobierte Aussehen nicht.
      if (this.knobs.length && action.do !== "scroll") await this.#show();
      if (action.do === "show-as") this.deselect();
    }, action);
  }

  select(id: number): Promise<void> {
    const scene = this.scene;
    this.error = null;
    this.note = null;
    return this.#queue(async () => {
      // Die Nummern gelten nur für das Bild, auf das jemand geklickt hat.
      if (this.scene !== scene) return;
      this.#take(await previewApi.inspect(this.project, id));
    });
  }

  #take(spot: Spot) {
    this.spot = spot;
    this.text = spot.clues.text ?? "";
  }

  deselect() {
    this.spot = null;
    this.text = "";
  }

  /** Heftet den Wunsch an die gewählte Stelle. */
  pin(): Promise<void> {
    this.error = null;
    this.note = null;
    return this.#queue(async () => {
      const element = this.selected;
      const spot = this.spot;
      const wish = this.wish.trim();
      if (!element || !spot || !wish || this.pins.length >= MAX_PINS) return;
      const number = this.#numbers + 1;
      const picture = await previewApi.mark(this.project, element.id, number, this.#set);
      this.#numbers = number;
      this.pins.push({ number, spot, name: spotName(spot), wish, picture: picture.name });
      this.wish = "";
    });
  }

  async unpin(number: number): Promise<void> {
    const pin = this.pins.find((p) => p.number === number);
    this.pins = this.pins.filter((p) => p.number !== number);
    if (pin) await attachmentsApi.remove(this.#set, pin.picture).catch(() => {});
  }

  /** Schickt alle Wünsche zusammen ab. `true`, wenn sie angekommen sind. */
  async send(onView: (view: JourneyState) => void): Promise<boolean> {
    this.error = null;
    // Ein getippter Wunsch soll nicht liegen bleiben, nur weil er nicht angeheftet ist.
    if (this.canPin && !this.failure) await this.pin();
    if (this.error || !this.pins.length) return false;
    let sent = false;
    await this.#queue(async () => {
      const view = await previewApi.send(this.project, this.#set, $state.snapshot(this.pins) as Pin[]);
      sent = true;
      this.pins = [];
      if (view) onView(view);
    });
    return sent;
  }

  /** Zeigt einen anderen Wert für das Aussehen, noch ohne ihn zu speichern. */
  turn(knob: Knob): Promise<void> {
    this.knobs = turn(this.knobs, knob);
    this.note = null;
    this.error = null;
    return this.#waiting === "try" ? (this.#last as Promise<void>) : this.#queue(() => this.#show(), "try");
  }

  discard(): Promise<void> {
    this.knobs = [];
    this.problems = [];
    this.error = null;
    return this.#queue(() => this.#show());
  }

  color(paint: Paint): string {
    const dark = this.spot?.dark ?? false;
    const own = this.knobs.find((k) => k.knob === "color" && k.token === paint.token && k.dark === dark);
    return own?.knob === "color" ? own.value : paint.value;
  }

  get corners(): number {
    const own = this.knobs.find((k) => k.knob === "corners");
    return own?.knob === "corners" ? own.value : (this.choice?.radius ?? 0);
  }

  font(heading: boolean): FontKind {
    const own = this.knobs.find((k) => k.knob === "font" && k.heading === heading);
    if (own?.knob === "font") return own.value;
    return (heading ? this.choice?.headingFont : this.choice?.font) ?? "sans";
  }

  saveText(onView: (view: JourneyState) => void): Promise<void> {
    const { spot } = this;
    const text = this.text.trim();
    if (!spot || !this.canSaveText) return Promise.resolve();
    const change: Change = { what: "text", clues: spot.clues, new: text };
    return this.#save(change, t("preview.label.text", { text }), onView);
  }

  saveDesign(onView: (view: JourneyState) => void): Promise<void> {
    return this.#save({ what: "design", knobs: this.knobs }, t("preview.label.design"), onView);
  }

  #save(change: Change, label: string, onView: (view: JourneyState) => void): Promise<void> {
    this.error = null;
    this.note = null;
    return this.#queue(async () => {
      const { view, scene, shown } = await previewApi.save(this.project, change, label);
      if (view) onView(view);
      if (change.what === "design") {
        this.knobs = [];
        this.problems = [];
        await this.#loadChoice();
      }
      this.note = t(shown || !scene ? "preview.saved" : "preview.savedLater");
      if (!scene) {
        this.failure = { reason: "closed" };
        return;
      }
      this.scene = scene;
      // Andere, noch nicht gespeicherte Werte überleben das Neuladen.
      if (this.knobs.length) await this.#show();
      const again = this.selected;
      if (again) this.#take(await previewApi.inspect(this.project, again.id));
      else this.deselect();
    });
  }

  /** Beendet Produkt und Browser und räumt nicht abgeschickte Bilder weg. */
  close() {
    for (const pin of this.pins) void attachmentsApi.remove(this.#set, pin.picture).catch(() => {});
    void previewApi.close(this.project).catch(() => {});
  }
}
