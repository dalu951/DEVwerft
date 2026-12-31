// „Mein Produkt“ in der Vorführung (ADR-0094).
import type { ProductStep, RemoteJourney } from "#lib/afar.svelte";
import { t } from "#lib/i18n/index.svelte";
import type { LogKind, ProductPicture } from "#lib/journey";
import type { TrialReport } from "#lib/trial";

const HOUR = 3_600;
const now = () => Math.floor(Date.now() / 1000);
/** Zeit je Schritt. Man soll mitlesen können. */
export const BEAT = 1_600;

export class DemoProduct {
  readonly view: RemoteJourney;
  /** Was als Nächstes geschieht. */
  #plan: (() => void)[] = [];
  #timer: ReturnType<typeof setTimeout> | undefined;
  #revision = 1;
  #changed: () => void;

  constructor(view: RemoteJourney, changed: () => void) {
    this.view = view;
    this.#changed = changed;
  }

  /** Ein Produkt aus einer Idee vom Handy. Zuerst entsteht nur sein Bild (ADR-0126). */
  static begun(name: string, idea: string, changed: () => void): DemoProduct {
    const product = new DemoProduct(sketch(name), changed);
    product.#run([
      () => {
        const { journey } = product.view;
        journey.picture = imagined(name, idea);
        journey.stage = "confirm";
        product.view.running = false;
        journey.status = { state: "needs-you", need: "confirm" };
        product.view.seen = "bild-1";
        product.#log("picture-ready", name);
      },
    ]);
    return product;
  }

  /** Hält die Uhr an, wenn niemand zusieht. */
  rest() {
    clearTimeout(this.#timer);
  }

  step(step: ProductStep) {
    const p = this.view;
    const j = p.journey;
    switch (step.do) {
      case "confirm": {
        const shown = j.picture!;
        const kept = shown.features.filter((_, i) => step.keep.includes(i));
        const dropped = shown.features.filter((_, i) => !step.keep.includes(i)).map((f) => f.title);
        j.picture = {
          ...shown,
          features: kept,
          later: [...shown.later, ...dropped],
          questions: shown.questions.map((q, i) => ({ ...q, answer: q.options[step.answers[i] ?? q.recommended] })),
        };
        this.#log("confirmed");
        j.stage = "plan";
        this.#run([
          () => {
            p.steps = kept.map((f, i) => ({ id: `s${i}`, title: f.title, status: "open" }));
            this.#log("planned", String(kept.length));
            j.stage = "build";
          },
          ...kept.flatMap((_, i) => this.#build(i, i === 1)),
          ...this.#check(),
        ]);
        return;
      }
      case "revise":
        j.picture = { ...j.picture!, features: [...j.picture!.features, { title: step.text, detail: "" }] };
        p.seen = `bild-${++this.#revision}`;
        return;
      case "wish":
        j.wishes = [...j.wishes, step.text];
        // Baut er gerade, kommt der Wunsch danach dran.
        if (j.status.state === "idle") this.#run(this.#grant());
        return;
      case "retry":
        this.#log("task-retry", this.#stuck()?.title);
        return this.#run(this.#plan);
      case "skip": {
        const task = this.#stuck();
        if (task) task.status = "done";
        this.#log("task-skipped", task?.title);
        // Die Schritte zum Fertigbauen dieser Aufgabe entfallen.
        return this.#run(this.#plan.slice(1));
      }
      case "pause":
        clearTimeout(this.#timer);
        p.running = false;
        j.status = { state: "paused" };
        return this.#log("paused");
      case "continue":
        return this.#run(this.#plan);
    }
  }

  #stuck() {
    return this.view.steps.find((s) => s.status === "blocked");
  }

  #run(plan: (() => void)[]) {
    this.#plan = plan;
    this.view.running = true;
    this.view.journey.status = { state: "working" };
    this.play();
  }

  play() {
    clearTimeout(this.#timer);
    if (!this.view.running) return;
    this.#timer = setTimeout(() => {
      this.#plan.shift()?.();
      this.#changed();
      this.play();
    }, BEAT);
  }

  /** Baut eine Aufgabe. Eine davon braucht einen Tipp, damit man auch das sieht. */
  #build(at: number, stuck: boolean): (() => void)[] {
    const p = this.view;
    const task = () => p.steps[at];
    const begin = () => {
      task().status = "in_progress";
      p.live = { task: { id: task().id, title: task().title }, phase: "implement", tool: "", detail: "" };
    };
    const halt = () => {
      task().status = "blocked";
      p.running = false;
      p.journey.status = {
        state: "needs-you",
        need: "stuck",
        tasks: [{ id: task().id, title: task().title, reason: t("demo.product.stuck"), ways: [t("demo.product.way1"), t("demo.product.way2")].map((title) => ({ title, order: title })) }],
      };
      this.#log("task-stuck", task().title);
    };
    const end = () => {
      task().status = "done";
      p.live = { task: null, phase: null, tool: "", detail: "" };
      this.#log("task-done", task().title);
    };
    return stuck ? [begin, halt, end] : [begin, end];
  }

  #check(): (() => void)[] {
    const p = this.view;
    return [
      () => {
        p.journey.stage = "check";
        p.live = { task: null, phase: null, tool: "browser", detail: "" };
      },
      () => {
        p.journey.stage = "live";
        p.journey.released = true;
        p.journey.trial = trial(p.journey.picture!);
        p.live = { task: null, phase: null, tool: "", detail: "" };
        this.#log("finished");
        if (p.journey.wishes.length) return this.#run(this.#grant());
        p.running = false;
        p.journey.status = { state: "idle" };
      },
    ];
  }

  /** Macht aus den Wünschen Aufgaben und baut sie. */
  #grant(): (() => void)[] {
    const p = this.view;
    const first = p.steps.length;
    const wishes = p.journey.wishes;
    p.steps = [...p.steps, ...wishes.map((title, i) => ({ id: `s${first + i}`, title, status: "open" as const }))];
    p.journey.wishes = [];
    p.journey.stage = "build";
    this.#log("wish-planned", String(wishes.length));
    return [...wishes.flatMap((_, i) => this.#build(first + i, false)), ...this.#check()];
  }

  #log(kind: LogKind, detail = "") {
    const { journey } = this.view;
    journey.log = [{ at: now(), kind, detail }, ...journey.log];
  }
}

/** Das Rezeptbuch, das auf eine Bestätigung wartet. */
export function recipes(): RemoteJourney {
  const feature = (key: "add" | "find" | "list") => ({ title: t(`demo.product.${key}`), detail: t(`demo.product.${key}Detail`) });
  return {
    journey: {
      name: t("demo.app"),
      stage: "confirm",
      status: { state: "needs-you", need: "confirm" },
      picture: {
        title: t("demo.app"),
        summary: t("demo.product.summary"),
        audience: t("demo.product.audience"),
        features: [feature("add"), feature("find"), feature("list")],
        later: [t("demo.product.later")],
        technology: t("demo.product.technology"),
        questions: [
          {
            question: t("demo.product.question"),
            options: [t("demo.product.onlyMe"), t("demo.product.family")],
            recommended: 0,
            answer: null,
          },
        ],
      },
      wishes: [],
      inbox: [],
      released: false,
      trial: null,
      log: [
        { at: now() - HOUR, kind: "picture-ready", detail: t("demo.app") },
        { at: now() - 2 * HOUR, kind: "started", detail: "" },
      ],
    },
    running: false,
    live: { task: null, phase: null, tool: "", detail: "" },
    steps: [],
    seen: "bild-1",
  };
}

function sketch(name: string): RemoteJourney {
  return {
    journey: {
      name,
      stage: "picture",
      status: { state: "working" },
      picture: null,
      wishes: [],
      inbox: [],
      released: false,
      trial: null,
      log: [{ at: now(), kind: "started", detail: "" }],
    },
    running: true,
    live: { task: null, phase: null, tool: "", detail: "" },
    steps: [],
    seen: null,
  };
}

/** Was in der Vorführung aus einer Idee wird. Echte Agenten denken länger nach. */
function imagined(title: string, idea: string): ProductPicture {
  const feature = (key: "start" | "keep") => ({ title: t(`demo.idea.${key}`), detail: t(`demo.idea.${key}Detail`) });
  return {
    title,
    summary: idea,
    audience: t("demo.idea.audience"),
    features: [feature("start"), feature("keep")],
    later: [],
    technology: t("demo.product.technology"),
    questions: [],
  };
}

/** Der Probelauf: Die erste Funktion mit Bildern, die anderen ohne. */
function trial(shown: ProductPicture): TrialReport {
  const recipe = t("demo.product.recipe");
  return {
    at: now(),
    commit: "",
    unseen: null,
    faults: [],
    pictures: ["start.png", "start-handy.png"],
    features: shown.features.map(({ title }, i) => ({
      feature: title,
      route: {
        feature: title,
        steps: [
          { do: "type", on: t("demo.product.field"), text: recipe },
          { do: "click", on: t("demo.product.save") },
          { do: "expect", text: recipe },
        ],
      },
      failure: null,
      skip: null,
      before: i === 0 ? "vorher.png" : null,
      after: i === 0 ? "start.png" : null,
      kept: true,
    })),
  };
}
