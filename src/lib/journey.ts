// „Mein Produkt“ (ADR-0039). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/journey und src-tauri/src/commands/journey.rs.
import { invoke } from "#lib/tauri";
import type { Billing, Effort, Limit, Thrift } from "#lib/effort";
import type { CareReport } from "#lib/careReport";
import type { Selection } from "#lib/attachments.svelte";
import type { Phase } from "#lib/flow";
import type { HarnessKind } from "#lib/harness";
import type { Hours, TimeOfDay } from "#lib/journeyHours";
import { t, type MessageKey } from "#lib/i18n/index.svelte";
import { stageText, type Overhaul, type OverhaulStage } from "#lib/overhaul";
import { clock } from "#lib/resume.svelte";
import type { ProjectView } from "#lib/projects.svelte";
import type { Liking } from "#lib/taste";
import type { Found } from "#lib/takeover";
import type { Script, TerminalInfo } from "#lib/terminal";
import { trialOpen, type TrialReport } from "#lib/trial";

export type Stage = "picture" | "confirm" | "plan" | "build" | "check" | "live";

export interface Feature {
  title: string;
  detail: string;
}

export interface Question {
  question: string;
  options: string[];
  recommended: number;
  answer: string | null;
}

export interface ProductPicture {
  title: string;
  summary: string;
  audience: string;
  features: Feature[];
  later: string[];
  technology: string;
  /** Wo die Daten liegen (ADR-0064). Fehlt bei älteren Bildern. */
  storage?: "browser" | "data" | "accounts";
  questions: Question[];
}

/** Ein Vorschlag, wie es mit einem Schritt weitergehen könnte (ADR-0112). */
export interface Way {
  title: string;
  order: string;
}

export interface StuckTask {
  id: string;
  title: string;
  reason: string;
  /** Fehlt bei älteren Rechnern. */
  ways?: Way[];
}

export type Need =
  | { need: "confirm" }
  | { need: "stuck"; tasks: StuckTask[] }
  | { need: "agent" | "budget" | "trust" | "problem"; message: string }
  | { need: "secrets"; files: string[] }
  | { need: "keys"; services: string[] }
  /** Der vorgemerkte Bau begann nicht (ADR-0149). */
  | { need: "overslept" };

export type Status =
  | { state: "working" | "paused" | "idle" }
  | { state: "waiting"; until: number; reason: "limit" | "network" | "tonight" | "hours" }
  | ({ state: "needs-you" } & Need);

export type LogKind =
  | "started"
  | "copied"
  | "picture-ready"
  | "confirmed"
  | "planned"
  | "wish-planned"
  | "marks-planned"
  | "route-changed"
  | "edited"
  | "task-done"
  | "light-done"
  | "light-raised"
  | "task-retry"
  | "task-split"
  | "helper-took"
  | "helper-away"
  | "cover-took"
  | "cover-away"
  | "cover-ended"
  | "task-stuck"
  | "task-skipped"
  | "polishing"
  | "repaired"
  | "fault-mended"
  | "fault-given-up"
  | "finished"
  | "look-changed"
  | "care-updated"
  | "care-ok"
  | "care-skipped"
  | "open-issue"
  | "unchecked"
  | "care-open"
  | "overhaul-offered"
  | "overhauled"
  | "overhaul-failed"
  | "waiting"
  | "overslept"
  | "paused"
  | "restored"
  | "data-restored"
  | "own-changes-saved";

export interface LogEntry {
  at: number;
  kind: LogKind;
  detail: string;
}

export interface Savepoint {
  commit: string;
  label: string;
  at: number;
  /** So nennt der Mensch diesen Stand (ADR-0130). Fehlt wie `starred` bei älteren Ständen. */
  name?: string;
  starred?: boolean;
}

/** Was der Mensch zu einem Stand festhält. Ein leerer Name nimmt ihn weg. */
export interface Mark {
  commit: string;
  name: string;
  starred: boolean;
}

/** Woran sich Stände erkennen lassen, je Commit. */
export interface StateSigns {
  pictures: string[];
  published: Record<string, number>;
  online: string | null;
}

/** Welche Daten nach dem Zurückgehen gelten (ADR-0069). */
export type DataChoice = { kind: "keep" } | { kind: "copy"; id: string } | { kind: "empty" };

export interface DataOffer {
  id: string;
  at: number;
  /** Fehlt, wenn sich die Datenbank nicht lesen ließ. */
  entries: number | null;
  /** Diese Kopie wurde zu genau diesem Stand gemerkt. */
  own?: boolean;
}

/** Was beim Zurückgehen geschieht, bevor es geschieht. */
export interface Outlook {
  undone: string[];
  now: DataOffer | null;
  keep_fits: boolean;
  copies: DataOffer[];
  proposal: DataChoice;
}

export interface Trip {
  commit: string;
  data: DataChoice;
  leave_out: boolean;
}

export interface Journey {
  project: string;
  name: string;
  idea: string;
  harness: HarnessKind;
  /** Dieser Agent darf ohne Nachfrage übernehmen, wenn der eigene hängt oder an seiner Grenze steht. */
  helper?: HarnessKind | null;
  /** Ob einfache Schritte ein kleineres Modell macht (ADR-0137). */
  thrift?: Thrift;
  /** Dieser Agent springt gerade für den eigenen ein (ADR-0120). */
  cover?: HarnessKind | null;
  /** Wer gerade nicht arbeiten kann. `reason` fehlt bei einer Nutzungsgrenze. */
  away?: Partial<Record<HarnessKind, { until: number; reason: string | null }>>;
  /** Nur in dieser Zeit wird von selbst gearbeitet (ADR-0149). */
  hours?: Hours | null;
  stage: Stage;
  status: Status;
  picture: ProductPicture | null;
  /** Vorlieben, die hier gelten (ADR-0146). Fehlt bei älteren Wegen und Rechnern. */
  taste?: Liking[];
  wishes: string[];
  inbox: string[];
  released: boolean;
  /** Der letzte Probelauf im Browser. */
  trial: TrialReport | null;
  /** Bericht der letzten Prüfung (ADR-0128). Fehlt bei älteren Wegen bis zur nächsten. */
  care?: CareReport | null;
  /** Umstellung auf eine neue Hauptversion (ADR-0141). Fehlt bei älteren Wegen. */
  overhaul?: Overhaul;
  log: LogEntry[];
  savepoints: Savepoint[];
  /** Woanders begonnen und übernommen (ADR-0127). Fehlt bei älteren Rechnern. */
  taken?: Found | null;
}

/** Ein Agent, der einspringen könnte (ADR-0120). */
export interface StandIn {
  kind: HarnessKind;
  billing: Billing;
  /** Er arbeitet auch, wenn niemand dabei ist (ADR-0081). */
  alone: boolean;
}

export interface Step {
  id: string;
  title: string;
  status: "open" | "in_progress" | "done" | "blocked";
}

export interface Live {
  task: { id: string; title: string } | null;
  phase: Phase | null;
  /** Wo eine große Umstellung gerade steht. */
  overhaul?: OverhaulStage | null;
  tool: string;
  detail: string;
}

/** Ein Zugangsschlüssel, den das Produkt braucht (ADR-0129). Den Wert erfährt die Oberfläche nie. */
export interface ProductKey {
  name: string;
  service: string;
  purpose: string;
  /** Wo man ihn bekommt, immer https. */
  url: string | null;
  host: string | null;
  steps: string;
  cost: "free" | "limited" | "paid" | "unknown";
  price: string;
  set: boolean;
  /** Der Mensch will ihn erst später eintragen. */
  later: boolean;
  /** Jeder Besucher könnte ihn lesen. */
  exposed: boolean;
}

export interface JourneyState {
  journey: Journey;
  running: boolean;
  live: Live;
  /** Es gibt aufgehobene Datenkopien (ADR-0069). */
  has_copies: boolean;
  /** Das Produkt hat eine Datenbank mit Einträgen (ADR-0134). */
  has_records: boolean;
  /** Es ginge weiter, aber jemand anders arbeitet gerade im Projekt (ADR-0098). */
  waits_for: string | null;
  steps: Step[];
  /** Fehlt bei Wegen aus der Zeit vor ADR-0111. */
  effort: Effort | null;
  keys: ProductKey[];
}

export interface NewJourney {
  project: string;
  name: string;
  idea: string;
  harness: HarnessKind;
  language: string;
  trust: boolean;
  hooks: boolean;
  helper: HarnessKind | null;
}

/** Was die Anzeige braucht. Mehr bekommt das Handy nicht (ADR-0078). */
export type JourneyBrief = Pick<Journey, "name" | "stage" | "status" | "picture" | "taste" | "wishes" | "inbox" | "released" | "trial" | "log" | "taken">;

type Shown = Pick<JourneyState, "live"> & { journey: JourneyBrief };

type View = JourneyState | null;

export const journeyApi = {
  get: (project: string) => invoke<View>("journey_get", { project }),
  agents: () => invoke<HarnessKind[]>("journey_agents"),
  start: (request: NewJourney, attachments: Selection | null = null, taste: string[] = []) =>
    invoke<View>("journey_start", { request, attachments, taste }),
  confirm: (project: string, picture: ProductPicture, limit: Limit | null = null, tonight: TimeOfDay | null = null) =>
    invoke<View>("journey_confirm", { project, picture, limit, tonight }),
  tonight: (project: string, at: TimeOfDay) => invoke<View>("journey_tonight", { project, at }),
  hours: (project: string, hours: Hours | null) => invoke<View>("journey_hours", { project, hours }),
  limit: (project: string, limit: Limit | null) => invoke<View>("journey_limit", { project, limit }),
  revise: (project: string, text: string, attachments: Selection | null = null) =>
    invoke<View>("journey_revise", { project, text, attachments }),
  without: (project: string, id: string) => invoke<View>("journey_without", { project, id }),
  wish: (project: string, text: string, attachments: Selection | null = null) =>
    invoke<View>("journey_wish", { project, text, attachments }),
  /** Ja stellt um, Nein verschiebt um drei Monate. */
  overhaul: (project: string, yes: boolean) => invoke<View>("journey_overhaul", { project, yes }),
  pause: (project: string) => invoke<View>("journey_pause", { project }),
  resume: (project: string) => invoke<View>("journey_resume", { project }),
  retry: (project: string, hint: string, ways: Record<string, number> = {}, by: HarnessKind | null = null) =>
    invoke<View>("journey_retry", { project, hint, ways, by }),
  helper: (project: string, helper: HarnessKind | null) => invoke<View>("journey_helper", { project, helper }),
  thrift: (project: string, thrift: Thrift) => invoke<View>("journey_thrift", { project, thrift }),
  standIns: (project: string) => invoke<StandIn[]>("journey_stand_ins", { project }),
  keepLocal: (project: string) => invoke<View>("journey_keep_local", { project }),
  setKey: (project: string, name: string, value: string) => invoke<View>("journey_key_set", { project, name, value }),
  forgetKey: (project: string, name: string) => invoke<View>("journey_key_forget", { project, name }),
  keysLater: (project: string) => invoke<View>("journey_keys_later", { project }),
  skip: (project: string) => invoke<View>("journey_skip", { project }),
  outlook: (project: string, commit: string) => invoke<Outlook>("journey_outlook", { project, commit }),
  restore: (project: string, trip: Trip) => invoke<View>("journey_restore", { project, trip }),
  remember: (project: string, mark: Mark) => invoke<View>("journey_remember", { project, mark }),
  states: (project: string) => invoke<StateSigns>("journey_states", { project }),
  statePicture: (project: string, commit: string) => invoke<string>("journey_state_picture", { project, commit }),
  copy: (project: string, name: string, wish: string) => invoke<ProjectView>("journey_copy", { project, name, wish }),
  show: (project: string) => invoke<View>("journey_show", { project }),
  remove: (project: string) => invoke<void>("journey_remove", { project }),
  openPage: (project: string) => invoke<boolean>("journey_open_page", { project }),
};

/**
 * Welcher Vorschlag für welchen Schritt gilt. Ohne Wahl ist es der erste. Schritte ohne Vorschlag oder mit
 * eigenem Tipp fehlen.
 */
export function chosenWays(tasks: StuckTask[], picked: Record<string, number>): Record<string, number> {
  const entries = tasks.map((task) => [task.id, picked[task.id] ?? 0, task.ways?.length ?? 0] as const);
  return Object.fromEntries(entries.filter(([, nr, count]) => nr >= 0 && nr < count).map(([id, nr]) => [id, nr]));
}

/** Ein Änderungswunsch zum Bild samt dem, was schon beantwortet ist. Sonst fragt der Agent noch einmal danach. */
export function withAnswers(text: string, questions: Question[], answers: Record<number, string>): string {
  const given = questions.flatMap((q, i) => (answers[i] === undefined ? [] : [`${q.question} ${answers[i]}`]));
  return given.length ? `${text.trim()}\n\n${given.join("\n")}` : text;
}

/** Die Stationen, die der Mensch sieht. */
export const STATIONS = ["idea", "plan", "build", "check", "live"] as const;

/** An welcher Station steht der Weg? */
export function station(stage: Stage): number {
  return { picture: 0, confirm: 0, plan: 1, build: 2, check: 3, live: 4 }[stage];
}

export function progress(steps: Step[]): { done: number; total: number; percent: number } {
  const done = steps.filter((s) => s.status === "done").length;
  return { done, total: steps.length, percent: steps.length ? Math.round((done / steps.length) * 100) : 0 };
}

/** Was gerade geschieht, in einem Satz ohne Fachwörter. */
export function nowText(view: Shown): string {
  const { journey, live } = view;
  // Beim fertigen Produkt ist die Arbeit mit einer Aufgabe die Reparatur eines Fehlers aus dem Betrieb.
  if ((journey.stage === "build" || journey.stage === "live") && live.task) return t(`journey.phase.${live.phase ?? "prepare"}`);
  if (journey.stage === "check" && live.tool === "browser") return t("journey.now.trial");
  if (journey.stage === "live" && live.overhaul) return live.tool === "browser" ? t("journey.now.trial") : stageText(live.overhaul);
  return t(`journey.now.${journey.stage}`);
}

/** Überschrift zum Zustand. */
export function headline(view: Shown): string {
  const { status, released, taken, name } = view.journey;
  switch (status.state) {
    case "needs-you":
      return t(status.need === "confirm" ? "journey.head.confirm" : "journey.head.needsYou");
    case "idle":
      return t("journey.head.ready", { name });
    case "paused":
      return t("journey.head.paused");
    case "waiting":
      return t(`journey.head.waiting.${status.reason}`);
    case "working":
      return t(released || taken ? "journey.head.improving" : "journey.head.working", { name });
  }
}

/** Wann es nach einer Pause weitergeht. Eine Wochengrenze endet nicht heute. */
export function waitingText({ until, reason }: Extract<Status, { state: "waiting" }>, now = new Date()): string {
  const { time, today } = clock(until, now);
  if (reason === "network" || today) return t(`journey.sub.waiting.${reason}`, { time });
  return t(`journey.sub.waiting.${reason}Day`, { time });
}

/** Darf auf der Wartekarte jemand einspringen? Nicht, wenn die Vertretung selbst an ihrer Grenze steht. */
export function offersCover({ status, helper, harness, away }: Pick<Journey, "status" | "helper" | "harness" | "away">): boolean {
  if (status.state !== "waiting" || status.reason !== "limit") return false;
  return !helper || helper === harness || !!away?.[helper]?.reason;
}

/** Blieb bei der letzten Prüfung etwas ungeprüft oder offen? Der Verlauf beginnt mit dem Neuesten. */
export function leftOpen(log: LogEntry[]): "unchecked" | "care-open" | null {
  const kind = log.find((e) => ["unchecked", "care-open", "care-ok", "finished"].includes(e.kind))?.kind;
  return kind === "unchecked" || kind === "care-open" ? kind : null;
}

/**
 * Was unter „fertig“ steht: nur dann „alles geprüft“, wenn es stimmt. Ohne `cares` darf der Agent mit seiner
 * Anmeldung nicht von selbst nach dem Produkt sehen (ADR-0081).
 */
export function readyText({ log, trial }: Pick<Journey, "log" | "trial">, cares = true): string {
  const left = leftOpen(log);
  if (left) return t(left === "unchecked" ? "journey.sub.readyPartial" : "journey.sub.readyGaps");
  if (trialOpen(trial)) return t("journey.sub.readyOpen");
  return t(cares ? "journey.sub.ready" : "journey.sub.readyAttended");
}

export function logText(entry: LogEntry): string {
  return t(`journey.log.${entry.kind}` as MessageKey, { detail: entry.detail, count: Number(entry.detail) || 0 });
}

/** Name eines Stands: der eigene, sonst der Schritt dahinter. */
export function stateName(state: Pick<Savepoint, "label" | "name">): string {
  return state.name ?? state.label;
}

/** Gemerkte Stände stehen vorn, damit man sie sofort findet. In beiden Listen kommt das Neueste zuerst. */
export function groupStates(states: Savepoint[]): { starred: Savepoint[]; others: Savepoint[] } {
  return { starred: states.filter((s) => s.starred), others: states.filter((s) => !s.starred) };
}

/** Ein Punkt in der Auswahl der Daten. `value` ist die Kennung oder `keep` und `empty`. */
export interface DataOption {
  value: string;
  offer: DataOffer | null;
}

/** Welche Daten zur Wahl stehen. Leer, wenn das Produkt keine hat. */
export function dataOptions(outlook: Outlook): DataOption[] {
  const options: DataOption[] = outlook.copies.map((offer) => ({ value: offer.id, offer }));
  if (outlook.now && outlook.keep_fits) options.unshift({ value: "keep", offer: outlook.now });
  if (outlook.now ? options.length === 0 : options.length > 0) options.push({ value: outlook.now ? "empty" : "keep", offer: null });
  return options;
}

export function dataValue(choice: DataChoice): string {
  return choice.kind === "copy" ? choice.id : choice.kind;
}

export function dataChoice(value: string): DataChoice {
  return value === "keep" || value === "empty" ? { kind: value } : { kind: "copy", id: value };
}

const FILLERS =
  /^(ich (möchte|hätte|brauche|will|wünsche mir)( gern(e)?)?|i (want|would like|need|wish for)|i'd like|bitte|please|baue? mir|build me|mach mir|make me)\s+/i;
const ARTICLES = /^(eine[nmrs]?|ein|den|die|das|an?|the|to have|have)\s+/i;

/** Hier beginnt die Beschreibung, der Name ist davor zu Ende. */
const DETAILS = /\s+(für|mit|zum|zur|um|von|der|die|das|wo|in|for|with|to|that|which|where|of)\s.*$/i;

/** Vorschlag für den Projektnamen aus den ersten Worten der Idee. */
export function suggestName(idea: string): string {
  let text = idea.trim().split(/[\n.!?,;:]/)[0].trim();
  for (const pattern of [FILLERS, ARTICLES]) text = text.replace(pattern, "");
  const words = text
    .replace(DETAILS, "")
    .replace(/[<>:"/\\|?*]/g, " ")
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 3)
    .join(" ")
    .slice(0, 40)
    .replace(/[.\s]+$/, "");
  return words ? words[0].toUpperCase() + words.slice(1) : "";
}

const START_ORDER = ["start", "dev", "serve", "preview", "run"];

/** Welche Aufgabe das Produkt startet: `start` vor `dev`, Hauptordner zuerst. */
export function startScript(scripts: Script[]): Script | null {
  const rank = (s: Script) => {
    const i = START_ORDER.indexOf(s.name);
    return i < 0 ? START_ORDER.length : i;
  };
  return scripts.filter((s) => s.dev_server).sort((a, b) => rank(a) - rank(b))[0] ?? null;
}

/** Läuft das Produkt schon? Dann wird kein zweites gestartet. */
export function runningProduct(open: TerminalInfo[]): TerminalInfo | null {
  return open.find((e) => e.running && e.dev_server) ?? null;
}
