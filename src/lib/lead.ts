import { listen } from "@tauri-apps/api/event";
import { withBudget } from "#lib/budget.svelte";
import type { CheckNote } from "#lib/checkReasons";
import { AUTONOMY_LEVELS, toolLabel, type Autonomy, type HarnessInfo, type HarnessKind } from "#lib/harness";
import { said, t } from "#lib/i18n/index.svelte";
import { clock } from "#lib/resume.svelte";
import { invoke } from "#lib/tauri";
import { levels } from "#lib/upgrade.svelte";

// Projektleitung mit Threads (ADR-0110). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/lead und src-tauri/src/commands/lead.rs.

/** Mehr Threads arbeiten nie zugleich. */
export const AT_ONCE = 10;
/** Unter dieser Nummer steht die Leitung selbst. */
export const LEAD = 0;

export interface Settings {
  harness: HarnessKind | null;
  autonomy: Autonomy;
  at_once: number;
  merge: boolean;
  push: boolean;
  /** Nach einer Nutzungsgrenze von selbst weitermachen (ADR-0117). */
  resume: boolean;
}

export interface Message {
  at: number;
  from: "user" | "lead" | "app";
  text: string;
  /** Threads, die mit dieser Nachricht entstanden. */
  threads: number[];
}

export type ThreadState = "waiting" | "running" | "ready" | "stuck" | "paused" | "done" | "dropped";
export type Stage = "setting-up" | "baseline" | "working" | "checking" | "fixing" | "reviewing" | "queue" | "taking-over";

export interface Thread {
  id: number;
  title: string;
  task: string;
  /** Leer heißt: das ganze Projekt. */
  area: string[];
  state: ThreadState;
  reason: string | null;
  /** Ungesichertes im Projektordner, das im Weg liegt. */
  unsaved: string[];
  place: { name: string; path: string } | null;
  files: string[];
  notes: string[];
  report: string;
  checks: CheckNote[];
  commit: string | null;
  cost_usd: number | null;
  /** Dann geht es nach einer Nutzungsgrenze von selbst weiter (Unix-Sekunden). */
  again: number | null;
}

export interface AtWork {
  stage: Stage | null;
  tool: string;
  detail: string;
}

export interface Board {
  settings: Settings;
  talk: Message[];
  threads: Thread[];
  /** Die Leitung überlegt gerade. */
  busy: boolean;
  call: "user" | "results" | null;
  waits: Record<number, number[]>;
  at_work: Record<number, AtWork>;
}

export type Activity = [project: string, id: number, tool: string, detail: string];

/** So viel genügt für die Anzeige, auch am Handy (ADR-0144). */
export type Standing = Pick<Thread, "id" | "state" | "reason" | "again"> & { commit: string | boolean | null };

export const over = (thread: Standing) => thread.state === "done" || thread.state === "dropped";

/** Ruht an einer Nutzungsgrenze und macht danach von selbst weiter. */
export const rests = (thread: Standing) => thread.state === "paused" && thread.again !== null;
/** Der Zustand für die Anzeige. */
export const shown = (thread: Standing): ThreadState | "resting" => (rests(thread) ? "resting" : thread.state);

// Oben steht, was den Menschen braucht, dann was läuft.
const ORDER: ReturnType<typeof shown>[] = ["ready", "stuck", "paused", "running", "waiting", "resting"];

/** Offene Threads, was den Menschen braucht zuerst. Beendete, die neuesten zuerst. */
export function sorted<T extends Standing>(threads: T[]): { open: T[]; ended: T[] } {
  const rank = (thread: T) => ORDER.indexOf(shown(thread));
  return {
    open: threads.filter((th) => !over(th)).sort((a, b) => rank(a) - rank(b) || a.id - b.id),
    ended: threads.filter(over).sort((a, b) => b.id - a.id),
  };
}

export function count(threads: Thread[]) {
  const of = (state: ThreadState) => threads.filter((th) => th.state === state).length;
  return { running: of("running"), waiting: of("waiting"), done: of("done") };
}

export const tone = (state: ReturnType<typeof shown>): string =>
  ({ waiting: "ui-neutral", running: "ui-neutral", ready: "ui-warn", stuck: "ui-err", paused: "ui-warn", resting: "ui-neutral", done: "ui-ok", dropped: "ui-neutral" })[state];

export function doing(work: AtWork | undefined): string {
  if (!work) return t("lead.starting");
  if (work.tool) return `${toolLabel(work.tool)} ${work.detail}`.trim();
  return work.stage ? t(`lead.stage.${work.stage}`) : t("lead.starting");
}

/** Eine Zeile darüber, wo ein Thread steht. */
export function status(thread: Standing, board: Pick<Board, "waits" | "at_work">): string {
  if (rests(thread)) {
    const { time, today } = clock(thread.again!);
    return t(today ? "lead.rests" : "lead.restsDay", { time });
  }
  switch (thread.state) {
    case "running":
      return doing(board.at_work[thread.id]);
    case "waiting": {
      const waits = board.waits[thread.id] ?? [];
      return waits.length ? t("lead.waitsFor", { threads: waits.map((id) => `#${id}`).join(", ") }) : t("lead.waitsRoom");
    }
    case "ready":
      return thread.reason ? said(thread.reason) : t("lead.readyText");
    case "done":
      return t(thread.commit ? "lead.merged" : "lead.answered");
    default:
      return thread.reason ? said(thread.reason) : "";
  }
}

/** Alles, was der Mensch mit einem Klick erlauben kann. */
export function allowAll(settings: Settings, info: HarnessInfo | undefined): Settings {
  const autonomy = levels(info).at(-1) ?? settings.autonomy;
  return { ...settings, autonomy, merge: true, push: true };
}

/** Der erste brauchbare Agent, solange niemand gewählt hat. */
export function fitted(settings: Settings, agents: HarnessInfo[]): Settings {
  const info = agents.find((h) => h.kind === settings.harness) ?? agents[0];
  if (!info) return settings;
  const allowed = levels(info);
  const autonomy = allowed.some((level) => level === settings.autonomy) ? settings.autonomy : allowed[0];
  return { ...settings, harness: info.kind, autonomy };
}

/** Die Einstellungen in einer Zeile. */
export function summary(settings: Settings, info: HarnessInfo | undefined): string {
  const parts = [
    info?.label ?? "",
    AUTONOMY_LEVELS.find((level) => level.value === settings.autonomy)?.label ?? "",
    t(settings.merge ? "lead.sum.merge" : "lead.sum.ask"),
    settings.push ? t("lead.sum.push") : "",
    t("lead.sum.atOnce", { n: settings.at_once }),
  ];
  return parts.filter(Boolean).join(" · ");
}

export const leadApi = {
  board: (project: string) => invoke<Board>("lead_board", { project }),
  say: (project: string, text: string) =>
    withBudget(project, (overBudget) => invoke<void>("lead_say", { project, text, overBudget })),
  configure: (project: string, settings: Settings) => invoke<void>("lead_settings", { project, settings }),
  note: (project: string, id: number, text: string) =>
    withBudget(project, (overBudget) => invoke<void>("lead_note", { project, id, text, overBudget })),
  /** Ohne `id` hält alles an. */
  stop: (project: string, id: number | null = null) => invoke<void>("lead_stop", { project, id }),
  /** Ohne `id` geht alles Angehaltene weiter. */
  goOn: (project: string, id: number | null = null) =>
    withBudget(project, (overBudget) => invoke<void>("lead_go_on", { project, id, overBudget })),
  drop: (project: string, id: number) => invoke<void>("lead_drop", { project, id }),
  clear: (project: string) => invoke<void>("lead_clear", { project }),
  onChanged: (project: string, handler: () => void) =>
    listen<string>("lead-changed", (event) => {
      if (event.payload === project) handler();
    }),
  onActivity: (project: string, handler: (id: number, tool: string, detail: string) => void) =>
    listen<Activity>("lead-activity", ({ payload: [of, id, tool, detail] }) => {
      if (of === project) handler(id, tool, detail);
    }),
};
