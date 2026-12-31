<script lang="ts">
  import LowSpace from "#lib/components/LowSpace.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { untrack } from "svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import { labels, t, said } from "#lib/i18n/index.svelte";
  import { invoke } from "#lib/tauri";
  import {
    AUTONOMY_LEVELS,
    fitAutonomy,
    toolLabel,
    type Autonomy,
    type HarnessInfo,
    type HarnessKind,
  } from "#lib/harness";
  import {
    conflictTask,
    conflictsIn,
    continueRun,
    emptyRun,
    forget,
    hasWork,
    leftoverTask,
    namedFiles,
    lastText,
    parallel,
    parallelApi,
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
    type CopyOptions,
    type RunState,
    type Space,
    type Worktree,
  } from "#lib/parallel.svelte";
  import { formatBytes } from "#lib/backup";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import CopySettings from "#lib/components/CopySettings.svelte";
  import ConflictEditor from "#lib/components/git/ConflictEditor.svelte";
  import Markers from "#lib/components/git/Markers.svelte";
  import { sync, type Leftover, type SyncState } from "#lib/git";
  import ResumeCard from "#lib/components/ResumeCard.svelte";
  import { resumeApi } from "#lib/resume.svelte";

  // Mehrere Agenten gleichzeitig, jeder in seiner eigenen Arbeitskopie (ADR-0019).
  let { repo }: { repo: string } = $props();

  let harnesses = $state<HarnessInfo[]>([]);
  let harness = $state<HarnessKind | null>(null);
  let autonomy = $state<Autonomy>("careful");
  let task = $state("");
  let starting = $state(false);
  let error = $state<string | null>(null);
  /** Eigenes Feld, damit das Auffrischen im Takt keine andere Meldung löscht. */
  let listError = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let worktrees = $state<Worktree[]>([]);
  let loaded = $state(false);
  let open = $state<string | null>(null);
  let confirmDiscard = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let followUps = $state<Record<string, string>>({});

  let options = $state<CopyOptions | null>(null);
  let base = $state<string | null>(null);
  let space = $state<Space[]>([]);

  const installed = $derived(harnesses.filter((h) => h.installed));
  const current = $derived(installed.find((h) => h.kind === harness));
  $effect(() => {
    const fitted = fitAutonomy(current, autonomy);
    if (fitted !== autonomy) autonomy = fitted;
  });
  const working = $derived(worktrees.filter((w) => runState(parallel.runs[w.path]) === "working").length);

  const label = (kind: HarnessKind | null) => harnesses.find((h) => h.kind === kind)?.label ?? kind ?? "Agent";

  async function refresh() {
    try {
      const list = await parallelApi.list(repo);
      await restoreRuns(untrack(() => list.map((wt) => wt.path)), untrack(() => autonomy)).catch(() => {});
      worktrees = list;
      listError = null;
    } catch (err) {
      listError = String(err);
    } finally {
      loaded = true;
    }
  }

  /** Der gewählte Branch, solange es ihn noch gibt, sonst der des Projekts. */
  async function loadOptions() {
    try {
      const next = await parallelApi.options(repo);
      if (!base || !next.branches.includes(base)) base = next.current;
      options = next;
    } catch (err) {
      error = String(err);
    }
  }

  /** Zählt alle Dateien, deshalb nur nach Änderungen und nicht im Takt. */
  async function loadSpace() {
    space = await parallelApi.space(repo).catch(() => []);
  }

  const spaceOf = (wt: Worktree) => space.find((s) => s.name === wt.name);
  const idle = (wt: Worktree) => !["working", "setup"].includes(runState(parallel.runs[wt.path]));
  const total = $derived(space.reduce((sum, s) => sum + s.total, 0));
  /** Was sich gerade löschen lässt, ohne einen Agenten zu stören. */
  const spare = $derived(worktrees.filter((w) => idle(w) && (spaceOf(w)?.rebuildable ?? 0) > 0));
  const spareBytes = $derived(spare.reduce((sum, w) => sum + (spaceOf(w)?.rebuildable ?? 0), 0));

  // Nach jedem Ende eines Laufs oder einer Einrichtung neu messen.
  const settled = $derived(worktrees.filter(idle).map((w) => w.path).join("\n"));
  $effect(() => {
    void settled;
    void repo;
    loadSpace();
  });
  $effect(() => {
    void repo;
    untrack(() => (base = null));
    loadOptions();
  });

  async function freeSpace(list: Worktree[]) {
    busy = list.length === 1 ? list[0].path : "all";
    error = null;
    try {
      for (const wt of list) await parallelApi.slim(repo, wt.name);
      notice = t("parallel.freed");
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
      await Promise.all([refresh(), loadSpace()]);
    }
  }

  async function prepare(wt: Worktree) {
    const kind = parallel.runs[wt.path]?.harness ?? wt.agent ?? harness;
    if (!kind) return;
    error = null;
    try {
      await setUpOnly(repo, wt, kind, autonomy);
    } catch (err) {
      error = String(err);
    }
    await refresh();
  }

  async function resume(wt: Worktree, skipSetup: boolean) {
    await resumeWaiting(repo, wt, skipSetup);
    await refresh();
  }

  /** Nimmt Geheimdateien aus den Commits und versucht das Übernehmen noch einmal. */
  async function takeOutSecrets(wt: Worktree) {
    busy = wt.path;
    error = null;
    try {
      await parallelApi.purge(repo, wt.name);
      parallel.runs[wt.path].secrets = [];
    } catch (err) {
      error = String(err);
      busy = null;
      return;
    }
    await merge(wt);
  }

  async function loadHarnesses() {
    try {
      harnesses = await invoke<HarnessInfo[]>("harnesses");
      harness ??= harnesses.find((h) => h.installed)?.kind ?? null;
    } catch (err) {
      error = String(err);
    }
  }

  // Stand der Arbeitskopien regelmäßig auffrischen, solange die Ansicht offen ist.
  $effect(() => {
    refresh();
    const timer = setInterval(refresh, 4_000);
    return () => clearInterval(timer);
  });
  loadHarnesses();
  $effect(() => {
    const listening = resumeApi.onResumed(({ id }) => void showResumed(id).catch((err) => (error = String(err))));
    return () => void listening.then((stop) => stop()).catch(() => {});
  });

  async function start() {
    if (!harness || !task.trim()) return;
    starting = true;
    error = null;
    notice = null;
    try {
      const wt = await startParallel(repo, task.trim(), harness, autonomy, base);
      notice = skippedText(wt.skipped);
      task = "";
      open = wt.path;
      await refresh();
    } catch (err) {
      error = String(err);
    } finally {
      starting = false;
    }
  }

  async function followUp(wt: Worktree) {
    const text = followUps[wt.path]?.trim();
    const run = parallel.runs[wt.path];
    const kind = run?.harness ?? wt.agent ?? harness;
    if (!text || !kind) return;
    followUps[wt.path] = "";
    await runIn(repo, wt, text, kind, run?.autonomy ?? autonomy, run?.sessionId != null);
  }

  async function merge(wt: Worktree, accepted: Leftover[] = []) {
    busy = wt.path;
    error = null;
    notice = null;
    const known = parallel.runs[wt.path];
    if (known) {
      known.markers = [];
      known.unsaved = null;
    }
    try {
      const outcome = await parallelApi.merge(repo, wt.name, accepted);
      if (outcome.outcome === "markers") {
        parallel.runs[wt.path] ??= emptyRun(wt.agent ?? harness ?? "claude", autonomy);
        parallel.runs[wt.path].markers = outcome.found;
      } else if (outcome.outcome === "unsaved") {
        parallel.runs[wt.path] ??= emptyRun(wt.agent ?? harness ?? "claude", autonomy);
        parallel.runs[wt.path].unsaved = { files: outcome.files, rewound: outcome.rewound };
        confirmed[wt.path] = accepted;
      } else if (outcome.outcome === "conflicts") {
        parallel.runs[wt.path] ??= emptyRun(wt.agent ?? harness ?? "claude", autonomy);
        parallel.runs[wt.path].conflicts = outcome.files;
        open = wt.path;
      } else if (outcome.outcome === "secrets") {
        parallel.runs[wt.path] ??= emptyRun(wt.agent ?? harness ?? "claude", autonomy);
        parallel.runs[wt.path].secrets = outcome.files;
      } else {
        const files = outcome.outcome === "merged" ? outcome.files.length : 0;
        notice =
          outcome.outcome === "merged"
            ? t("parallel.merged", { task: wt.task, base: wt.base ?? t("parallel.yourProject"), count: files })
            : t("parallel.alreadyMerged", { task: wt.task });
        forget(wt.path);
      }
      await refresh();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  /** Konfliktzeichen, die der Mensch bestätigt hat, bevor Ungesichertes aufhielt. */
  const confirmed: Record<string, Leftover[]> = {};

  /** Sichert, was im Projektordner liegt, und übernimmt dann die Arbeit. */
  async function secureAndMerge(wt: Worktree) {
    const unsaved = parallel.runs[wt.path]?.unsaved;
    if (!unsaved) return;
    busy = wt.path;
    error = null;
    try {
      await parallelApi.secure(repo, unsaved);
    } catch (err) {
      error = String(err);
      busy = null;
      return;
    }
    await merge(wt, confirmed[wt.path]);
  }

  async function solve(wt: Worktree, task: string) {
    const run = parallel.runs[wt.path];
    const kind = run?.harness ?? wt.agent ?? harness;
    if (!kind || !run) return;
    const info = installed.find((h) => h.kind === kind);
    run.conflicts = [];
    run.markers = [];
    // Zum Zusammenführen muss der Agent Befehle ausführen dürfen.
    await runIn(repo, wt, task, kind, fitAutonomy(info, "autonomous"), false);
  }

  const solveConflicts = (wt: Worktree) => solve(wt, conflictTask(wt, parallel.runs[wt.path]?.conflicts ?? []));

  let conflictPath = $state<string | null>(null);
  let conflictState = $state<SyncState | null>(null);
  let conflictBusy = $state(false);

  async function openConflictEditor(wt: Worktree) {
    if (conflictPath === wt.path) {
      conflictPath = null;
      conflictState = null;
      return;
    }
    conflictBusy = true;
    error = null;
    try {
      const state = await conflictsIn(wt);
      if (state.conflicts.length === 0) {
        const run = parallel.runs[wt.path];
        if (run) run.conflicts = [];
        notice = t("parallel.conflictGone");
        await refresh();
        return;
      }
      conflictPath = wt.path;
      conflictState = state;
    } catch (err) {
      error = String(err);
    } finally {
      conflictBusy = false;
    }
  }

  function runConflictAction(wt: Worktree, action: () => Promise<string | void>) {
    conflictBusy = true;
    error = null;
    action()
      .then(async (msg) => {
        if (msg) notice = msg;
        const next = await sync.state(wt.path);
        conflictState = next;
        if (next.operation === "none" && next.conflicts.length === 0) {
          conflictPath = null;
          const run = parallel.runs[wt.path];
          if (run) run.conflicts = [];
          await refresh();
        }
      })
      .catch((err) => {
        error = String(err);
      })
      .finally(() => {
        conflictBusy = false;
      });
  }

  async function discard(wt: Worktree, keepBranch: boolean) {
    busy = wt.path;
    error = null;
    confirmDiscard = null;
    try {
      await stopRun(wt.path);
      await parallelApi.remove(repo, wt.name, keepBranch);
      forget(wt.path);
      notice = keepBranch
        ? t("parallel.removedKeep", { branch: wt.branch })
        : t("parallel.discarded", { task: wt.task });
      await refresh();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  function details(wt: Worktree): string {
    const parts = [progressLine(wt)];
    if (wt.port) parts.push(t("parallel.port", { port: String(wt.port) }));
    const used = spaceOf(wt);
    if (used) parts.push(formatBytes(used.total));
    return parts.join(" · ");
  }

  const stateLabel = labels<RunState>("parallel.state");
  const stateClass = { setup: "ui-neutral", working: "ui-neutral", done: "ui-ok", failed: "ui-err", idle: "ui-neutral" } as const;
</script>

{#if error ?? listError}<p class="ui-badge ui-err banner" role="alert"><Pointed text={error ?? listError ?? ""} /></p>{/if}
{#if notice}<p class="ui-badge ui-ok banner" role="status">{notice}</p>{/if}

<section class="ui-card starter" aria-label={t("parallel.startLabel")}>
  <div class="starter-head">
    <h2>{t("parallel.title")}</h2>
    <p class="ui-muted">
      {t("parallel.intro")}
    </p>
  </div>
  {#if harnesses.length && installed.length === 0}
    <p class="ui-muted">{t("parallel.noAgent")}</p>
  {:else}
    <LowSpace project={repo} />
    <div class="starter-row">
      <label class="field">
        <span>{t("sessions.agent")}</span>
        <select class="ui-input" bind:value={harness}>
          {#each installed as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
        </select>
      </label>
      <label class="field">
        <span>{t("sessions.autonomy")}</span>
        <select class="ui-input" bind:value={autonomy}>
          {#each AUTONOMY_LEVELS as level (level.value)}
            <option value={level.value} disabled={current ? !current.autonomy.includes(level.value) : false}>{level.label}</option>
          {/each}
        </select>
      </label>
      {#if options && options.branches.length > 1}
        <label class="field">
          <span>{t("parallel.base")}</span>
          <select class="ui-input" bind:value={base}>
            {#each options.branches as name (name)}<option value={name}>{name}</option>{/each}
          </select>
        </label>
      {/if}
      <CommandNote {harness} project={repo} {autonomy} />
    </div>
    <Dictate bind:value={task}>
    <textarea
      class="ui-input"
      rows="2"
      placeholder={t("parallel.placeholder")}
      bind:value={task}
      onkeydown={(e) => {
        if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) start();
      }}
    ></textarea>
    </Dictate>
    <div class="actions">
      {#if working}<span class="ui-muted small">{t("parallel.working", { count: working })}</span>{/if}
      <button class="ui-btn primary" disabled={starting || !harness || !task.trim()} onclick={start}>
        {starting ? t("parallel.creating") : t("parallel.start")}
      </button>
    </div>
    {#if options}<CopySettings {repo} {options} onSaved={async () => { await Promise.all([loadOptions(), refresh()]); }} />{/if}
  {/if}
</section>

{#if loaded && worktrees.length === 0}
  <p class="ui-muted empty">{t("parallel.empty")}</p>
{/if}

{#if worktrees.length && total}
  <div class="space ui-muted">
    <span>{t("parallel.space", { size: formatBytes(total) })}</span>
    {#if spare.length}
      <button class="ui-btn" disabled={busy !== null} title={t("parallel.freeTitle")} onclick={() => freeSpace(spare)}>
        {t("parallel.free", { size: formatBytes(spareBytes) })}
      </button>
    {/if}
  </div>
{/if}

<div class="grid">
  {#each worktrees as wt (wt.path)}
    {const run = $derived(parallel.runs[wt.path])}
    {const state = $derived(runState(run))}
    {const expanded = $derived(open === wt.path)}
    <article class={["ui-card wt", { working: !idle(wt) }]} aria-label={wt.task}>
      <header>
        <div class="title">
          <h3>{wt.task}</h3>
          <span class="meta ui-muted">{label(run?.harness ?? wt.agent)} · <code>{wt.branch}</code></span>
        </div>
        <span class={["ui-badge", stateClass[state], { pulse: !idle(wt) }]}>{stateLabel[state]}</span>
      </header>

      {#if wt.missing}
        <p class="ui-badge ui-warn">{t("parallel.missing")}</p>
      {:else}
        <p class="progress ui-muted">{details(wt)}</p>
      {/if}

      {#if run?.setupReport}
        <div class="conflict" role="alert">
          <strong>{setupFailure(run.setupReport)}</strong>
          {#if run.setupReport.output}<pre>{run.setupReport.output}</pre>{/if}
          <div class="row">
            {#if run.waiting}
              <button class="ui-btn" onclick={() => resume(wt, false)}>{t("parallel.setupRetry")}</button>
              <button class="ui-btn" onclick={() => resume(wt, true)}>{t("parallel.setupSkip")}</button>
            {:else}
              <button class="ui-btn" onclick={() => prepare(wt)}>{t("parallel.setupRetry")}</button>
            {/if}
          </div>
        </div>
      {:else if wt.needs_setup && idle(wt)}
        <div class="row small">
          <span class="ui-muted">{t("parallel.setupMissing")}</span>
          <button class="ui-btn" onclick={() => prepare(wt)}>{t("parallel.setupNow")}</button>
        </div>
      {/if}

      {#if run?.secrets.length}
        <div class="conflict" role="alert">
          <strong>{t("parallel.secrets")}</strong>
          <span>{t("parallel.secretsText", { files: run.secrets.join(", ") })}</span>
          <button class="ui-btn" disabled={busy === wt.path} onclick={() => takeOutSecrets(wt)}>{t("parallel.secretsOut")}</button>
        </div>
      {/if}

      {#if run?.markers.length && idle(wt)}
        <Markers
          found={run.markers}
          busy={busy === wt.path}
          onAccept={() => merge(wt, run.markers)}
          onAskAgent={() => solve(wt, leftoverTask(run.markers))}
        />
      {/if}

      {#if run?.unsaved && idle(wt)}
        <div class="conflict" role="alert">
          <strong>{t(run.unsaved.rewound ? "parallel.rewound" : "parallel.unsaved")}</strong>
          <span><Pointed text={t(run.unsaved.rewound ? "parallel.rewoundText" : "parallel.unsavedText", { files: namedFiles(run.unsaved.files) })} /></span>
          <button class="ui-btn" disabled={busy === wt.path} onclick={() => secureAndMerge(wt)}>{t("parallel.secure")}</button>
        </div>
      {/if}

      {#if lastText(run) && !expanded}
        <p class="last">{lastText(run)}</p>
      {/if}

      {#if run && idle(wt) && !wt.missing && (run.limit || run.interrupted)}
        <ResumeCard
          work="parallel"
          id={run.historyId}
          agent={harnesses.find((h) => h.kind === run.harness)}
          project={wt.path}
          limit={run.limit}
          interrupted={run.interrupted}
          setup={{ autonomy: run.autonomy, ask: false }}
          onnow={() => continueRun(wt.path)}
        />
      {/if}

      {#if run?.conflicts.length}
        <div class="conflict" role="alert">
          <strong>{t("parallel.conflict")}</strong>
          <span>{t("parallel.conflictFiles", { files: run.conflicts.join(", ") })}</span>
          <div class="row">
            <button class="ui-btn" onclick={() => openConflictEditor(wt)} disabled={conflictBusy}>
              {conflictPath === wt.path ? t("common.cancel") : t("conflict.choose")}
            </button>
            <button class="ui-btn" onclick={() => solveConflicts(wt)}>{t("parallel.solve")}</button>
          </div>
        </div>
        {#if conflictPath === wt.path && conflictState && conflictState.conflicts.length > 0}
          <ConflictEditor
            repo={wt.path}
            status={conflictState}
            busy={conflictBusy}
            run={(action) => runConflictAction(wt, action)}
            onAskAgent={() => solveConflicts(wt)}
          />
        {/if}
      {/if}

      {#if expanded && run}
        <div class="feed" aria-live="polite">
          {#each run.entries as entry, i (i)}
            {#if entry.type === "task"}
              <div class="task">{entry.text}</div>
            {:else if entry.type === "text"}
              <p class="text">{entry.text}</p>
            {:else if entry.type === "tool"}
              <div class={["tool", { failed: entry.failed }]}><span class="verb">{toolLabel(entry.name)}</span><code>{entry.detail}</code></div>
            {:else if entry.type === "notice"}
              <p class="ui-muted small">{said(entry.text)}</p>
            {:else}
              <p class={["result", { bad: !entry.success }]}>{(entry.success ? entry.summary : said(entry.summary)) || (entry.success ? t("parallel.done") : t("parallel.aborted"))}</p>
            {/if}
          {/each}
        </div>
        {#if idle(wt) && !run.waiting}
          <div class="follow">
            <input
              class="ui-input"
              placeholder={t("parallel.followUp")}
              bind:value={followUps[wt.path]}
              onkeydown={(e) => e.key === "Enter" && followUp(wt)}
            />
            <button class="ui-btn" disabled={!followUps[wt.path]?.trim()} onclick={() => followUp(wt)}>{t("sessions.continue")}</button>
          </div>
        {/if}
      {/if}

      {#if confirmDiscard === wt.path}
        <div class="confirm">
          <span>{t("parallel.removeAsk")}</span>
          <button class="ui-btn danger" onclick={() => discard(wt, false)}>{t("parallel.discardAll")}</button>
          {#if hasWork(wt)}<button class="ui-btn" onclick={() => discard(wt, true)}>{t("parallel.keepBranch")}</button>{/if}
          <button class="ui-btn" onclick={() => (confirmDiscard = null)}>{t("common.cancel")}</button>
        </div>
      {:else}
        <footer>
          {#if run}
            <button class="link" onclick={() => (open = expanded ? null : wt.path)}>{expanded ? t("parallel.collapse") : t("parallel.history")}</button>
          {/if}
          <span class="spacer"></span>
          {#if !idle(wt)}
            <button class="ui-btn danger" onclick={() => stopRun(wt.path)}>{t("sessions.stop")}</button>
          {:else}
            <button class="ui-btn" disabled={busy === wt.path} onclick={() => (confirmDiscard = wt.path)}>{t("parallel.discard")}</button>
            <button
              class="ui-btn primary"
              disabled={busy === wt.path || wt.missing || !hasWork(wt)}
              title={hasWork(wt) ? t("parallel.mergeTitle", { base: wt.base ?? t("parallel.theProject") }) : t("parallel.nothing")}
              onclick={() => merge(wt)}
            >
              {busy === wt.path ? t("parallel.merging") : t("parallel.mergeInto", { base: wt.base ?? t("parallel.project") })}
            </button>
          {/if}
        </footer>
      {/if}
    </article>
  {/each}
</div>

<style>
  .banner { display: block; margin-bottom: 12px; padding: 8px 12px; }
  .starter { display: flex; flex-direction: column; gap: 12px; padding: 16px; }
  .starter-head h2 { font-size: 15px; margin: 0 0 4px; }
  .starter-head p { margin: 0; font-size: 13px; }
  .starter-row { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 12px; }
  .space { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 16px; font-size: 13px; }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .conflict pre { max-height: 160px; max-width: 100%; overflow: auto; margin: 0; font-size: 11px; white-space: pre-wrap; }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--text-muted); }
  textarea { width: 100%; resize: vertical; box-sizing: border-box; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; }
  .small { font-size: 12px; }
  .empty { margin: 20px 0; text-align: center; font-size: 13px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(340px, 1fr)); gap: 12px; margin-top: 16px; }
  .wt { display: flex; flex-direction: column; gap: 10px; padding: 14px 16px; }
  .wt.working { border-color: #bbf7d0; }
  .wt header { display: flex; justify-content: space-between; align-items: flex-start; gap: 10px; }
  .title { min-width: 0; }
  h3 { font-size: 14px; margin: 0 0 2px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { font-size: 12px; }
  .meta code { font-size: 11px; }
  .pulse { animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { box-shadow: 0 0 0 4px var(--border); } }
  p { margin: 0; }
  .progress { font-size: 12px; }
  .last { font-size: 13px; line-height: 1.5; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .conflict { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; font-size: 13px; background: #fef9c3; color: #713f12; border-radius: 8px; padding: 10px 12px; }
  .feed { display: flex; flex-direction: column; gap: 6px; max-height: 260px; overflow-y: auto; font-size: 13px; }
  .task { align-self: flex-end; max-width: 85%; background: #18181b; color: #fff; padding: 6px 10px; border-radius: 10px 10px 3px 10px; white-space: pre-wrap; }
  .text { white-space: pre-wrap; line-height: 1.5; }
  .tool { display: flex; gap: 6px; font-size: 12px; border-left: 2px solid #e4e4e7; padding-left: 8px; }
  .tool.failed { border-color: #fca5a5; }
  .tool code { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .verb { color: var(--text-soft); font-weight: 500; white-space: nowrap; }
  .result { font-weight: 500; white-space: pre-wrap; }
  .result.bad { color: var(--err-fg); }
  .follow { display: flex; gap: 8px; }
  .follow input { flex: 1; }
  footer, .confirm { display: flex; align-items: center; gap: 8px; }
  .confirm { font-size: 13px; flex-wrap: wrap; }
  .spacer { flex: 1; }
  .link { all: unset; cursor: pointer; font-size: 12px; color: var(--text-soft); text-decoration: underline; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .wt.working { border-color: #14532d; }
    :global(:root:not([data-theme="light"])) .conflict { background: #422006; color: #fef9c3; }
    :global(:root:not([data-theme="light"])) .task { background: #fafafa; color: #09090b; }
    :global(:root:not([data-theme="light"])) .tool { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .verb, :global(:root:not([data-theme="light"])) .link { color: var(--text-muted); }
  }
  :global(:root[data-theme="dark"]) .wt.working { border-color: #14532d; }
  :global(:root[data-theme="dark"]) .conflict { background: #422006; color: #fef9c3; }
  :global(:root[data-theme="dark"]) .task { background: #fafafa; color: #09090b; }
  :global(:root[data-theme="dark"]) .tool { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .verb, :global(:root[data-theme="dark"]) .link { color: var(--text-muted); }
</style>
