// Die Pins der Projektleitung in der Vorführung (ADR-0144).
import type { RemoteBoard, RemotePin } from "#lib/afarPins.svelte";
import type { PinsBrief } from "#lib/companion";
import { t } from "#lib/i18n/index.svelte";
import type { Stage } from "#lib/lead";
import { BEAT } from "./product";

/** So arbeitet ein Pin sich durch. Danach ist er fertig. */
const STAGES: Stage[] = ["working", "working", "checking", "reviewing", "taking-over"];

type Example = "events" | "photos" | "imprint";

const pin = (id: number, key: Example, rest: Partial<RemotePin>): RemotePin => ({
  id,
  title: t(`demo.pins.${key}`),
  state: "running",
  reason: null,
  again: null,
  commit: false,
  report: "",
  unread: 0,
  asks: false,
  ...rest,
});

export class DemoPins {
  readonly view: RemoteBoard;
  /** Wie weit jeder Pin ist, als Stelle in `STAGES`. */
  #at = new Map<number, number>();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #changed: () => void;

  constructor(changed: () => void) {
    this.#changed = changed;
    this.view = {
      said: { at: Math.floor(Date.now() / 1000) - 600, from: "lead", text: t("demo.pins.said") },
      threads: [
        pin(1, "events", { state: "stuck", report: t("demo.pins.eventsAsk"), asks: true }),
        pin(2, "photos", {}),
        pin(3, "imprint", { state: "done", report: t("demo.pins.imprintDone"), commit: true }),
      ],
      more: 0,
      busy: false,
      waits: {},
      at_work: { 2: { stage: "working", tool: "", detail: "" } },
    };
  }

  get brief(): PinsBrief {
    const count = (wanted: (p: RemotePin) => boolean) => this.view.threads.filter(wanted).length;
    return { open: count((p) => p.state !== "done"), running: count((p) => p.state === "running"), waits: count((p) => p.asks) };
  }

  /** Hält die Uhr an, wenn niemand zusieht. */
  rest() {
    clearTimeout(this.#timer);
  }

  note(id: number, text: string) {
    const found = this.#find(id);
    if (!text.trim() || found.state === "done") throw new Error(t("demo.unknown"));
    if (found.state === "running") found.unread++;
    else this.#start(found);
  }

  stop(id: number | null) {
    for (const p of this.view.threads) {
      if (p.state !== "running" || (id !== null && p.id !== id)) continue;
      p.state = "paused";
      delete this.view.at_work[p.id];
    }
  }

  goOn(id: number | null) {
    if (id !== null) return this.#start(this.#find(id));
    for (const p of this.view.threads) if (p.state === "paused") this.#start(p);
  }

  play() {
    clearTimeout(this.#timer);
    const busy = this.view.threads.filter((p) => p.state === "running");
    if (!busy.length) return;
    this.#timer = setTimeout(() => {
      for (const p of busy) this.#advance(p);
      this.#changed();
      this.play();
    }, 2 * BEAT);
  }

  #advance(p: RemotePin) {
    const at = (this.#at.get(p.id) ?? 0) + 1;
    this.#at.set(p.id, at);
    p.unread = 0;
    if (at < STAGES.length) {
      this.view.at_work[p.id] = { stage: STAGES[at], tool: "", detail: "" };
      return;
    }
    Object.assign(p, { state: "done", report: t("demo.pins.done"), commit: true });
    delete this.view.at_work[p.id];
  }

  #start(p: RemotePin) {
    if (p.state === "running" || p.state === "done") return;
    Object.assign(p, { state: "running", report: "", asks: false });
    this.view.at_work[p.id] = { stage: STAGES[this.#at.get(p.id) ?? 0], tool: "", detail: "" };
    this.play();
  }

  #find(id: number): RemotePin {
    const found = this.view.threads.find((p) => p.id === id);
    if (!found) throw new Error(t("demo.unknown"));
    return found;
  }
}
