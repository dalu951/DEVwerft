<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { save } from "@tauri-apps/plugin-dialog";
  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import { t, type MessageKey, said } from "#lib/i18n/index.svelte";
  import { harnessApis, harnessLabels, type ModelProfile } from "#lib/models";
  import {
    cellTone,
    evals,
    formatCost,
    formatDate,
    formatDuration,
    leader,
    percent,
    type Contender,
    type EvalEvent,
    type EvalReport,
    type ReportInfo,
    type RubricAverages,
    type RunResult,
    type TaskId,
    type TaskInfo,
    type TaskScore,
  } from "#lib/evals";

  let { profiles, harnesses }: { profiles: ModelProfile[]; harnesses: HarnessInfo[] } = $props();

  interface Row {
    harness: HarnessKind;
    profile: string;
  }

  const ATTEMPT_CHOICES = [1, 3, 5];
  const MAX_ROWS = 6;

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

  function fitting(kind: HarnessKind): ModelProfile[] {
    return profiles.filter((p) => harnessApis[kind].includes(p.api));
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

  function addRow() {
    const used = new Set(rows.map((r) => `${r.harness}:${r.profile}`));
    for (const h of agentList) {
      for (const profile of ["", ...fitting(h.kind).map((p) => p.id)]) {
        if (!used.has(`${h.kind}:${profile}`)) {
          rows.push({ harness: h.kind, profile });
          return;
        }
      }
    }
    rows.push({ harness: agentList[0]?.kind ?? "claude", profile: "" });
  }

  function changeAgent(i: number, kind: HarnessKind) {
    const keep = fitting(kind).some((p) => p.id === rows[i].profile);
    rows[i] = { harness: kind, profile: keep ? rows[i].profile : "" };
  }

  function taskTitle(id: TaskId): string {
    return t(`evals.task.${id}.title` as MessageKey);
  }

  function taskDescription(id: TaskId): string {
    return t(`evals.task.${id}.desc` as MessageKey);
  }

  function scoreOf(c: number, task: TaskId): TaskScore {
    const runs = results.filter((r) => r.contender === c && r.task === task);
    const passed = runs.filter((r) => r.passed).length;
    return { task, passed, runs: runs.length, pass_at_k: passed > 0, pass_all: runs.length > 0 && passed === runs.length };
  }

  function problemsOf(c: number, task: TaskId): string {
    return results
      .filter((r) => r.contender === c && r.task === task && !r.passed)
      .map((r) => t("evals.attemptProblem", { attempt: r.attempt, problems: r.problems.map(said).join(" ") }))
      .join("\n");
  }

  function totals(c: number) {
    const mine = results.filter((r) => r.contender === c);
    const passed = mine.filter((r) => r.passed).length;
    const costs = mine.map((r) => r.cost_usd).filter((x): x is number => x !== null);
    return {
      runs: mine.length,
      score: mine.length ? passed / mine.length : 0,
      avg: mine.length ? mine.reduce((s, r) => s + r.duration_ms, 0) / mine.length : 0,
      cost: costs.length ? costs.reduce((a, b) => a + b, 0) : null,
    };
  }

  const best = $derived(report && !running ? leader(report.summary) : null);
  const failures = $derived(results.filter((r) => !r.passed));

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

  function rubricOf(c: number): RubricAverages | null {
    const saved = report?.summary.find((s) => s.contender === c)?.avg_rubric;
    if (saved) return saved;
    const items = results.filter((r) => r.contender === c && r.rubric).map((r) => r.rubric!);
    if (!items.length) return null;
    const avg = (pick: (r: (typeof items)[number]) => number) => items.reduce((sum, r) => sum + pick(r), 0) / items.length;
    return {
      correctness: avg((r) => r.correctness),
      completeness: avg((r) => r.completeness),
      quality: avg((r) => r.quality),
      security: avg((r) => r.security),
      efficiency: avg((r) => r.efficiency),
    };
  }

  function formatRubric(r: RubricAverages): string {
    return t("evals.rubricLine", {
      k: r.correctness.toFixed(1),
      v: r.completeness.toFixed(1),
      q: r.quality.toFixed(1),
      s: r.security.toFixed(1),
      e: r.efficiency.toFixed(1),
    });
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

  <fieldset disabled={running}>
    <legend>{t("evals.contenders")}</legend>
    <div class="contenders">
      {#each rows as row, i (i)}
        <div class="contender">
          <select aria-label={t("evals.agentN", { n: i + 1 })} value={row.harness} onchange={(e) => changeAgent(i, e.currentTarget.value as HarnessKind)}>
            {#each agentList as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
          </select>
          <select aria-label={t("evals.modelN", { n: i + 1 })} bind:value={rows[i].profile} disabled={harnessApis[row.harness].length === 0}>
            <option value="">{t("evals.ownLogin")}</option>
            {#each fitting(row.harness) as p (p.id)}<option value={p.id}>{p.name} · {p.model}</option>{/each}
          </select>
          <button class="icon-btn" aria-label={t("evals.removeN", { n: i + 1 })} onclick={() => rows.splice(i, 1)} disabled={rows.length <= 1}>×</button>
        </div>
      {/each}
    </div>
    {#if duplicate}<p class="small warn">{t("evals.duplicate")}</p>{/if}
    {#if rows.length < MAX_ROWS}
      <button class="secondary" onclick={addRow}>{t("evals.addContender")}</button>
    {/if}
  </fieldset>

  <fieldset disabled={running}>
    <legend>{t("evals.tasks")}</legend>
    <div class="tasks">
      {#each tasks as task (task.id)}
        <label class="task" class:on={chosen[task.id]}>
          <input type="checkbox" bind:checked={chosen[task.id]} />
          <span>
            <strong>{taskTitle(task.id)}</strong>
            <span class="muted">{taskDescription(task.id)}</span>
          </span>
        </label>
      {/each}
    </div>
  </fieldset>

  <fieldset disabled={running}>
    <legend>{t("evals.attempts")}</legend>
    <div class="segmented" role="radiogroup" aria-label={t("evals.attempts")}>
      {#each ATTEMPT_CHOICES as n (n)}
        <button role="radio" aria-checked={attempts === n} class:selected={attempts === n} onclick={() => (attempts = n)}>{n}</button>
      {/each}
    </div>
    <p class="small muted">{t("evals.attemptsHint")}</p>
  </fieldset>

  <div class="row actions">
    {#if running}
      <button class="secondary" onclick={stop} disabled={stopping}>{stopping ? t("evals.stopping") : t("evals.stop")}</button>
    {:else}
      <button class="primary" onclick={start} disabled={!canStart}>{t("evals.start")}</button>
      {#if totalRuns}<span class="muted">{t("evals.runs", { count: totalRuns })}</span>{/if}
    {/if}
  </div>
  {#if elsewhere && !running}
    <p class="notice ok" role="status">
      {t("evals.elsewhere")}
      <button class="secondary" onclick={refreshHistory}>{t("evals.refresh")}</button>
    </p>
  {/if}
</section>

{#if running && progress}
  <section class="card progress" aria-live="polite">
    <div class="row" style="justify-content: space-between">
      <strong>{progress.label}</strong>
      <span class="muted">{t("evals.progressCount", { index: progress.index, total: progress.total })}</span>
    </div>
    <div class="meter" role="progressbar" aria-valuemin="0" aria-valuemax={progress.total} aria-valuenow={Math.max(0, progress.index - 1)}>
      <span style={`width: ${progress.total ? (Math.max(0, progress.index - 1) / progress.total) * 100 : 0}%`}></span>
    </div>
    {#if activity}<p class="mono small activity">{activity}</p>{/if}
  </section>
{/if}

{#if current && (results.length || report)}
  <section class="card result" aria-label={t("evals.result")}>
    <div class="row" style="justify-content: space-between; flex-wrap: wrap; gap: 8px">
      <h3>
        {#if running}{t("evals.interim")}{:else if report}{t("evals.resultFrom", { date: formatDate(report.created_at) })}{/if}
      </h3>
      <div class="row" style="gap: 6px; flex-wrap: wrap">
        {#if report?.cancelled}<span class="badge needs-setup">{t("evals.cancelled")}</span>{/if}
        {#if report && !running}
          <button class="secondary" onclick={copyMarkdown}>{t("evals.copyMarkdown")}</button>
          <button class="secondary" onclick={saveMarkdown}>{t("evals.saveMarkdown")}</button>
        {/if}
      </div>
    </div>
    <div class="scroll">
      <table class="matrix">
        <thead>
          <tr>
            <th scope="col">{t("evals.task")}</th>
            {#each current.contenders as c, i (i)}
              <th scope="col">
                {c.label}
                {#if best === i}<span class="badge healthy">{t("evals.leader")}</span>{/if}
              </th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each current.tasks as task (task)}
            <tr>
              <th scope="row">{taskTitle(task)}</th>
              {#each current.contenders as _, i (i)}
                {@const s = scoreOf(i, task)}
                {@const tone = cellTone(s)}
                <td>
                  {#if tone === "pending"}
                    <span class="muted">–</span>
                  {:else}
                    <span class={`badge ${tone}`} title={problemsOf(i, task) || t("evals.allPassed")}>{s.passed}/{s.runs}</span>
                  {/if}
                </td>
              {/each}
            </tr>
          {/each}
        </tbody>
        <tfoot>
          <tr>
            <th scope="row">{t("evals.passed")}</th>
            {#each current.contenders as _, i (i)}
              {@const sum = totals(i)}
              <td><strong>{sum.runs ? percent(sum.score) : "–"}</strong></td>
            {/each}
          </tr>
          {#if current.contenders.some((_, i) => rubricOf(i) !== null)}
            <tr>
              <th scope="row" title={t("evals.rubricHint")}>{t("evals.rubric")}</th>
              {#each current.contenders as _, i (i)}
                {@const rub = rubricOf(i)}
                <td class="small mono" title={t("evals.rubricHint")}>{rub ? formatRubric(rub) : "–"}</td>
              {/each}
            </tr>
          {/if}
          <tr>
            <th scope="row">{t("evals.avgDuration")}</th>
            {#each current.contenders as _, i (i)}
              {@const sum = totals(i)}
              <td>{sum.runs ? formatDuration(sum.avg) : "–"}</td>
            {/each}
          </tr>
          <tr>
            <th scope="row">{t("evals.cost")}</th>
            {#each current.contenders as _, i (i)}
              <td>{formatCost(totals(i).cost)}</td>
            {/each}
          </tr>
        </tfoot>
      </table>
    </div>
    <p class="small muted">{t("evals.legend", { count: current.attempts })}</p>
    {#if failures.length}
      <details>
        <summary>{t("evals.whyFailed", { count: failures.length })}</summary>
        <ul class="failures">
          {#each failures as f, n (n)}
            <li>
              <strong>{current.contenders[f.contender]?.label}</strong> ·
              {t("evals.failureLine", { task: taskTitle(f.task), attempt: f.attempt, problems: f.problems.map(said).join(" ") })}
            </li>
          {/each}
        </ul>
      </details>
    {/if}
  </section>
{/if}

{#if history.length}
  <h3 class="history-title">{t("evals.history")}</h3>
  <section class="card">
    <ul class="history">
      {#each history as h (h.id)}
        <li class:active={report?.id === h.id}>
          <div>
            <strong class="when">{formatDate(h.created_at)}</strong>
            <span class="muted">
              · {t("evals.historyMeta", { count: h.tasks, attempts: h.attempts })}{h.cancelled ? ` · ${t("evals.cancelled")}` : ""}</span
            >
            <div class="small">
              {#each h.contenders as label, i (i)}
                <span class="pair">{label} <strong>{h.scores[i] !== undefined ? percent(h.scores[i]) : "–"}</strong></span>
              {/each}
            </div>
          </div>
          <div class="row" style="gap: 6px">
            <button class="secondary" onclick={() => open(h.id)} disabled={running}>{t("evals.open")}</button>
            <button class="secondary" onclick={() => removeReport(h.id)} disabled={running}>{t("evals.remove")}</button>
          </div>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .evals { display: grid; gap: 16px; }
  .lead { margin: 0; line-height: 1.5; }
  fieldset { border: 0; padding: 0; margin: 0; display: grid; gap: 8px; min-width: 0; }
  legend { font-weight: 600; margin-bottom: 8px; padding: 0; }
  .contenders { display: grid; gap: 8px; }
  .contender { display: grid; grid-template-columns: 180px 1fr auto; gap: 8px; align-items: center; }
  .contender select { width: 100%; }
  fieldset > .secondary { justify-self: start; }
  .tasks { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 8px; }
  .task {
    display: grid; grid-template-columns: auto 1fr; gap: 10px; align-items: start; padding: 10px 12px;
    border: 1px solid #e4e4e7; border-radius: 10px; cursor: pointer; font-size: 13px;
  }
  .task.on { border-color: #18181b; }
  .task span { display: grid; gap: 2px; }
  .task .muted { font-size: 12px; line-height: 1.4; }
  .task input { margin-top: 2px; }
  .segmented { display: inline-flex; border: 1px solid #e4e4e7; border-radius: 8px; overflow: hidden; justify-self: start; }
  .segmented button { all: unset; padding: 6px 18px; cursor: pointer; font-size: 13px; }
  .segmented button + button { border-left: 1px solid #e4e4e7; }
  .segmented button.selected { background: #18181b; color: #fff; }
  .actions { gap: 12px; }
  .progress { display: grid; gap: 10px; margin-top: 12px; }
  .meter { height: 6px; border-radius: 999px; background: #f4f4f5; overflow: hidden; }
  .meter span { display: block; height: 100%; background: #18181b; transition: width 0.3s; }
  .activity { margin: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .small { font-size: 12px; }
  .warn { color: var(--warn-fg); margin: 0; }
  h3 { margin: 0; font-size: 15px; }
  .history-title { margin-top: 20px; margin-bottom: 8px; }
  .result { margin-top: 12px; display: grid; gap: 12px; }
  .scroll { overflow-x: auto; }
  table.matrix { border-collapse: collapse; width: 100%; font-size: 13px; }
  .matrix th, .matrix td { padding: 8px 10px; border-bottom: 1px solid #f4f4f5; text-align: left; vertical-align: middle; }
  .matrix thead th { font-weight: 600; white-space: nowrap; }
  .matrix thead th .badge { margin-left: 6px; }
  .matrix tbody th, .matrix tfoot th { font-weight: 500; white-space: nowrap; }
  .matrix tfoot tr:first-child th, .matrix tfoot tr:first-child td { border-top: 1px solid #e4e4e7; }
  .matrix td .badge { min-width: 34px; text-align: center; cursor: default; }
  .failures { margin: 8px 0 0; padding-left: 18px; display: grid; gap: 4px; font-size: 13px; }
  details summary { cursor: pointer; font-size: 13px; }
  .history { list-style: none; margin: 0; padding: 0; display: grid; }
  .history li { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 10px 0; border-bottom: 1px solid #f4f4f5; }
  .history li:last-child { border-bottom: 0; }
  .history li.active .when { text-decoration: underline; }
  .pair { margin-right: 14px; }
  p { margin: 0; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .task, :global(:root:not([data-theme="light"])) .segmented, :global(:root:not([data-theme="light"])) .segmented button + button { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .task.on { border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .segmented button.selected { background: #fafafa; color: #09090b; }
    :global(:root:not([data-theme="light"])) .meter { background: #27272a; }
    :global(:root:not([data-theme="light"])) .meter span { background: #fafafa; }
    :global(:root:not([data-theme="light"])) .matrix th, :global(:root:not([data-theme="light"])) .matrix td, :global(:root:not([data-theme="light"])) .history li { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .warn { color: #fde68a; }
  }
  :global(:root[data-theme="dark"]) .task, :global(:root[data-theme="dark"]) .segmented, :global(:root[data-theme="dark"]) .segmented button + button { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .task.on { border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .segmented button.selected { background: #fafafa; color: #09090b; }
  :global(:root[data-theme="dark"]) .meter { background: #27272a; }
  :global(:root[data-theme="dark"]) .meter span { background: #fafafa; }
  :global(:root[data-theme="dark"]) .matrix th, :global(:root[data-theme="dark"]) .matrix td, :global(:root[data-theme="dark"]) .history li { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .warn { color: #fde68a; }
</style>
