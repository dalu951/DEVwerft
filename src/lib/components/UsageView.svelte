<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  // Verbrauch je Modell und Projekt (ADR-0018). Die Daten liegen nur lokal.
  import { harnessLabels } from "$lib/models";
  import { workspace } from "$lib/projects.svelte";
  import {
    formatCost,
    formatTokens,
    historyApi,
    periodStart,
    type Period,
    type UsageGroup,
    type UsageSummary,
    type UsageTotals,
  } from "$lib/history";

  const periods: { value: Period; readonly label: string }[] = [
    { value: "week", get label() { return t("usage.week"); } },
    { value: "month", get label() { return t("usage.month"); } },
    { value: "all", get label() { return t("usage.all"); } },
  ];

  let period = $state<Period>("month");
  let summary = $state<UsageSummary | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    const since = periodStart(period);
    historyApi
      .usage(since)
      .then((s) => {
        summary = s;
        error = null;
      })
      .catch((err) => {
        summary = null;
        error = String(err);
      });
  });

  const tokens = (u: UsageTotals) => u.input_tokens + u.output_tokens;
  // Balken nach Kosten, wenn es welche gibt, sonst nach Tokens.
  const byCost = $derived((summary?.total.cost_usd ?? 0) > 0);
  const measure = (u: UsageTotals) => (byCost ? u.cost_usd : tokens(u));

  function agentName(kind: string | null): string {
    return harnessLabels.find((h) => h.kind === kind)?.label ?? kind ?? "";
  }

  function projectName(path: string | null): string {
    if (!path) return t("usage.unknown");
    const known = workspace.projects.find((p) => p.path === path);
    return known?.name ?? path.split(/[\\/]/).filter(Boolean).pop() ?? path;
  }

  function value(totals: UsageTotals): string {
    const parts = [];
    if (totals.priced_runs > 0) parts.push(formatCost(totals.cost_usd));
    if (tokens(totals) > 0) parts.push(t("history.tokens", { n: formatTokens(tokens(totals)) }));
    return parts.join(" · ") || t("usage.noData");
  }

  function runs(n: number): string {
    return t("history.runs", { count: n });
  }

  function share(group: UsageGroup, groups: UsageGroup[]): number {
    const max = Math.max(...groups.map((g) => measure(g.totals)), 0);
    return max > 0 ? Math.max(2, (measure(group.totals) / max) * 100) : 0;
  }
</script>

<section class="usage" aria-labelledby="h-usage">
  <div class="usage-head">
    <h2 id="h-usage">{t("usage.title")}</h2>
    <div class="segments" role="tablist" aria-label={t("usage.period")}>
      {#each periods as p}
        <button role="tab" aria-selected={period === p.value} class:active={period === p.value} onclick={() => (period = p.value)}>
          {p.label}
        </button>
      {/each}
    </div>
  </div>

  {#if error}<div class="notice error" role="alert">{error}</div>{/if}

  {#if summary}
    {#if summary.total.runs === 0}
      <div class="card empty-usage">
        <p class="muted">
          {t("usage.empty")}
        </p>
      </div>
    {:else}
      <div class="figures">
        <div class="figure">
          <span class="figure-label">{t("usage.cost")}</span>
          <span class="figure-value">{summary.total.priced_runs ? formatCost(summary.total.cost_usd) : "–"}</span>
          <span class="figure-sub">
            {summary.total.priced_runs === summary.total.runs
              ? t("usage.reported")
              : t("usage.reportedFor", { priced: summary.total.priced_runs, runs: summary.total.runs })}
          </span>
        </div>
        <div class="figure">
          <span class="figure-label">{t("usage.tokens")}</span>
          <span class="figure-value">{formatTokens(tokens(summary.total))}</span>
          <span class="figure-sub">
            {t("usage.inOut", { input: formatTokens(summary.total.input_tokens), output: formatTokens(summary.total.output_tokens) })}
          </span>
        </div>
        <div class="figure">
          <span class="figure-label">{t("usage.runs")}</span>
          <span class="figure-value">{summary.total.runs}</span>
          <span class="figure-sub">{t("usage.runsSub")}</span>
        </div>
      </div>

      <div class="breakdown">
        <div class="card">
          <h3>{t("usage.byModel")}</h3>
          <ul>
            {#each summary.by_model as g (`${g.harness}:${g.key}`)}
              <li>
                <div class="row">
                  <span class="name">{g.key ?? t("usage.defaultModel")}<span class="muted">{` · ${agentName(g.harness)}`}</span></span>
                  <span class="amount">{value(g.totals)}</span>
                </div>
                <div class="bar" aria-hidden="true"><span style:width="{share(g, summary.by_model)}%"></span></div>
                <span class="muted runs">{runs(g.totals.runs)}</span>
              </li>
            {/each}
          </ul>
        </div>
        <div class="card">
          <h3>{t("usage.byProject")}</h3>
          <ul>
            {#each summary.by_project as g (g.key)}
              <li>
                <div class="row">
                  <span class="name" title={g.key ?? ""}>{projectName(g.key)}</span>
                  <span class="amount">{value(g.totals)}</span>
                </div>
                <div class="bar" aria-hidden="true"><span style:width="{share(g, summary.by_project)}%"></span></div>
                <span class="muted runs">{runs(g.totals.runs)}</span>
              </li>
            {/each}
          </ul>
        </div>
      </div>
      <p class="muted footnote">
        {t("usage.footnote")}
      </p>
    {/if}
  {/if}
</section>

<style>
  .usage { margin-bottom: 28px; }
  .usage-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 10px; }
  .usage-head h2 { margin: 0; }
  .segments { display: flex; background: #f4f4f5; border-radius: 8px; padding: 3px; gap: 2px; font-size: 13px; }
  .segments button { all: unset; padding: 4px 10px; border-radius: 6px; cursor: pointer; white-space: nowrap; }
  .segments button.active { background: #fff; box-shadow: 0 1px 2px rgb(0 0 0 / 0.08); font-weight: 500; }
  .segments button:focus-visible { outline: 2px solid #2563eb; }
  .empty-usage p { margin: 0; }
  .figures { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; margin-bottom: 12px; }
  .figure { display: flex; flex-direction: column; gap: 2px; padding: 14px 16px; border: 1px solid #e4e4e7; border-radius: 12px; background: #fff; }
  .figure-label { font-size: 12px; color: #71717a; }
  .figure-value { font-size: 22px; font-weight: 600; font-variant-numeric: tabular-nums; }
  .figure-sub { font-size: 12px; color: #a1a1aa; }
  .breakdown { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
  .breakdown .card { padding: 16px; }
  h3 { font-size: 13px; margin: 0 0 10px; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  .row { display: flex; justify-content: space-between; gap: 10px; font-size: 13px; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .amount { white-space: nowrap; font-variant-numeric: tabular-nums; }
  .bar { height: 6px; border-radius: 3px; background: #f4f4f5; margin: 6px 0 3px; overflow: hidden; }
  .bar span { display: block; height: 100%; border-radius: 3px; background: #2563eb; }
  .runs { font-size: 11px; }
  .footnote { font-size: 12px; margin: 10px 0 0; }
  @media (max-width: 760px) {
    .figures, .breakdown { grid-template-columns: 1fr; }
  }
  @media (prefers-color-scheme: dark) {
    .segments { background: #27272a; }
    .segments button.active { background: #09090b; }
    .figure { background: #18181b; border-color: #27272a; }
    .bar { background: #27272a; }
    .bar span { background: #60a5fa; }
  }
</style>
