<script lang="ts">
  import { t, said } from "#lib/i18n/index.svelte";
  import {
    cellTone,
    formatCost,
    formatDate,
    formatDuration,
    percent,
    type Contender,
    type EvalReport,
    type RubricAverages,
    type RunResult,
    type TaskId,
    type TaskScore,
  } from "#lib/evals";

  let {
    current,
    results,
    report,
    running,
    best,
    failures,
    taskTitle,
    onCopyMarkdown,
    onSaveMarkdown,
  }: {
    current: { contenders: Contender[]; tasks: TaskId[]; attempts: number };
    results: RunResult[];
    report: EvalReport | null;
    running: boolean;
    best: number | null;
    failures: RunResult[];
    taskTitle: (id: TaskId) => string;
    onCopyMarkdown: () => void;
    onSaveMarkdown: () => void;
  } = $props();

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
  const summaryRows = $derived(current.contenders.map((_, i) => totals(i)));
  const rubrics = $derived(current.contenders.map((_, i) => rubricOf(i)));
  const hasRubrics = $derived(rubrics.some((r) => r !== null));
  const scoreMatrix = $derived(
    current.tasks.map((task) => ({
      task,
      cells: current.contenders.map((_, i) => {
        const score = scoreOf(i, task);
        return { score, tone: cellTone(score), problems: problemsOf(i, task) };
      }),
    })),
  );
</script>

<section class="card result" aria-label={t("evals.result")}>
  <div class="row header">
    <h3>
      {#if running}{t("evals.interim")}{:else if report}{t("evals.resultFrom", { date: formatDate(report.created_at) })}{/if}
    </h3>
    <div class="row export-actions">
      {#if report?.cancelled}<span class="badge needs-setup">{t("evals.cancelled")}</span>{/if}
      {#if report && !running}
        <button class="secondary" onclick={onCopyMarkdown}>{t("evals.copyMarkdown")}</button>
        <button class="secondary" onclick={onSaveMarkdown}>{t("evals.saveMarkdown")}</button>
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
        {#each scoreMatrix as row (row.task)}
          <tr>
            <th scope="row">{taskTitle(row.task)}</th>
            {#each row.cells as cell, i (i)}
              <td>
                {#if cell.tone === "pending"}
                  <span class="muted">–</span>
                {:else}
                  <span class={`badge ${cell.tone}`} title={cell.problems || t("evals.allPassed")}>{cell.score.passed}/{cell.score.runs}</span>
                {/if}
              </td>
            {/each}
          </tr>
        {/each}
      </tbody>
      <tfoot>
        <tr>
          <th scope="row">{t("evals.passed")}</th>
          {#each summaryRows as sum, i (i)}
            <td><strong>{sum.runs ? percent(sum.score) : "–"}</strong></td>
          {/each}
        </tr>
        {#if hasRubrics}
          <tr>
            <th scope="row" title={t("evals.rubricHint")}>{t("evals.rubric")}</th>
            {#each rubrics as rub, i (i)}
              <td class="small mono" title={t("evals.rubricHint")}>{rub ? formatRubric(rub) : "–"}</td>
            {/each}
          </tr>
        {/if}
        <tr>
          <th scope="row">{t("evals.avgDuration")}</th>
          {#each summaryRows as sum, i (i)}
            <td>{sum.runs ? formatDuration(sum.avg) : "–"}</td>
          {/each}
        </tr>
        <tr>
          <th scope="row">{t("evals.cost")}</th>
          {#each summaryRows as sum, i (i)}
            <td>{formatCost(sum.cost)}</td>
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

<style>
  .result { margin-top: 12px; display: grid; gap: 12px; }
  .header { justify-content: space-between; flex-wrap: wrap; gap: 8px; }
  .export-actions { gap: 6px; flex-wrap: wrap; }
  h3 { margin: 0; font-size: 15px; }
  .scroll { overflow-x: auto; }
  table.matrix { border-collapse: collapse; width: 100%; font-size: 13px; }
  .matrix th, .matrix td { padding: 8px 10px; border-bottom: 1px solid var(--border-subtle); text-align: left; vertical-align: middle; }
  .matrix thead th { font-weight: 600; white-space: nowrap; }
  .matrix thead th .badge { margin-left: 6px; }
  .matrix tbody th, .matrix tfoot th { font-weight: 500; white-space: nowrap; }
  .matrix tfoot tr:first-child th, .matrix tfoot tr:first-child td { border-top: 1px solid var(--border); }
  .matrix td .badge { min-width: 34px; text-align: center; cursor: default; }
  .failures { margin: 8px 0 0; padding-left: 18px; display: grid; gap: 4px; font-size: 13px; }
  details summary { cursor: pointer; font-size: 13px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .small { font-size: 12px; }
  p { margin: 0; }
</style>
