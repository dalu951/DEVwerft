// Codegesundheit (ADR-0161). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/care/health und src-tauri/src/commands/health.rs.
import { listen } from "@tauri-apps/api/event";
import { withBudget } from "#lib/budget.svelte";
import type { HarnessKind } from "#lib/harness";
import { formatDate, formatNumber, said, t } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

export interface Sum {
  files: number;
  lines: number;
  /** Lange Dateien und ihre Zeilen über der Grenze. */
  long: number;
  excess: number;
  doubled: number;
  unused: number;
  dead: number;
  branches: number;
}

export type Kind = "unused" | "double" | "long";
export const KINDS: Kind[] = ["unused", "double", "long"];

export interface Place {
  path: string;
  from: number;
  to: number;
}

export interface Find {
  kind: Kind;
  places: Place[];
  /** Fehlt, wenn es um die ganze Datei geht. */
  name: string | null;
  lines: number;
}

export type Ending =
  | { kind: "proposed"; url: string }
  | { kind: "ready" }
  | { kind: "dropped"; reason: string }
  | { kind: "stopped"; reason: string; detail: string }
  | { kind: "cancelled" };

export interface Tidy {
  id: number;
  harness: HarnessKind;
  alone: boolean;
  kind: Kind;
  places: Place[];
  started: number;
  finished: number | null;
  before: Sum;
  after: Sum | null;
  copy: string | null;
  ending: Ending | null;
}

export type Stage = "baseline" | "changing" | "checking";

export interface HealthView {
  health: { sum: Sum; finds: Find[] } | null;
  at: number;
  past: (Sum & { at: number })[];
  tidies: Tidy[];
  open_from: number;
  next: number;
  auto: HarnessKind | null;
  running: boolean;
  stage: Stage | null;
}

/** Zeilen, die eine Art ausmacht. */
export const amount = (sum: Sum, kind: Kind) => ({ unused: sum.dead, double: sum.doubled, long: sum.excess })[kind];
export const ballast = (sum: Sum) => KINDS.reduce((all, kind) => all + amount(sum, kind), 0);

export const linesText = (n: number) => t("health.lines", { count: n, n: formatNumber(n) });
export const dayText = (unix: number) => formatDate(unix * 1000, { dateStyle: "medium" });
export const placeText = (find: Find, place: Place) =>
  find.kind === "long" || (find.kind === "unused" && !find.name) ? place.path : `${place.path}:${place.from}`;

/** Vergleicht heute mit dem ältesten Stand im Verlauf. */
export function trendText(view: HealthView): string | null {
  const first = view.past[0];
  if (!first || !view.health) return null;
  const [before, after] = [ballast(first), ballast(view.health.sum)];
  const way = after < before ? "less" : after > before ? "more" : "same";
  return t(`health.trend.${way}`, { date: dayText(first.at), before: linesText(before), after: linesText(after) });
}

export function endingText({ ending, copy }: Tidy): string {
  if (!ending) return t("health.end.running");
  const reason = "reason" in ending ? said(ending.reason) : "";
  return t(`health.end.${ending.kind}`, { reason, copy: copy ?? "" });
}

export const healthApi = {
  view: (project: string) => invoke<HealthView>("health_view", { project }),
  /** Fragt vorher nach Freigabe und Budget. */
  tidy: (project: string, harness: HarnessKind) =>
    withBudget(project, (overBudget) => invoke<void>("health_tidy", { project, harness, overBudget })),
  stop: (project: string) => invoke<void>("health_stop", { project }),
  onChanged: (project: string, handler: () => void) =>
    listen<string>("health-changed", (event) => {
      if (event.payload === project) handler();
    }),
};
