<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import { labels, t } from "#lib/i18n/index.svelte";
  import { invoke } from "@tauri-apps/api/core";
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
    forget,
    hasWork,
    lastText,
    parallel,
    parallelApi,
    progressLine,
    runIn,
    runState,
    startParallel,
    stopRun,
    type Worktree,
  } from "#lib/parallel.svelte";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import ConflictEditor from "#lib/components/git/ConflictEditor.svelte";
  import { sync, type SyncState } from "#lib/git";

  // Mehrere Agenten gleichzeitig, jeder in seiner eigenen Arbeitskopie (ADR-0019).
  let { repo }: { repo: string } = $props();

  let harnesses = $state<HarnessInfo[]>([]);
  let harness = $state<HarnessKind | null>(null);
  let autonomy = $state<Autonomy>("careful");
  let task = $state("");
  let starting = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let worktrees = $state<Worktree[]>([]);
  let loaded = $state(false);
  let open = $state<string | null>(null);
  let confirmDiscard = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let followUps = $state<Record<string, string>>({});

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
      worktrees = await parallelApi.list(repo);
      error = null;
    } catch (err) {
      error = String(err);
    } finally {
      loaded = true;
    }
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

  async function start() {
    if (!harness || !task.trim()) return;
    starting = true;
    error = null;
    notice = null;
    try {
      const wt = await startParallel(repo, task.trim(), harness, autonomy);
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
    await runIn(wt.path, text, kind, run?.autonomy ?? autonomy, run?.sessionId != null);
  }

  async function merge(wt: Worktree) {
    busy = wt.path;
    error = null;
    notice = null;
    try {
      const outcome = await parallelApi.merge(repo, wt.name);
      if (outcome.outcome === "conflicts") {
        const run = parallel.runs[wt.path];
        if (run) run.conflicts = outcome.files;
        else
          parallel.runs[wt.path] = {
            harness: wt.agent ?? harness ?? "claude",
            autonomy,
            entries: [],
            running: false,
            processId: null,
            sessionId: null,
            conflicts: outcome.files,
          };
        open = wt.path;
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

  async function solveConflicts(wt: Worktree) {
    const run = parallel.runs[wt.path];
    const kind = run?.harness ?? wt.agent ?? harness;
    if (!kind || !run) return;
    const info = installed.find((h) => h.kind === kind);
    const files = run.conflicts;
    run.conflicts = [];
    // Zum Zusammenführen muss der Agent Befehle ausführen dürfen.
    await runIn(wt.path, conflictTask(wt, files), kind, fitAutonomy(info, "autonomous"), false);
  }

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
      const state = await sync.state(wt.path);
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

  const stateLabel = labels<"working" | "done" | "failed" | "idle">("parallel.state");
  const stateClass = { working: "ui-neutral", done: "ui-ok", failed: "ui-err", idle: "ui-neutral" } as const;
</script>

{#if error}<p class="ui-badge ui-err banner" role="alert">{error}</p>{/if}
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
    <div class="starter-row">
      <label class="field">
        <span>{t("sessions.agent")}</span>
        <select class="ui-input" bind:value={harness}>
          {#each installed as h}<option value={h.kind}>{h.label}</option>{/each}
        </select>
      </label>
      <label class="field">
        <span>{t("sessions.autonomy")}</span>
        <select class="ui-input" bind:value={autonomy}>
          {#each AUTONOMY_LEVELS as level}
            <option value={level.value} disabled={current ? !current.autonomy.includes(level.value) : false}>{level.label}</option>
          {/each}
        </select>
      </label>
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
  {/if}
</section>

{#if loaded && worktrees.length === 0}
  <p class="ui-muted empty">{t("parallel.empty")}</p>
{/if}

<div class="grid">
  {#each worktrees as wt (wt.path)}
    {@const run = parallel.runs[wt.path]}
    {@const state = runState(run)}
    {@const expanded = open === wt.path}
    <article class="ui-card wt" class:working={state === "working"} aria-label={wt.task}>
      <header>
        <div class="title">
          <h3>{wt.task}</h3>
          <span class="meta ui-muted">{label(run?.harness ?? wt.agent)} · <code>{wt.branch}</code></span>
        </div>
        <span class="ui-badge {stateClass[state]}" class:pulse={state === "working"}>{stateLabel[state]}</span>
      </header>

      {#if wt.missing}
        <p class="ui-badge ui-warn">{t("parallel.missing")}</p>
      {:else}
        <p class="progress ui-muted">{progressLine(wt)}</p>
      {/if}

      {#if lastText(run) && !expanded}
        <p class="last">{lastText(run)}</p>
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
          {#each run.entries as entry}
            {#if entry.type === "task"}
              <div class="task">{entry.text}</div>
            {:else if entry.type === "text"}
              <p class="text">{entry.text}</p>
            {:else if entry.type === "tool"}
              <div class="tool" class:failed={entry.failed}><span class="verb">{toolLabel(entry.name)}</span><code>{entry.detail}</code></div>
            {:else if entry.type === "notice"}
              <p class="ui-muted small">{entry.text}</p>
            {:else}
              <p class="result" class:bad={!entry.success}>{entry.summary || (entry.success ? t("parallel.done") : t("parallel.aborted"))}</p>
            {/if}
          {/each}
        </div>
        {#if state !== "working"}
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
          {#if state === "working"}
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
  .starter-row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: #71717a; }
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
  @keyframes pulse { 50% { opacity: 0.5; } }
  p { margin: 0; }
  .progress { font-size: 12px; }
  .last { font-size: 13px; line-height: 1.5; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .conflict { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; font-size: 13px; background: #fef9c3; color: #713f12; border-radius: 8px; padding: 10px 12px; }
  .feed { display: flex; flex-direction: column; gap: 6px; max-height: 260px; overflow-y: auto; font-size: 13px; }
  .task { align-self: flex-end; max-width: 85%; background: #18181b; color: #fff; padding: 6px 10px; border-radius: 10px 10px 3px 10px; white-space: pre-wrap; }
  .text { white-space: pre-wrap; line-height: 1.5; }
  .tool { display: flex; gap: 6px; font-size: 12px; border-left: 2px solid #e4e4e7; padding-left: 8px; }
  .tool.failed { border-color: #fca5a5; }
  .tool code { color: #71717a; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .verb { color: #52525b; font-weight: 500; white-space: nowrap; }
  .result { font-weight: 500; white-space: pre-wrap; }
  .result.bad { color: #b91c1c; }
  .follow { display: flex; gap: 8px; }
  .follow input { flex: 1; }
  footer, .confirm { display: flex; align-items: center; gap: 8px; }
  .confirm { font-size: 13px; flex-wrap: wrap; }
  .spacer { flex: 1; }
  .link { all: unset; cursor: pointer; font-size: 12px; color: #52525b; text-decoration: underline; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .wt.working { border-color: #14532d; }
    :global(:root:not([data-theme="light"])) .conflict { background: #422006; color: #fef9c3; }
    :global(:root:not([data-theme="light"])) .task { background: #fafafa; color: #09090b; }
    :global(:root:not([data-theme="light"])) .tool { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .verb, :global(:root:not([data-theme="light"])) .link { color: #a1a1aa; }
  }
  :global(:root[data-theme="dark"]) .wt.working { border-color: #14532d; }
  :global(:root[data-theme="dark"]) .conflict { background: #422006; color: #fef9c3; }
  :global(:root[data-theme="dark"]) .task { background: #fafafa; color: #09090b; }
  :global(:root[data-theme="dark"]) .tool { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .verb, :global(:root[data-theme="dark"]) .link { color: #a1a1aa; }
</style>
