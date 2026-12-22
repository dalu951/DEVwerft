// Geführte Ersteinrichtung: wann sie erscheint und welcher Schritt gerade läuft.

export const ONBOARDING_KEY = "devwerft.onboarding";
export const STEPS = ["language", "agents", "project", "done"] as const;
export type Step = (typeof STEPS)[number];

/**
 * Erscheint beim ersten Start. Wer schon Projekte hat (Nutzer von vor der
 * Ersteinrichtung), sieht sie nicht ungefragt.
 */
export function shouldShow(done: boolean, projectCount: number): boolean {
  return !done && projectCount === 0;
}

/** Nächster oder vorheriger Schritt, an den Rändern bleibt es stehen. */
export function move(step: Step, delta: 1 | -1): Step {
  const i = Math.min(STEPS.length - 1, Math.max(0, STEPS.indexOf(step) + delta));
  return STEPS[i];
}

class Onboarding {
  open = $state(false);
  step = $state<Step>("language");

  get done(): boolean {
    return globalThis.localStorage?.getItem(ONBOARDING_KEY) === "done";
  }

  /** Nach dem Laden der Projektliste aufrufen. */
  check(projectCount: number) {
    if (shouldShow(this.done, projectCount)) this.start();
    else if (!this.done) this.finish();
  }

  start() {
    this.step = "language";
    this.open = true;
  }

  next() {
    this.step = move(this.step, 1);
  }

  back() {
    this.step = move(this.step, -1);
  }

  /** Beenden oder überspringen: erscheint danach nicht mehr von selbst. */
  finish() {
    globalThis.localStorage?.setItem(ONBOARDING_KEY, "done");
    this.open = false;
  }
}

export const onboarding = new Onboarding();
