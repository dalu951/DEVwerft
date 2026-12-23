import { t } from "#lib/i18n/index.svelte";
import { Channel, invoke } from "@tauri-apps/api/core";
import { withBudget } from "#lib/budget.svelte";
import { hooksConsent, type Autonomy, type HarnessKind, type SessionEvent, type SessionRequest } from "#lib/harness";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/git/types.rs (ADR-0019)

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
}

export type MergeOutcome =
  | { outcome: "merged"; commit: string; files: string[]; fast_forward: boolean }
  | { outcome: "up-to-date" }
  | { outcome: "conflicts"; files: string[] };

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
}

/**
 * Laufende Agenten je Arbeitskopie (Schlüssel: Pfad). Liegt außerhalb der
 * Komponente, damit Agenten weiterlaufen und ihr Verlauf erhalten bleibt,
 * wenn man die Ansicht verlässt.
 */
export const parallel = $state<{ runs: Record<string, Run> }>({ runs: {} });

export const parallelApi = {
  list: (repo: string) => invoke<Worktree[]>("parallel_list", { repo }),
  create: (repo: string, task: string, agent: HarnessKind) =>
    invoke<Worktree>("parallel_create", { repo, task, agent }),
  merge: (repo: string, name: string) => invoke<MergeOutcome>("parallel_merge", { repo, name }),
  remove: (repo: string, name: string, keepBranch: boolean) =>
    invoke<void>("parallel_remove", { repo, name, keepBranch }),
};

/** Status einer Arbeitskopie für die Übersicht. */
export type RunState = "working" | "done" | "failed" | "idle";

export function runState(run: Run | undefined): RunState {
  if (!run) return "idle";
  if (run.running) return "working";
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

/** Startet (oder setzt fort) einen Agenten in der Arbeitskopie `path`. */
export async function runIn(path: string, task: string, harness: HarnessKind, autonomy: Autonomy, followUp: boolean) {
  const existing = parallel.runs[path];
  if (!existing) {
    parallel.runs[path] = { harness, autonomy, entries: [], running: false, processId: null, sessionId: null, conflicts: [] };
  }
  const run = parallel.runs[path];
  run.harness = harness;
  run.autonomy = autonomy;
  run.entries.push({ type: "task", text: task });
  run.running = true;
  const channel = new Channel<SessionEvent>();
  channel.onmessage = (event) => onEvent(parallel.runs[path], event);
  const request: SessionRequest = {
    harness,
    workdir: path,
    task,
    autonomy,
    resume: followUp ? run.sessionId : null,
    // Parallele Agenten zeigen noch keine Rückfragen (ADR-0026).
    ask: false,
  };
  try {
    run.processId = await withBudget(path, (overBudget) =>
      invoke<number>("session_start", { request, hooks: hooksConsent(), onEvent: channel, overBudget }),
    );
  } catch (err) {
    run.running = false;
    run.entries.push({ type: "result", success: false, summary: String(err), cost: null });
  }
}

/** Legt eine Arbeitskopie an und startet den Agenten darin. */
export async function startParallel(repo: string, task: string, harness: HarnessKind, autonomy: Autonomy): Promise<Worktree> {
  const wt = await parallelApi.create(repo, task, harness);
  // Bewusst nicht abwarten: der Agent läuft im Hintergrund weiter.
  void runIn(wt.path, task, harness, autonomy, false);
  return wt;
}

export async function stopRun(path: string) {
  const id = parallel.runs[path]?.processId;
  if (id !== null && id !== undefined) await invoke("session_stop", { id });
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
