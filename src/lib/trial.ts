// Probelauf im Browser (ADR-0063). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/trial.
import { invoke } from "#lib/tauri";
import { i18n, t } from "#lib/i18n/index.svelte";
import { formatBytes } from "#lib/backup";
import { barrierPlaces, type Usability } from "#lib/usable";

export type TrialStep =
  | { do: "click"; on: string }
  | { do: "type" | "choose"; on: string; text: string }
  | { do: "press"; key: string }
  | { do: "reload" }
  | { do: "expect" | "gone"; text: string };

export interface TrialFailure {
  step: number;
  kind: "not-found" | "covered" | "disabled" | "not-shown" | "still-shown" | "proves-nothing" | "page";
  what: string;
  detail: string;
}

export interface TrialFeature {
  feature: string;
  route: { feature: string; steps: TrialStep[] } | null;
  failure: TrialFailure | null;
  /** Warum sie sich im Browser nicht vorführen lässt. */
  skip: string | null;
  before: string | null;
  after: string | null;
  /** Hat schon bestanden und läuft seitdem bei jeder Änderung mit (ADR-0125). */
  kept?: boolean;
}

export interface TrialReport {
  at: number;
  commit: string;
  unseen: { reason: "no-browser" | "no-page" | "needs-setup" } | { reason: "browser"; message: string } | null;
  faults: { kind: "start" | "load" | "blank" | "errors" | "missing" | "phone" | "overlap" | "heavy"; detail: string }[];
  pictures: string[];
  features: TrialFeature[];
  /** Bedienbarkeit (ADR-0072). Fehlt, solange nichts gemessen wurde. */
  usability?: Usability | null;
  /** Die Startseite jetzt und als das Produkt zuletzt fertig war (ADR-0138). */
  shots?: TrialShot[];
  earlier?: TrialShot[];
  /** Wo beides deutlich voneinander abweicht. */
  changed?: TrialShot["view"][];
  /** Das Produkt ist mit diesem Aussehen fertig geworden. */
  settled?: boolean;
  /** Was die Startseite am Handy lädt, und wie viel es zuvor war (ADR-0155). */
  weight?: TrialWeight | null;
  weighed?: TrialWeight | null;
}

export interface TrialWeight {
  bytes: number;
  /** Dauer bei langsamem Netz. Fehlt, wenn sie nicht zu messen war. */
  millis: number | null;
  /** Es dauert länger als 20 Sekunden. */
  endless: boolean;
}

export interface TrialShot {
  view: "computer" | "phone";
  picture: string;
}

export const trialApi = {
  picture: (project: string, name: string) => invoke<string>("journey_picture", { project, name }),
  browser: () => invoke<boolean>("journey_browser"),
  fetchBrowser: () => invoke<void>("journey_fetch_browser"),
};

export type FeatureState = "works" | "fails" | "skipped" | "untried";

export function featureState(f: TrialFeature): FeatureState {
  if (f.failure) return "fails";
  if (f.route) return "works";
  return f.skip ? "skipped" : "untried";
}

/** Was für eine Funktion gilt, die schon einmal bestanden hat. */
export function keptText(f: TrialFeature): string | null {
  const state = featureState(f);
  if (!f.kept || (state !== "works" && state !== "fails")) return null;
  return t(`trial.kept.${state}`);
}

/** Hat der Probelauf etwas offen gelassen, das der Mensch wissen sollte? */
export function trialOpen(report: TrialReport | null): boolean {
  if (!report) return false;
  // Ohne Seite gibt es im Browser nichts zu sehen, das ist kein Mangel.
  if (report.unseen) return report.unseen.reason !== "no-page";
  if (report.usability && (report.usability.partial || barrierPlaces(report.usability) > 0)) return true;
  return report.faults.length > 0 || report.features.some((f) => ["fails", "untried"].includes(featureState(f)));
}

/** Wo die Startseite anders aussieht als vorher, mit beiden Bildern. Solange noch
 * gearbeitet wird, ist nichts davon endgültig. */
export function lookChanges(report: TrialReport): { view: TrialShot["view"]; before: string; now: string }[] {
  if (!report.settled) return [];
  return (report.changed ?? []).flatMap((view) => {
    const before = report.earlier?.find((s) => s.view === view)?.picture;
    const now = report.shots?.find((s) => s.view === view)?.picture;
    return before && now ? [{ view, before, now }] : [];
  });
}

function seconds(weight: TrialWeight): string | null {
  if (weight.endless) return t("trial.weight.endless");
  if (weight.millis == null) return null;
  const count = weight.millis / 1000;
  const value = count.toLocaleString(i18n.locale, { maximumFractionDigits: count < 10 ? 1 : 0 });
  return t("trial.weight.seconds", { value });
}

/** Wie viel die Startseite am Handy lädt. Das Vorher steht nur dabei, wenn sich
 * die Größe merklich geändert hat, denn Zeiten schwanken von allein. */
export function weightText(report: TrialReport): string | null {
  const { weight, weighed } = report;
  if (report.unseen || !weight) return null;
  const size = formatBytes(weight.bytes);
  const time = seconds(weight);
  const now = time ? t("trial.weight.now", { size, time }) : t("trial.weight.size", { size });
  if (!weighed || Math.abs(weight.bytes - weighed.bytes) * 10 < weighed.bytes) return now;
  return `${now} ${t("trial.weight.before", { size: formatBytes(weighed.bytes) })}`;
}

/** Das Ergebnis in einem Satz. */
export function trialSummary(report: TrialReport): string {
  if (report.unseen) return t(`trial.unseen.${report.unseen.reason}`);
  // Dieselben Arten wie `FaultKind::blocking` im Kern.
  if (report.faults.some((f) => ["start", "load", "blank"].includes(f.kind))) return t("trial.unusable");
  const states = report.features.map(featureState);
  const works = states.filter((s) => s === "works").length;
  if (states.length === 0 || (works === 0 && !states.includes("fails"))) return t("trial.onlyStart");
  if (works === states.length) return t("trial.all", { count: works });
  return t("trial.some", { works, total: states.length });
}

/** Elemente ohne sichtbaren Namen nennt der Klickweg nach ihrem Aufbau. */
function named(on: string): string {
  return on.startsWith("css:") ? t("trial.element") : t("trial.quoted", { text: on });
}

export function stepText(step: TrialStep): string {
  switch (step.do) {
    case "click":
      return t("trial.step.click", { on: named(step.on) });
    case "type":
    case "choose":
      return t(`trial.step.${step.do}`, { on: named(step.on), text: step.text });
    case "press":
      return t("trial.step.press", { key: step.key });
    case "reload":
      return t("trial.step.reload");
    case "expect":
    case "gone":
      return t(`trial.step.${step.do}`, { text: step.text });
  }
}

/** Nur was wirklich geschah. Den Schritt, an dem es scheiterte, nennt `failureText`. */
export function doneSteps(f: TrialFeature): TrialStep[] {
  const steps = f.route?.steps ?? [];
  if (!f.failure) return steps;
  return f.failure.kind === "proves-nothing" ? [] : steps.slice(0, f.failure.step - 1);
}

export function failureText(f: TrialFailure): string {
  return t(`trial.fail.${f.kind}`, { step: f.step, what: named(f.what) });
}
