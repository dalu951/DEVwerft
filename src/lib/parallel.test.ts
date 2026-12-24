import { beforeEach, describe, expect, it, vi } from "vitest";
import { i18n } from "./i18n/index.svelte";
import {
  conflictTask,
  conflictsIn,
  continueRun,
  emptyRun,
  forget,
  hasWork,
  lastText,
  leftoverTask,
  namedFiles,
  parallel,
  parallelApi,
  parseLines,
  progressLine,
  restoreRuns,
  resumeWaiting,
  runIn,
  runState,
  setUpOnly,
  setupFailure,
  showResumed,
  skippedText,
  startParallel,
  stopRun,
  type SetupReport,
  type Worktree,
} from "./parallel.svelte";
import type { SessionEvent } from "./harness";

const invoke = vi.hoisted(() => vi.fn());
const channels = vi.hoisted(() => [] as { onmessage?: (event: unknown) => void }[]);
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke,
  Channel: class {
    constructor() {
      channels.push(this as never);
    }
  },
}));

const wt = (more: Partial<Worktree> = {}): Worktree => ({
  name: "suche", path: "/k/suche", task: "Suche", agent: "claude", branch: "devwerft/suche", base: "main",
  changes: [], ahead: 0, behind: 0, missing: false, port: 23100, needs_setup: false, ...more,
});
const report = (more: Partial<SetupReport> = {}): SetupReport => ({
  success: false, cancelled: false, timed_out: false, failed: "npm ci", output: "E404", ...more,
});
const ran = () => invoke.mock.calls.map(([command]) => command).filter((c) => c.startsWith("parallel_") || c.startsWith("session_"));
const emit = (event: Partial<SessionEvent> & { kind: string }) => channels.at(-1)?.onmessage?.(event);
let answers: Record<string, (args: Record<string, unknown>) => unknown>;

beforeEach(() => {
  i18n.set("de");
  for (const path of Object.keys(parallel.runs)) forget(path);
  channels.length = 0;
  answers = {
    session_start: () => 7,
    parallel_setup: () => report({ success: true, failed: null, output: "" }),
    parallel_create: () => ({ ...wt({ needs_setup: true }), skipped: [] }),
  };
  invoke.mockReset();
  invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => answers[command]?.(args) ?? null);
});

describe("Einrichtung vor dem Agenten", () => {
  it("richtet ein und startet dann den Agenten", async () => {
    let during: string | undefined;
    answers.parallel_setup = () => {
      during = runState(parallel.runs["/k/suche"]);
      return report({ success: true });
    };
    await startParallel("/p", "Suche", "claude", "autonomous", "thema");
    await vi.waitFor(() => expect(ran()).toEqual(["parallel_create", "parallel_setup", "session_start"]));
    expect(during).toBe("setup");
    expect(invoke.mock.calls.find(([c]) => c === "parallel_create")?.[1]).toMatchObject({ base: "thema" });
    expect(runState(parallel.runs["/k/suche"])).toBe("working");
  });

  it("überspringt sie, wenn alles bereit ist", async () => {
    await runIn("/p", wt(), "Los", "claude", "careful", false);
    expect(ran()).toEqual(["session_start"]);
  });

  it("hält den Auftrag zurück, bis der Mensch entscheidet", async () => {
    answers.parallel_setup = () => report();
    const copy = wt({ needs_setup: true });
    await runIn("/p", copy, "Los", "claude", "careful", false);
    const run = parallel.runs[copy.path];
    expect(ran()).toEqual(["parallel_setup"]);
    expect(runState(run)).toBe("failed");
    expect(run.waiting?.task).toBe("Los");

    await resumeWaiting("/p", copy, false);
    expect(ran()).toEqual(["parallel_setup", "parallel_setup"]);
    await resumeWaiting("/p", copy, true);
    expect(ran()).toEqual(["parallel_setup", "parallel_setup", "session_start"]);
    expect(invoke.mock.calls.at(-1)?.[1].request.task).toBe("Los");
    expect(run.entries.filter((e) => e.type === "task")).toHaveLength(1);
    // Wer sie einmal übersprungen hat, wird nicht bei jeder Nachfrage gefragt.
    emit({ kind: "finished", success: true, summary: "ok", session_id: "s", cost_usd: null });
    await runIn("/p", copy, "Weiter", "claude", "careful", true);
    expect(ran().filter((c) => c === "parallel_setup")).toHaveLength(2);
    expect(invoke.mock.calls.at(-1)?.[1].request.resume).toBe("s");
  });

  it("zeigt Fehler des Starts im Verlauf und lässt nichts hängen", async () => {
    answers.parallel_setup = () => Promise.reject("nicht freigegeben");
    await runIn("/p", wt({ needs_setup: true }), "Los", "claude", "careful", false);
    const run = parallel.runs["/k/suche"];
    expect([run.running, run.settingUp]).toEqual([false, false]);
    expect(lastText(run)).toBe("nicht freigegeben");
  });

  it("hält das an, was gerade läuft", async () => {
    parallel.runs["/a"] = { ...emptyRun("claude", "careful"), running: true, settingUp: true };
    parallel.runs["/b"] = { ...emptyRun("claude", "careful"), running: true, processId: 3 };
    await stopRun("/a");
    await stopRun("/b");
    await stopRun("/c");
    expect(invoke.mock.calls).toEqual([["parallel_setup_stop", { path: "/a" }], ["session_stop", { id: 3 }]]);
  });

  it("richtet auch ohne Auftrag ein", async () => {
    answers.parallel_setup = () => report({ cancelled: true });
    await setUpOnly("/p", wt({ needs_setup: true }), "claude", "careful");
    const run = parallel.runs["/k/suche"];
    expect(run.waiting).toBeNull();
    expect(setupFailure(run.setupReport!)).toBe("Einrichtung angehalten.");
    expect(ran()).toEqual(["parallel_setup"]);
  });
});

describe("Ereignisse und Texte", () => {
  it("hält den Verlauf fest", async () => {
    await runIn("/p", wt(), "Los", "claude", "careful", false);
    const run = parallel.runs["/k/suche"];
    emit({ kind: "started", session_id: "s1" });
    emit({ kind: "tool", name: "Bash", detail: "npm test" });
    emit({ kind: "tool-failed" });
    emit({ kind: "notice", message: "Hinweis" });
    emit({ kind: "text", text: "Ich baue" });
    expect(lastText(run)).toBe("Ich baue");
    emit({ kind: "finished", success: true, summary: "", session_id: null, cost_usd: 1 });
    expect(run.entries.map((e) => e.type)).toEqual(["task", "tool", "notice", "text", "result"]);
    expect([run.sessionId, runState(run), lastText(run)]).toEqual(["s1", "done", null]);
    expect(runState(undefined)).toBe("idle");
  });

  it("nennt den Grund einer gescheiterten Einrichtung", () => {
    expect(setupFailure(report())).toBe("Die Einrichtung ist bei „npm ci“ gescheitert.");
    expect(setupFailure(report({ timed_out: true }))).toContain("nicht rechtzeitig");
  });

  it("sagt, welche Dateien fehlen", () => {
    expect(skippedText([])).toBeNull();
    const text = skippedText([
      { path: ".env", reason: "tracked" }, { path: "a", reason: "missing" }, { path: "b", reason: "missing" }, { path: "c", reason: "unsafe" },
    ]);
    expect(text).toContain("nicht mehr gibt: a, b.");
    expect(text).toContain("schon enthält: .env.");
    expect(text).toContain("herausführen: c.");
  });

  it("fasst den Stand zusammen", () => {
    expect(progressLine(wt())).toBe("noch keine Änderungen");
    expect(progressLine(wt({ ahead: 1, changes: ["a", "b"], behind: 2 }))).toBe("1 Commit · 2 Dateien offen · main ist 2 Commits weiter");
    expect([hasWork(wt()), hasWork(wt({ ahead: 1 }))]).toEqual([false, true]);
    expect(conflictTask(wt({ base: "thema" }), ["a.ts"])).toContain("git merge thema");
    expect(parseLines(" .env \n\n.env\nweb/.env\n")).toEqual([".env", "web/.env"]);
  });

  it("nennt dem Agenten jede Stelle mit Konfliktzeichen und kürzt lange Dateilisten", () => {
    const task = leftoverTask([
      { path: "a.ts", line: 3, text: "<<<<<<< HEAD" },
      { path: "b.ts", line: 9, text: "<<<<<<< HEAD" },
    ]);
    expect(task).toContain("a.ts:3, b.ts:9");
    expect(namedFiles(["a", "b"])).toBe("a, b");
    expect(namedFiles(["a", "b", "c", "d", "e", "f", "g", "h"])).toBe("a, b, c, d, e, f und 2 weitere");
  });

  it("beginnt den Merge für den Konflikt-Editor in der Arbeitskopie, falls dort keiner läuft", async () => {
    const open = { operation: "merge", conflicts: [{ path: "a.ts" }] };
    const states = [{ operation: "none", conflicts: [] }, open];
    invoke.mockImplementation(async (command: string) => (command === "git_sync_state" ? states.shift() : { outcome: "conflicts" }));
    expect(await conflictsIn(wt({ base: "thema" }))).toEqual(open);
    expect(invoke.mock.calls[1]).toEqual(["git_merge", { repo: wt().path, target: "thema", accepted: null }]);

    invoke.mockClear();
    states.push(open);
    expect(await conflictsIn(wt())).toEqual(open);
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it("ruft jeden Befehl mit Projekt und Namen auf", async () => {
    await parallelApi.list("/p");
    await parallelApi.merge("/p", "a", []);
    await parallelApi.secure("/p", { files: ["a.ts"], rewound: true });
    await parallelApi.remove("/p", "a", true);
    await parallelApi.purge("/p", "a");
    await parallelApi.options("/p");
    await parallelApi.saveSettings("/p", { setup: "", carry: [], place: null });
    await parallelApi.space("/p");
    await parallelApi.slim("/p", "a");
    expect(invoke.mock.calls.every(([, args]) => args.repo === "/p")).toBe(true);
    expect(invoke.mock.calls[2]).toEqual(["parallel_secure", { repo: "/p", files: ["a.ts"], rewound: true }]);
    expect(invoke.mock.calls[3]).toEqual(["parallel_remove", { repo: "/p", name: "a", keepBranch: true }]);
  });
});

describe("Fortsetzen (ADR-0079)", () => {
  const record = (more = {}) => ({
    id: "v1", project: "/k/suche", harness: "claude", model: null, title: "Suche", started_at: 1, updated_at: 2,
    status: "failed", cost_usd: null, tokens: null, resume_id: "g1", limit: { until: 900 },
    entries: [
      { type: "task", text: "Suche" },
      { type: "request", event: { kind: "tool-failed" }, answered: null },
      { type: "result", success: false, summary: "Grenze", cost: null, tokens: null },
    ],
    ...more,
  });

  it("merkt sich die Grenze und macht im selben Verlauf weiter", async () => {
    await runIn("/p", wt(), "Suche", "claude", "careful", false);
    const run = parallel.runs["/k/suche"];
    emit({ kind: "limit", until: 900 });
    emit({ kind: "finished", success: false, summary: "Grenze", session_id: "g1", cost_usd: null });
    expect(run.limit).toEqual({ until: 900 });
    await continueRun("/k/suche");
    const [, args] = invoke.mock.calls.find(([c]) => c === "resume_now")!;
    expect(args).toMatchObject({ historyId: run.historyId, setup: { autonomy: "careful", ask: false }, overBudget: false });
    emit({ kind: "task", text: "Mach weiter", process_id: 9 } as never);
    expect(run).toMatchObject({ limit: null, processId: 9, running: true });
  });

  it("zeigt einen Fehler beim Fortsetzen und bleibt bedienbar", async () => {
    parallel.runs["/k/suche"] = emptyRun("claude", "careful");
    answers.resume_now = () => Promise.reject("Diese Sitzung läuft schon.");
    await continueRun("/k/suche");
    expect(runState(parallel.runs["/k/suche"])).toBe("failed");
    expect(lastText(parallel.runs["/k/suche"])).toBe("Diese Sitzung läuft schon.");
    await continueRun("/k/gibt-es-nicht");
  });

  it("holt nach einem Neustart zurück, was in der Arbeitskopie geschah", async () => {
    answers.resume_copies = () => [record()];
    await restoreRuns(["/k/suche"], "careful");
    const run = parallel.runs["/k/suche"];
    expect(run).toMatchObject({ historyId: "v1", sessionId: "g1", limit: { until: 900 }, interrupted: false, running: false });
    expect(run.entries.map((e) => e.type)).toEqual(["task", "result"]);
    invoke.mockClear();
    await restoreRuns(["/k/suche"], "careful");
    expect(invoke).not.toHaveBeenCalled();
  });

  it("hängt sich an, wenn ein Lauf von selbst weiterging", async () => {
    answers.resume_copies = () => [record()];
    await restoreRuns(["/k/suche"], "careful");
    await showResumed("fremd");
    answers.session_attach = () => ({ record: record({ status: "running", limit: null }), process_id: 4 });
    await showResumed("v1");
    expect(parallel.runs["/k/suche"]).toMatchObject({ running: true, processId: 4, limit: null });
  });

  it("zeigt das Ergebnis, wenn der Lauf schon zu Ende ist", async () => {
    answers.resume_copies = () => [record()];
    await restoreRuns(["/k/suche"], "careful");
    answers.resume_copies = () => [record({ status: "done", limit: null })];
    await showResumed("v1");
    expect(parallel.runs["/k/suche"]).toMatchObject({ running: false, limit: null });
  });
});
