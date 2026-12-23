import { t } from "#lib/i18n/index.svelte";
import { Channel, invoke } from "@tauri-apps/api/core";
import { withBudget } from "#lib/budget.svelte";
import { ensureTrusted } from "#lib/trust.svelte";
import { hooksConsent, type Autonomy, type HarnessKind, type SessionEvent, type SessionRequest } from "#lib/harness";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/git/types.rs (ADR-0019)
// und crates/devwerft-core/src/copies (ADR-0076)

export interface Worktree {
  name: string;
  path: string;
  task: string;
  agent: HarnessKind | null;
  branch: string;
  base: string | null;
  changes: string[];
  ahead: number;
  behind: number;
  missing: boolean;
  /** Erster der Ports, die nur diese Arbeitskopie nutzt. */
  port: number | null;
  /** Der Einrichtungsbefehl ist hier noch nicht durchgelaufen. */
  needs_setup: boolean;
}

export interface SkippedFile {
  path: string;
  reason: "missing" | "tracked" | "unsafe";
}

export interface CopySettings {
  /** Ein Befehl je Zeile. */
  setup: string;
  carry: string[];
  place: string | null;
}

export interface CopyOptions {
  settings: CopySettings | null;
  suggestion: { setup: string; carry: string[] };
  branches: string[];
  current: string | null;
}

export interface SetupReport {
  success: boolean;
  cancelled: boolean;
  timed_out: boolean;
  failed: string | null;
  output: string;
}

export interface Space {
  name: string;
  total: number;
  rebuildable: number;
}

export type MergeOutcome =
  | { outcome: "merged"; commit: string; files: string[]; fast_forward: boolean }
  | { outcome: "up-to-date" }
  | { outcome: "conflicts"; files: string[] }
  | { outcome: "secrets"; files: string[] };

export type RunEntry =
  | { type: "task"; text: string }
  | { type: "text"; text: string }
  | { type: "tool"; name: string; detail: string; failed: boolean }
  | { type: "notice"; text: string }
  | { type: "result"; success: boolean; summary: string; cost: number | null };

export interface Run {
  harness: HarnessKind;
  autonomy: Autonomy;
  entries: RunEntry[];
  running: boolean;
  processId: number | null;
  sessionId: string | null;
  /** Dateien, bei denen das letzte Zusammenführen auf Konflikte stieß. */
  conflicts: string[];
  /** Geheimdateien, die der Agent committet hat. */
  secrets: string[];
  /** Der Einrichtungsbefehl läuft. */
  settingUp: boolean;
  /** Warum die Einrichtung nicht geklappt hat. */
  setupReport: SetupReport | null;
  /** Auftrag, der auf die Einrichtung wartet. */
  waiting: Waiting | null;
  /** Der Mensch will ohne Einrichtung weiterarbeiten. */
  skipSetup: boolean;
}

interface Waiting {
  task: string;
  followUp: boolean;
}

export function emptyRun(harness: HarnessKind, autonomy: Autonomy): Run {
  return {
    harness,
    autonomy,
    entries: [],
    running: false,
    processId: null,
    sessionId: null,
    conflicts: [],
    secrets: [],
    settingUp: false,
    setupReport: null,
    waiting: null,
    skipSetup: false,
  };
}

/**
 * Laufende Agenten je Arbeitskopie (Schlüssel: Pfad). Liegt außerhalb der
 * Komponente, damit Agenten weiterlaufen und ihr Verlauf erhalten bleibt,
 * wenn man die Ansicht verlässt.
 */
export const parallel = $state<{ runs: Record<string, Run> }>({ runs: {} });

export const parallelApi = {
  list: (repo: string) => invoke<Worktree[]>("parallel_list", { repo }),
  create: (repo: string, task: string, agent: HarnessKind, base: string | null) =>
    invoke<Worktree & { skipped: SkippedFile[] }>("parallel_create", { repo, task, agent, base }),
  merge: (repo: string, name: string) => invoke<MergeOutcome>("parallel_merge", { repo, name }),
  remove: (repo: string, name: string, keepBranch: boolean) =>
    invoke<void>("parallel_remove", { repo, name, keepBranch }),
  purge: (repo: string, name: string) => invoke<void>("parallel_purge", { repo, name }),
  options: (repo: string) => invoke<CopyOptions>("parallel_options", { repo }),
  saveSettings: (repo: string, settings: CopySettings) =>
    invoke<CopySettings>("parallel_save_settings", { repo, settings }),
  setup: (repo: string, name: string) => invoke<SetupReport>("parallel_setup", { repo, name }),
  stopSetup: (path: string) => invoke<void>("parallel_setup_stop", { path }),
  space: (repo: string) => invoke<Space[]>("parallel_space", { repo }),
  slim: (repo: string, name: string) => invoke<void>("parallel_slim", { repo, name }),
};

/** Status einer Arbeitskopie für die Übersicht. */
export type RunState = "setup" | "working" | "done" | "failed" | "idle";

export function runState(run: Run | undefined): RunState {
  if (!run) return "idle";
  if (run.settingUp) return "setup";
  if (run.running) return "working";
  if (run.setupReport) return "failed";
  const last = run.entries.findLast((e) => e.type === "result");
  if (!last || last.type !== "result") return "idle";
  return last.success ? "done" : "failed";
}

/** Letzte Textnachricht des Agenten, für die Karte. */
export function lastText(run: Run | undefined): string | null {
  const entry = run?.entries.findLast((e) => e.type === "text" || e.type === "result");
  if (!entry) return null;
  if (entry.type === "text") return entry.text;
  if (entry.type === "result") return entry.summary || null;
  return null;
}

/** Kurzer Stand, z. B. „2 Commits · 3 Dateien offen“. */
export function progressLine(wt: Worktree): string {
  const parts: string[] = [];
  if (wt.ahead) parts.push(t("parallel.commits", { count: wt.ahead }));
  if (wt.changes.length) parts.push(t("parallel.openFiles", { count: wt.changes.length }));
  if (!parts.length) parts.push(t("parallel.noChanges"));
  if (wt.behind && wt.base) parts.push(t("parallel.behind", { base: wt.base, count: wt.behind }));
  return parts.join(" · ");
}

export function hasWork(wt: Worktree): boolean {
  return wt.ahead > 0 || wt.changes.length > 0;
}

function onEvent(run: Run, event: SessionEvent) {
  switch (event.kind) {
    case "started":
      run.sessionId = event.session_id || run.sessionId;
      break;
    case "text":
      run.entries.push({ type: "text", text: event.text });
      break;
    case "tool":
      run.entries.push({ type: "tool", name: event.name, detail: event.detail, failed: false });
      break;
    case "tool-failed": {
      const last = run.entries.findLast((e) => e.type === "tool");
      if (last && last.type === "tool") last.failed = true;
      break;
    }
    case "notice":
      run.entries.push({ type: "notice", text: event.message });
      break;
    case "finished":
      run.sessionId = event.session_id ?? run.sessionId;
      run.entries.push({ type: "result", success: event.success, summary: event.summary, cost: event.cost_usd });
      run.running = false;
      run.processId = null;
      break;
  }
}

/**
 * Startet (oder setzt fort) einen Agenten in einer Arbeitskopie. Fehlt dort noch
 * die Einrichtung, läuft sie zuerst. Klappt sie nicht, wartet der Auftrag, bis
 * der Mensch entscheidet.
 */
export async function runIn(
  repo: string,
  wt: Worktree,
  task: string,
  harness: HarnessKind,
  autonomy: Autonomy,
  followUp: boolean,
) {
  const path = wt.path;
  parallel.runs[path] ??= emptyRun(harness, autonomy);
  // Noch einmal lesen: Erst so kommt der überwachte Zustand.
  const run = parallel.runs[path];
  run.harness = harness;
  run.autonomy = autonomy;
  run.setupReport = null;
  run.waiting = null;
  run.entries.push({ type: "task", text: task });
  await launch(repo, wt, run, { task, followUp });
}

/** Startet den Auftrag, der auf die Einrichtung gewartet hat. */
export async function resumeWaiting(repo: string, wt: Worktree, skipSetup: boolean) {
  const run = parallel.runs[wt.path];
  if (!run?.waiting) return;
  const waiting = run.waiting;
  run.waiting = null;
  run.setupReport = null;
  run.skipSetup = skipSetup;
  await launch(repo, wt, run, waiting);
}

async function launch(repo: string, wt: Worktree, run: Run, order: Waiting) {
  const path = wt.path;
  run.running = true;
  const channel = new Channel<SessionEvent>();
  channel.onmessage = (event) => onEvent(run, event);
  const request: SessionRequest = {
    harness: run.harness,
    workdir: path,
    task: order.task,
    autonomy: run.autonomy,
    resume: order.followUp ? run.sessionId : null,
    // Parallele Agenten zeigen noch keine Rückfragen (ADR-0026).
    ask: false,
  };
  try {
    run.processId = await withBudget(path, async (overBudget) => {
      if (wt.needs_setup && !run.skipSetup && !(await setUp(repo, wt, run))) {
        run.running = false;
        run.waiting = order;
        return null;
      }
      return invoke<number>("session_start", { request, hooks: hooksConsent(), onEvent: channel, overBudget });
    });
  } catch (err) {
    run.running = false;
    run.entries.push({ type: "result", success: false, summary: String(err), cost: null });
  }
}

async function setUp(repo: string, wt: Worktree, run: Run): Promise<boolean> {
  run.settingUp = true;
  run.setupReport = null;
  try {
    const report = await parallelApi.setup(repo, wt.name);
    if (!report.success) run.setupReport = report;
    return report.success;
  } finally {
    run.settingUp = false;
  }
}

/** Richtet eine Arbeitskopie ein, ohne danach einen Agenten zu starten. */
export async function setUpOnly(repo: string, wt: Worktree, harness: HarnessKind, autonomy: Autonomy) {
  await ensureTrusted(wt.path);
  parallel.runs[wt.path] ??= emptyRun(harness, autonomy);
  const run = parallel.runs[wt.path];
  run.skipSetup = false;
  await setUp(repo, wt, run);
}

/** Warum die Einrichtung nicht fertig wurde, in einem Satz. */
export function setupFailure(report: SetupReport): string {
  const command = report.failed ?? "";
  if (report.cancelled) return t("parallel.setupCancelled", { command });
  if (report.timed_out) return t("parallel.setupTimedOut", { command });
  return t("parallel.setupFailed", { command });
}

/** Welche gewünschten Dateien nicht mitkamen. */
export function skippedText(skipped: SkippedFile[]): string | null {
  const names = (reason: SkippedFile["reason"]) =>
    skipped.filter((s) => s.reason === reason).map((s) => s.path).join(", ");
  const parts: string[] = [];
  if (names("missing")) parts.push(t("parallel.skippedMissing", { files: names("missing") }));
  if (names("tracked")) parts.push(t("parallel.skippedTracked", { files: names("tracked") }));
  if (names("unsafe")) parts.push(t("parallel.skippedUnsafe", { files: names("unsafe") }));
  return parts.join(" ") || null;
}

/** Eine Liste aus dem Textfeld: ein Eintrag je Zeile. */
export function parseLines(text: string): string[] {
  return [...new Set(text.split("\n").map((l) => l.trim()).filter(Boolean))];
}

/** Legt eine Arbeitskopie an und startet den Agenten darin. */
export async function startParallel(
  repo: string,
  task: string,
  harness: HarnessKind,
  autonomy: Autonomy,
  base: string | null,
) {
  const wt = await parallelApi.create(repo, task, harness, base);
  // Bewusst nicht abwarten: der Agent läuft im Hintergrund weiter.
  void runIn(repo, wt, task, harness, autonomy, false);
  return wt;
}

export async function stopRun(path: string) {
  const run = parallel.runs[path];
  if (run?.settingUp) await parallelApi.stopSetup(path);
  else if (run?.processId != null) await invoke("session_stop", { id: run.processId });
}

/** Auftrag an den Agenten, wenn das Zusammenführen auf Konflikte stößt. */
export function conflictTask(wt: Worktree, files: string[]): string {
  const base = wt.base ?? "main";
  return [
    `Führe den aktuellen Stand von „${base}“ in diesen Branch zusammen (git merge ${base}).`,
    `Dabei gibt es Konflikte in: ${files.join(", ")}.`,
    "Löse sie so, dass die Änderungen beider Seiten erhalten bleiben, lass die Tests laufen und committe das Ergebnis.",
  ].join(" ");
}

export function forget(path: string) {
  delete parallel.runs[path];
}
