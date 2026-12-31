<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import EvalSetupForm from "#lib/components/evals/EvalSetupForm.svelte";
  import EvalProgress from "#lib/components/evals/EvalProgress.svelte";
  import EvalResultTable from "#lib/components/evals/EvalResultTable.svelte";
  import EvalHistoryList from "#lib/components/evals/EvalHistoryList.svelte";
  import { save } from "@tauri-apps/plugin-dialog";
  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import { t, type MessageKey } from "#lib/i18n/index.svelte";
  import { harnessLabels, type ModelProfile } from "#lib/models";
  import {
    evals,
    leader,
    type Contender,
    type EvalEvent,
    type EvalReport,
    type ReportInfo,
    type RunResult,
    type TaskId,
    type TaskInfo,
  } from "#lib/evals";

  let { profiles, harnesses }: { profiles: ModelProfile[]; harnesses: HarnessInfo[] } = $props();

  interface Row {
    harness: HarnessKind;
    profile: string;
  }

  let tasks = $state<TaskInfo[]>([]);
  let chosen = $state<Record<string, boolean>>({});
  let rows = $state<Row[]>([]);
  let attempts = $state(3);
  let history = $state<ReportInfo[]>([]);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  // Laufender oder geöffneter Vergleich
  let running = $state(false);
  let elsewhere = $state(false);
  let stopping = $state(false);
  let progress = $state<{ index: number; total: number; label: string } | null>(null);
  let activity = $state("");
  let current = $state<{ contenders: Contender[]; tasks: TaskId[]; attempts: number } | null>(null);
  let results = $state<RunResult[]>([]);
  let report = $state<EvalReport | null>(null);

  const agentList = $derived.by(() => {
    const installed = harnesses.filter((h) => h.installed);
    return installed.length ? installed : (harnessLabels as HarnessInfo[]);
  });

  function labelOf(kind: HarnessKind): string {
    return harnessLabels.find((h) => h.kind === kind)?.label ?? kind;
  }

  function contenderOf(row: Row): Contender {
    const profile = profiles.find((p) => p.id === row.profile);
    return {
      harness: row.harness,
      profile: profile ? profile.id : null,
      label: `${labelOf(row.harness)} · ${profile ? profile.name : t("evals.ownLoginShort")}`,
    };
  }

  const contenders = $derived(rows.map(contenderOf));
  const selectedTasks = $derived(tasks.filter((task) => chosen[task.id]).map((task) => task.id));
  const duplicate = $derived(
    contenders.some((c, i) => contenders.slice(0, i).some((d) => d.harness === c.harness && d.profile === c.profile)),
  );
  const totalRuns = $derived(contenders.length * selectedTasks.length * attempts);
  const canStart = $derived(!running && !elsewhere && contenders.length > 0 && selectedTasks.length > 0 && !duplicate);
  const best = $derived(report && !running ? leader(report.summary) : null);
  const failures = $derived(results.filter((r) => !r.passed));

  // Welcher Agent zu einem Modell-Profil am besten passt (Qwen-Modelle zuerst in Qwen Code).
  const PREFERRED: Record<"openai" | "anthropic", HarnessKind[]> = {
    openai: ["qwen", "opencode", "codex", "kimi"],
    anthropic: ["claude", "opencode", "kimi"],
  };

  function defaultRows(): Row[] {
    // Jedes Modell-Profil mit dem passendsten Agenten, dazu ein Agent mit eigener Anmeldung.
    const out: Row[] = [];
    for (const p of profiles) {
      const agent = PREFERRED[p.api].find((k) => agentList.some((h) => h.kind === k));
      if (agent) out.push({ harness: agent, profile: p.id });
    }
    const own = agentList[0];
    if (own) out.push({ harness: own.kind, profile: "" });
    return out.slice(0, 3);
  }

  function taskTitle(id: TaskId): string {
    return t(`evals.task.${id}.title` as MessageKey);
  }

  function onEvent(e: EvalEvent) {
    switch (e.kind) {
      case "run-started": {
        const c = current?.contenders[e.contender];
        progress = {
          index: e.index,
          total: e.total,
          label: t("evals.progressLabel", { task: taskTitle(e.task), contender: c?.label ?? "", attempt: e.attempt }),
        };
        activity = "";
        break;
      }
      case "activity":
        activity = e.detail;
        break;
      case "run-finished":
        results.push(e.result);
        break;
      case "done":
        report = e.report;
        results = e.report.results;
        finish();
        break;
      case "failed":
        error = e.message;
        finish();
        break;
    }
  }

  function finish() {
    running = false;
    stopping = false;
    progress = null;
    activity = "";
    refreshHistory();
  }

  async function start() {
    error = null;
    report = null;
    results = [];
    const plan = { contenders: $state.snapshot(contenders), tasks: [...selectedTasks], attempts };
    current = plan;
    running = true;
    progress = { index: 0, total: totalRuns, label: t("evals.preparing") };
    try {
      await evals.start(plan, onEvent);
    } catch (err) {
      error = String(err);
      running = false;
      progress = null;
    }
  }

  async function stop() {
    stopping = true;
    try {
      await evals.stop();
    } catch (err) {
      error = String(err);
    }
  }

  async function open(id: string) {
    error = null;
    try {
      const r = await evals.load(id);
      report = r;
      results = r.results;
      current = { contenders: r.contenders, tasks: r.tasks, attempts: r.attempts };
    } catch (err) {
      error = String(err);
    }
  }

  async function removeReport(id: string) {
    try {
      await evals.remove(id);
      if (report?.id === id) {
        report = null;
        results = [];
        current = null;
      }
      await refreshHistory();
    } catch (err) {
      error = String(err);
    }
  }

  async function copyMarkdown() {
    if (!report) return;
    error = null;
    notice = null;
    try {
      const md = await evals.exportMarkdown(report.id);
      await navigator.clipboard.writeText(md);
      notice = t("evals.copiedMarkdown");
    } catch (err) {
      error = String(err);
    }
  }

  async function saveMarkdown() {
    if (!report) return;
    error = null;
    notice = null;
    try {
      const path = await save({
        defaultPath: `eval-${report.id}.md`,
        filters: [{ name: "Markdown", extensions: ["md"] }],
      });
      if (!path) return;
      await evals.saveMarkdown(report.id, path);
      notice = t("evals.savedMarkdown", { path });
    } catch (err) {
      error = String(err);
    }
  }

  async function refreshHistory() {
    history = await evals.history().catch(() => []);
    if (elsewhere) elsewhere = await evals.running().catch(() => false);
  }

  async function init() {
    try {
      tasks = await evals.tasks();
      chosen = Object.fromEntries(tasks.map((task) => [task.id, true]));
      elsewhere = await evals.running();
      await refreshHistory();
    } catch (err) {
      error = String(err);
    }
  }

  // Erst vorbelegen, wenn die Agenten bekannt sind.
  let seeded = false;
  $effect(() => {
    if (!seeded && harnesses.length) {
      seeded = true;
      rows = defaultRows();
    }
  });

  init();
</script>

<h2 id="vergleichen">{t("evals.title")}</h2>
<section class="card evals" aria-labelledby="vergleichen">
  <p class="muted lead">
    {t("evals.lead")}
  </p>

  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

  <EvalSetupForm
    {profiles}
    {agentList}
    bind:rows
    {tasks}
    bind:chosen
    bind:attempts
    {running}
    {elsewhere}
    {stopping}
    {duplicate}
    {totalRuns}
    {canStart}
    onStart={start}
    onStop={stop}
    onRefresh={refreshHistory}
  />
</section>

{#if running && progress}
  <EvalProgress {progress} {activity} />
{/if}

{#if current && (results.length || report)}
  <EvalResultTable
    {current}
    {results}
    {report}
    {running}
    {best}
    {failures}
    {taskTitle}
    onCopyMarkdown={copyMarkdown}
    onSaveMarkdown={saveMarkdown}
  />
{/if}

{#if history.length}
  <EvalHistoryList {history} activeId={report?.id ?? null} {running} onOpen={open} onRemove={removeReport} />
{/if}

<style>
  .evals { display: grid; gap: 16px; }
  .lead { margin: 0; line-height: 1.5; }
</style>
