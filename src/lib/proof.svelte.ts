// Testen die Tests etwas? Spiegel der Rust-Typen aus
// crates/devwerft-core/src/proof und src-tauri/src/commands/proof.rs (ADR-0083)
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { i18n, t } from "#lib/i18n/index.svelte";
import { ensureTrusted } from "#lib/trust.svelte";

export type AlarmKind = "removed" | "skipped" | "focused" | "none-ran";

export interface Alarm {
  kind: AlarmKind;
  /** Datei, bei "none-ran" der Name der Prüfung. */
  path: string;
  /** Fehlt, wenn es um die ganze Datei geht. */
  name: string | null;
}

export type Activity = "copying" | "setting-up" | "baseline" | "coverage" | "trying";
export type Verdict = "caught" | "survived" | "unusable";
export type Reason = "setup" | "missing" | "red" | "none-ran" | "timed-out";

export interface Fault {
  path: string;
  line: number;
  before: string;
  after: string;
  verdict: Verdict;
}

export interface Gap {
  path: string;
  ranges: [number, number][];
}

export interface Coverage {
  lines: number;
  covered: number;
  gaps: Gap[];
}

export type Outcome =
  | { outcome: "done"; left: number }
  | { outcome: "nothing" }
  | { outcome: "no-tests" }
  | { outcome: "unusable"; reason: Reason; output: string }
  | { outcome: "stopped" };

export interface ProofState {
  activity: Activity | null;
  planned: number;
  faults: Fault[];
  coverage: Coverage | null;
  outcome: Outcome | null;
}

export interface ProofView {
  state: ProofState;
  running: boolean;
  error: string | null;
}

export interface Look {
  alarms: Alarm[];
  base: { commit: string; branch: string | null };
  /** Es gibt geänderte Zeilen, in die ein Fehler passen könnte. */
  testable: boolean;
}

/** Zeitgrenzen in Minuten, die zur Wahl stehen. */
export const MINUTES = [5, 15, 30] as const;

export const survivors = (state: ProofState): Fault[] => state.faults.filter((f) => f.verdict === "survived");

/** Gibt es etwas, das der Agent nachbessern könnte? */
export const lacking = (state: ProofState): boolean => survivors(state).length > 0 || !!state.coverage?.gaps.length;

export function alarmText(alarm: Alarm): string {
  const kind = t(`proof.alarm.${alarm.kind}`);
  return alarm.name ? `${kind}: ${alarm.name}` : `${kind}: ${alarm.path}`;
}

export function activityText(state: ProofState): string {
  switch (state.activity) {
    case null:
      return t("proof.starting");
    case "trying":
      return t("proof.trying", { n: Math.min(state.faults.length + 1, state.planned), total: state.planned });
    default:
      return t(`proof.activity.${state.activity}`);
  }
}

/** Datei und Zeilen, zum Beispiel „a.js, Zeilen 3 bis 5, 9“. */
export function gapText({ path, ranges }: Gap): string {
  const [first] = ranges;
  if (ranges.length === 1 && first[0] === first[1]) return t("proof.line", { path, line: first[0] });
  const lines = ranges.map(([from, to]) => (from === to ? String(from) : t("proof.range", { from, to }))).join(", ");
  return t("proof.lines", { path, lines });
}

/** Das Ergebnis in ein bis zwei Sätzen. */
export function outcomeText(state: ProofState): { text: string; tone: "ok" | "warn" | "neutral" } {
  const outcome = state.outcome;
  switch (outcome?.outcome) {
    case undefined:
      return { text: t("proof.starting"), tone: "neutral" };
    case "nothing":
      return { text: t("proof.nothing"), tone: "neutral" };
    case "no-tests":
      return { text: t("proof.noTests"), tone: "warn" };
    case "unusable":
      return { text: t(`proof.reason.${outcome.reason}`), tone: "warn" };
    case "done":
    case "stopped": {
      const missed = survivors(state).length;
      const all = missed + state.faults.filter((f) => f.verdict === "caught").length;
      const parts = [
        all === 0
          ? t(outcome.outcome === "done" ? "proof.noneUsable" : "proof.stoppedEarly")
          : missed
            ? t("proof.missed", { count: missed, all })
            : t("proof.allCaught", { count: all }),
      ];
      if (outcome.outcome === "stopped" && all > 0) parts.push(t("proof.stopped"));
      if (outcome.outcome === "done" && outcome.left) parts.push(t("proof.left", { count: outcome.left }));
      return { text: parts.join(" "), tone: missed ? "warn" : all ? "ok" : "neutral" };
    }
  }
}

export const proofApi = {
  look: (project: string) => invoke<Look | null>("proof_look", { project }),
  view: (project: string) => invoke<ProofView | null>("proof_view", { project }),
  /** Startet erst, wenn der Mensch dem Projekt vertraut: Es läuft Code daraus. */
  async start(project: string, minutes: number): Promise<void> {
    await ensureTrusted(project);
    await invoke<void>("proof_start", { project, minutes });
  },
  stop: (project: string) => invoke<void>("proof_stop", { project }),
  clear: (project: string) => invoke<void>("proof_clear", { project }),
  brief: (project: string) => invoke<string | null>("proof_brief", { project, answer: i18n.locale }),
  /** Ruft `handler`, sobald sich an der Probe in `project` etwas ändert. */
  onChanged: (project: string, handler: () => void) =>
    listen<string>("proof-changed", (event) => {
      if (event.payload === project) handler();
    }),
};
