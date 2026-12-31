import { SvelteSet } from "svelte/reactivity";
import { t } from "#lib/i18n/index.svelte";
import { Channel, invoke } from "#lib/tauri";
import { withBudget } from "#lib/budget.svelte";
import { ensureTrusted } from "#lib/trust.svelte";
import { hooksConsent, type Autonomy, type HarnessKind, type SessionRequest } from "#lib/harness";
import { historyApi, newHistoryId, type Entry, type SessionRecord } from "#lib/history";
import { sync, type Leftover, type SyncState } from "#lib/git";
import type { SessionUpdate } from "#lib/queue.svelte";
import { resumeApi, type Limit } from "#lib/resume.svelte";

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
  | { outcome: "secrets"; files: string[] }
  | { outcome: "markers"; found: Leftover[] }
  | ({ outcome: "unsaved" } & Unsaved);

/** Was im Projektordner noch keinen Commit hat und das Übernehmen aufhält. */
export interface Unsaved {
  files: string[];
  /** Es stammt ganz vom Zurückgehen in einer Sitzung (ADR-0075). */
  rewound: boolean;
}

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
  /** Verlauf dieser Arbeitskopie, damit es nach einem Neustart weitergeht (ADR-0079). */
  historyId: string;
  limit: Limit | null;
  /** Die App endete, während der Agent arbeitete. */
  interrupted: boolean;
  /** Dateien, bei denen das letzte Zusammenführen auf Konflikte stieß. */
  conflicts: string[];
  /** Geheimdateien, die der Agent committet hat. */
  secrets: string[];
  /** Konfliktzeichen, die in der Arbeit stehen blieben (ADR-0102). */
  markers: Leftover[];
  unsaved: Unsaved | null;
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
    historyId: newHistoryId(),
    limit: null,
    interrupted: false,
    conflicts: [],
    secrets: [],
    markers: [],
    unsaved: null,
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
  merge: (repo: string, name: string, accepted: Leftover[]) =>
    invoke<MergeOutcome>("parallel_merge", { repo, name, accepted }),
  secure: (repo: string, unsaved: Unsaved) => invoke<string>("parallel_secure", { repo, ...unsaved }),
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

function onEvent(run: Run, event: SessionUpdate) {
  switch (event.kind) {
    // Beim Fortsetzen meldet die App den Auftrag und seinen Lauf.
    case "task":
      run.entries.push({ type: "task", text: event.text });
      run.limit = null;
      run.interrupted = false;
      if (event.process_id !== null) run.processId = event.process_id;
      break;
    case "limit":
      run.limit = { until: event.until };
      break;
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
  run.limit = null;
  run.interrupted = false;
  const channel = listen(run);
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
      return invoke<number>("session_start", { request, hooks: hooksConsent(), onEvent: channel, historyId: run.historyId, overBudget });
    });
  } catch (err) {
    run.running = false;
    run.entries.push({ type: "result", success: false, summary: String(err), cost: null });
  }
}

function listen(run: Run): Channel<SessionUpdate> {
  const channel = new Channel<SessionUpdate>();
  channel.onmessage = (event) => onEvent(run, event);
  return channel;
}

/** Setzt den unterbrochenen Auftrag in einer Arbeitskopie fort. */
export async function continueRun(path: string) {
  const run = parallel.runs[path];
  if (!run || run.running) return;
  run.running = true;
  try {
    await withBudget(path, (overBudget) =>
      resumeApi.session(run.historyId, { autonomy: run.autonomy, ask: false }, listen(run), overBudget),
    );
  } catch (err) {
    run.running = false;
    run.entries.push({ type: "result", success: false, summary: String(err), cost: null });
  }
}

/** Was die Karte einer Arbeitskopie aus dem Verlauf zeigt. */
export function toRunEntries(entries: Entry[]): RunEntry[] {
  return entries.flatMap((e): RunEntry[] => {
    switch (e.type) {
      case "task":
        return [{ type: "task", text: e.text }];
      case "result":
        return [{ type: "result", success: e.success, summary: e.summary, cost: e.cost }];
      case "text":
      case "tool":
      case "notice":
        return [e];
      default:
        return [];
    }
  });
}

function restore(record: SessionRecord, autonomy: Autonomy): Run {
  parallel.runs[record.project] ??= emptyRun(record.harness, autonomy);
  const run = parallel.runs[record.project];
  run.harness = record.harness;
  run.historyId = record.id;
  run.sessionId = record.resume_id;
  run.entries = toRunEntries(record.entries);
  run.limit = record.limit ?? null;
  run.interrupted = record.status === "interrupted";
  return run;
}

/** Zeigt einen Lauf, den die App von selbst begonnen hat. */
async function follow(run: Run) {
  const now = await historyApi.attach(run.historyId, listen(run));
  if (!now) return false;
  run.entries = toRunEntries(now.record.entries);
  run.limit = null;
  run.interrupted = false;
  run.running = true;
  run.processId = now.process_id;
  return true;
}

/** Holt nach einem Neustart zurück, was in den Arbeitskopien geschah. */
export async function restoreRuns(paths: string[], autonomy: Autonomy) {
  const unknown = paths.filter((path) => !parallel.runs[path]);
  if (unknown.length === 0) return;
  const records = await invoke<SessionRecord[]>("resume_copies", { paths: unknown });
  for (const record of records) {
    // Inzwischen kann der Mensch dort selbst begonnen haben.
    if (parallel.runs[record.project]) continue;
    const run = restore(record, autonomy);
    if (record.status === "running") await follow(run);
  }
}

/** Eine Arbeitskopie ging von selbst weiter. */
export async function showResumed(id: string) {
  const found = Object.entries(parallel.runs).find(([, run]) => run.historyId === id);
  if (!found || found[1].running) return;
  const [path, run] = found;
  if (await follow(run)) return;
  const [record] = await invoke<SessionRecord[]>("resume_copies", { paths: [path] });
  if (record) restore(record, run.autonomy);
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
  return [...new SvelteSet(text.split("\n").map((l) => l.trim()).filter(Boolean))];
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

/**
 * Die Konflikte in der Arbeitskopie. Das Übernehmen bricht bei einem Konflikt
 * folgenlos ab, deshalb beginnt der Merge hier noch einmal, diesmal in der Kopie.
 */
export async function conflictsIn(wt: Worktree): Promise<SyncState> {
  const state = await sync.state(wt.path);
  if (state.operation !== "none") return state;
  // Was im Projekt schon steht, prüft hier niemand mehr auf Konfliktzeichen.
  await sync.merge(wt.path, wt.base ?? "main", null);
  return sync.state(wt.path);
}

/** Auftrag an den Agenten, wenn das Zusammenführen auf Konflikte stößt. */
export function conflictTask(wt: Worktree, files: string[]): string {
  const base = wt.base ?? "main";
  return [
    `Führe den aktuellen Stand von „${base}“ in diesen Branch zusammen (git merge ${base}).`,
    `Dabei gibt es Konflikte in: ${files.join(", ")}.`,
    "Läuft der Merge hier schon, setze ihn fort, statt neu anzufangen.",
    "Löse sie so, dass die Änderungen beider Seiten erhalten bleiben, lass die Tests laufen und committe das Ergebnis.",
  ].join(" ");
}

/** Auftrag an den Agenten, wenn er Konfliktzeichen stehen ließ. */
export function leftoverTask(found: Leftover[]): string {
  return [
    `In diesen Dateien stehen noch Konfliktzeichen von Git: ${found.map((l) => `${l.path}:${l.line}`).join(", ")}.`,
    "Löse jede Stelle so auf, dass die Änderungen beider Seiten erhalten bleiben, und entferne die Zeilen mit <<<<<<<, |||||||, ======= und >>>>>>>.",
    "Lass danach die Tests laufen und committe das Ergebnis.",
  ].join(" ");
}

const MAX_NAMED = 6;

/** Dateien für einen Satz. Bei vielen steht nur, wie viele es noch sind. */
export function namedFiles(files: string[]): string {
  const named = files.slice(0, MAX_NAMED).join(", ");
  if (files.length <= MAX_NAMED) return named;
  return t("parallel.filesMore", { files: named, count: files.length - MAX_NAMED });
}

export function forget(path: string) {
  delete parallel.runs[path];
}
