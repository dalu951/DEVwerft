// Große Versionssprünge geführt umstellen (ADR-0091, ADR-0157). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/upgrade und src-tauri/src/commands/upgrade.rs.
import { listen } from "@tauri-apps/api/event";
import { withBudget } from "#lib/budget.svelte";
import type { Outdated, ProjectReport } from "#lib/care";
import type { Hidden } from "#lib/foreign";
import type { Autonomy, HarnessInfo, HarnessKind } from "#lib/harness";
import { i18n, said, t } from "#lib/i18n/index.svelte";
import type { Alarm } from "#lib/proof.svelte";
import { invoke } from "#lib/tauri";

export interface Jump {
  project: ProjectReport["project"];
  name: string;
  current: string;
  target: string;
}

export type Stage =
  | "setting-up"
  | "baseline"
  | "reading"
  | "planning"
  | "raising"
  | "changing"
  | "checking"
  | "fixing"
  | "leftovers";

export interface Hit {
  path: string;
  line: number;
  text: string;
}

export interface CheckNote {
  name: string;
  outcome: "passed" | "failed" | "unavailable" | "timed-out";
}

export type Ending = { kind: "done" } | { kind: "stopped"; reason: string; detail: string } | { kind: "cancelled" };

export interface UpgradeState {
  stage: Stage | null;
  finds: { hits: Hit[]; total: number; files: number };
  origins: { title: string; url: string }[];
  /** Abschnitte der Anleitung, die nicht in den Auftrag passten. */
  left_out: number;
  hidden: Hidden[];
  summary: string;
  companions: { name: string; version: string }[];
  steps: { title: string; detail: string; done: boolean }[];
  old: string[];
  old_total: number;
  before: CheckNote[];
  after: CheckNote[];
  /** Keine Prüfung führt Tests aus. */
  untested: boolean;
  fixes: number;
  leftovers: Hit[];
  kept: (Hit & { why: string })[];
  alarms: Alarm[];
  muted: Hit[];
  ending: Ending | null;
  /** Der Hauptbranch passte nicht mehr zu den fertigen Schritten, es ging von vorn los. */
  restarted: boolean;
  /** Nach dem Ende geht es am letzten fertigen Schritt weiter. */
  resumable: boolean;
}

export interface Upgrade {
  id: number;
  project: string;
  jump: Jump;
  harness: HarnessKind;
  autonomy: Autonomy;
  started: number;
  finished: number | null;
  /** Name der Arbeitskopie, solange es sie gibt. */
  copy: string | null;
  path: string | null;
  branch: string | null;
  base: string | null;
  published: boolean;
  pr_url: string | null;
  state: UpgradeState;
}

export interface Order {
  project: string;
  jump: Jump;
  harness: HarnessKind;
  autonomy: Autonomy;
}

export const jumpText = ({ name, current, target }: Jump) => `${name} ${current} → ${target}`;

/** Lässt sich diese neue Hauptversion geführt umstellen? */
export const canJump = (report: ProjectReport, o: Outdated) => o.kind === "major" && report.jumps.includes(o.name);

/** Agenten, die ändern dürfen, mit den Stufen, die dafür infrage kommen. */
export const levels = (info: HarnessInfo | undefined) => (info?.autonomy ?? []).filter((level) => level !== "read-only");
export const usable = (all: HarnessInfo[]) => all.filter((h) => h.installed && levels(h).length > 0);

/** Was gerade geschieht, zum Beispiel „Schritt 2 von 3: Importe ändern“. */
export function stageText(state: UpgradeState): string {
  if (!state.stage) return t("upgrade.starting");
  const at = state.steps.findIndex((step) => !step.done);
  if (state.stage === "changing" && at >= 0) {
    return t("upgrade.step", { n: at + 1, total: state.steps.length, title: state.steps[at].title });
  }
  return t(`upgrade.stage.${state.stage}`);
}

export function endingText(upgrade: Upgrade): { text: string; tone: "ok" | "warn" | "neutral" } {
  const ending = upgrade.state.ending;
  if (!ending) return { text: stageText(upgrade.state), tone: "neutral" };
  if (ending.kind === "stopped") return { text: said(ending.reason), tone: "warn" };
  if (ending.kind === "cancelled") return { text: t("upgrade.cancelled"), tone: "neutral" };
  if (upgrade.published) return { text: t(upgrade.pr_url ? "upgrade.proposed" : "upgrade.branchKept", { branch: upgrade.branch ?? "" }), tone: "ok" };
  return { text: t("upgrade.done"), tone: "ok" };
}

/** Prüfungen am Ende. Bricht der Ablauf früh ab, gibt es nur die davor. */
export function checks(state: UpgradeState): { after: boolean; notes: CheckNote[] } {
  return state.after.length ? { after: true, notes: state.after } : { after: false, notes: state.before };
}

export const placeText = (hit: Hit) => `${hit.path}:${hit.line}`;

export const upgradeApi = {
  list: (project: string) => invoke<Upgrade[]>("upgrade_list", { project }),
  /** Fragt vorher nach Freigabe und Budget. */
  start: (order: Order) =>
    withBudget(order.project, (overBudget) => invoke<number>("upgrade_start", { order, answer: i18n.locale, overBudget })),
  /** Setzt am letzten fertigen Schritt fort. Fragt wie der Start. */
  resume: (project: string, id: number) =>
    withBudget(project, (overBudget) => invoke<void>("upgrade_resume", { id, answer: i18n.locale, overBudget })),
  stop: (id: number) => invoke<void>("upgrade_stop", { id }),
  publish: (id: number) => invoke<{ pr_url: string | null; note: string }>("upgrade_publish", { id }),
  discard: (id: number) => invoke<void>("upgrade_discard", { id }),
  /** Ruft `handler`, sobald sich in `project` etwas ändert. */
  onChanged: (project: string, handler: () => void) =>
    listen<string>("upgrades-changed", (event) => {
      if (event.payload === project) handler();
    }),
};
