<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { t, type MessageKey } from "#lib/i18n/index.svelte";
  // Verbrauch je Modell, Projekt, Aufgabenart und Tag (ADR-0018, ADR-0035, ADR-0049). Die Daten liegen nur lokal.
  import { amounts, parseLimit } from "#lib/budget.svelte";
  import { harnessLabels } from "#lib/models";
  import { takeFocus } from "#lib/focusTrap";
  import { workspace } from "#lib/projects.svelte";
  import { usageWish } from "#lib/usageWish.svelte";
  import {
    evaluateBudget,
    formatCost,
    formatTokens,
    historyApi,
    periodEnd,
    periodStart,
    type BudgetConfig,
    type DailyUsage,
    type Period,
    type UsageGroup,
    type UsageSummary,
    type UsageTotals,
  } from "#lib/history";

  const periods: { value: Period; readonly label: string }[] = [
    { value: "week", get label() { return t("usage.week"); } },
    { value: "last-week", get label() { return t("usage.lastWeek"); } },
    { value: "month", get label() { return t("usage.month"); } },
    { value: "all", get label() { return t("usage.all"); } },
  ];

  // Der Wochenüberblick führt zu genau seinen Zahlen (ADR-0147).
  const wished = usageWish.take();
  let period = $state<Period>(wished ?? "month");
  const reveal = (node: HTMLElement) => {
    if (wished) takeFocus(node);
  };
  let summary = $state<UsageSummary | null>(null);
  let month = $state<{ all: UsageTotals; project: UsageTotals | null } | null>(null);
  let budget = $state<BudgetConfig>({
    monthly_usd: null,
    warn_percent: 80,
    per_project_usd: {},
    monthly_tokens: null,
    per_project_tokens: {},
  });
  let editingBudget = $state(false);
  // Zahlenfelder liefern Zahlen, leere Felder `null`.
  type Input = string | number | null;
  const MILLION = 1_000_000;
  let limits = $state<Record<"usd" | "tokens" | "projectUsd" | "projectTokens", Input>>({
    usd: "",
    tokens: "",
    projectUsd: "",
    projectTokens: "",
  });
  const project = $derived(workspace.active);
  let warnInput = $state<Input>("80");
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  $effect(() => {
    const since = periodStart(period);
    historyApi
      .usage(since, null, periodEnd(period))
      .then((s) => {
        summary = s;
        error = null;
      })
      .catch((err) => {
        summary = null;
        error = String(err);
      });
  });

  async function loadBudget(path: string | null) {
    try {
      const since = periodStart("month");
      const [cfg, all, own] = await Promise.all([
        historyApi.budgetGet(),
        historyApi.usage(since),
        path ? historyApi.usage(since, path) : null,
      ]);
      if (path !== (project?.path ?? null)) return;
      budget = cfg;
      month = { all: all.total, project: own?.total ?? null };
      fillForm();
    } catch (err) {
      error = String(err);
    }
  }

  function fillForm() {
    const own = project?.path ?? "";
    const millions = (n: number | null | undefined) => (n ? n / MILLION : "");
    limits = {
      usd: budget.monthly_usd ?? "",
      tokens: millions(budget.monthly_tokens),
      projectUsd: budget.per_project_usd[own] ?? "",
      projectTokens: millions(budget.per_project_tokens[own]),
    };
    warnInput = budget.warn_percent;
  }

  $effect(() => {
    void loadBudget(project?.path ?? null);
  });

  function toggleBudget() {
    fillForm();
    editingBudget = !editingBudget;
  }

  async function saveBudget() {
    error = null;
    notice = null;
    const tokenLimit = (input: Input) => {
      const value = parseLimit(input, MILLION);
      return value === null ? null : Math.round(value);
    };
    const next: BudgetConfig = {
      monthly_usd: parseLimit(limits.usd),
      warn_percent: Math.round(Number(warnInput)),
      per_project_usd: { ...budget.per_project_usd },
      monthly_tokens: tokenLimit(limits.tokens),
      per_project_tokens: { ...budget.per_project_tokens },
    };
    if (project) {
      const own = { usd: parseLimit(limits.projectUsd), tokens: tokenLimit(limits.projectTokens) };
      if (own.usd === null) delete next.per_project_usd[project.path];
      else next.per_project_usd[project.path] = own.usd;
      if (own.tokens === null) delete next.per_project_tokens[project.path];
      else next.per_project_tokens[project.path] = own.tokens;
    }
    try {
      await historyApi.budgetSave(next);
      budget = next;
      editingBudget = false;
      notice = t("usage.budgetSaved");
    } catch (err) {
      error = String(err);
    }
  }

  async function exportCsv() {
    error = null;
    notice = null;
    try {
      const csv = await historyApi.exportCsv(periodStart(period), null, periodEnd(period));
      const blob = new Blob([csv], { type: "text/csv;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `devwerft-usage-${period}.csv`;
      a.click();
      URL.revokeObjectURL(url);
      notice = t("usage.exportedCsv");
    } catch (err) {
      error = String(err);
    }
  }

  const tokens = (u: UsageTotals) => u.input_tokens + u.output_tokens;
  const byCost = $derived((summary?.total.cost_usd ?? 0) > 0);
  const measure = (u: UsageTotals) => (byCost ? u.cost_usd : tokens(u));
  /** Eine Zeile je gesetzter Grenze. */
  const budgetLines = $derived.by(() => {
    if (!month) return [];
    const own = project?.path ?? "";
    const rows = [
      { name: t("usage.budgetAll"), totals: month.all, usd: budget.monthly_usd, tokens: budget.monthly_tokens },
      {
        name: project?.name ?? "",
        totals: month.project,
        usd: budget.per_project_usd[own] ?? null,
        tokens: budget.per_project_tokens[own] ?? null,
      },
    ];
    const line = (name: string, spent: number, limit: number | null, unit: "usd" | "tokens") => {
      const status = evaluateBudget(spent, limit, budget.warn_percent);
      return status ? [{ name, status, ...amounts(unit, spent, status.limit_usd) }] : [];
    };
    return rows.flatMap(({ name, totals, usd, tokens: limit }) =>
      totals
        ? [
            ...line(name, totals.cost_usd, usd, "usd"),
            ...line(name, tokens(totals), limit, "tokens"),
          ]
        : [],
    );
  });
  const daily = $derived(summary?.daily ?? []);
  const maxDaily = $derived(Math.max(...daily.map((d) => measure(d.totals)), 0));

  function agentName(kind: string | null): string {
    return harnessLabels.find((h) => h.kind === kind)?.label ?? kind ?? "";
  }

  function projectName(path: string | null): string {
    if (!path) return t("usage.unknown");
    const known = workspace.projects.find((p) => p.path === path);
    return known?.name ?? path.split(/[\\/]/).filter(Boolean).pop() ?? path;
  }

  function kindLabel(key: string | null): string {
    if (!key) return t("usage.kind.legacy");
    const known = ["session", "flow", "ideas", "review", "talks", "care", "eval", "ci-fix", "research", "automation", "upgrade", "explain", "lead", "product"];
    return known.includes(key) ? t(`usage.kind.${key}` as MessageKey) : key;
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

  function barHeight(day: DailyUsage): number {
    return maxDaily > 0 ? Math.max(3, (measure(day.totals) / maxDaily) * 80) : 0;
  }

</script>

<section class="usage" aria-labelledby="h-usage">
  <div class="usage-head">
    <h2 id="h-usage" tabindex="-1" {@attach reveal}>{t("usage.title")}</h2>
    <div class="head-actions">
      <div class="segments" role="tablist" aria-label={t("usage.period")}>
        {#each periods as p (p.value)}
          <button role="tab" aria-selected={period === p.value} class={{ active: period === p.value }} onclick={() => (period = p.value)}>
            {p.label}
          </button>
        {/each}
      </div>
      <button class="secondary" onclick={exportCsv}>{t("usage.exportCsv")}</button>
    </div>
  </div>

  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

  <div class="card budget-card">
    <div class="row">
      <strong>{t("usage.budgetTitle")}</strong>
      <button class="secondary" onclick={toggleBudget}>
        {editingBudget ? t("usage.budgetCancel") : t("usage.budgetEdit")}
      </button>
    </div>
    {#if editingBudget}
      <form class="budget-form" onsubmit={(e) => { e.preventDefault(); saveBudget(); }}>
        <fieldset>
          <legend>{t("usage.budgetAll")}</legend>
          <label>{t("usage.budgetLimit")}
            <input type="number" min="0" step="any" bind:value={limits.usd} />
          </label>
          <label>{t("usage.budgetTokens")}
            <input type="number" min="0" step="any" bind:value={limits.tokens} />
          </label>
        </fieldset>
        {#if project}
          <fieldset>
            <legend>{project.name}</legend>
            <label>{t("usage.budgetLimit")}
              <input type="number" min="0" step="any" bind:value={limits.projectUsd} />
            </label>
            <label>{t("usage.budgetTokens")}
              <input type="number" min="0" step="any" bind:value={limits.projectTokens} />
            </label>
          </fieldset>
        {/if}
        <label>{t("usage.budgetWarn")}
          <input type="number" min="1" max="100" step="1" bind:value={warnInput} />
        </label>
        <button class="primary">{t("usage.budgetSave")}</button>
      </form>
      <p class="muted budget-hint">{t("usage.budgetHint")}</p>
    {:else}
      {#each budgetLines as { name, status, spent, limit }, i (i)}
        <div class="row budget-meta">
          <span>{name}: {t("usage.budgetStatus", { spent, limit, percent: Math.round(status.percent) })}</span>
          <span class={`budget-badge ${status.level}`}>{t(`usage.budgetLevel.${status.level}` as MessageKey)}</span>
        </div>
        <div class="bar budget-bar" aria-hidden="true">
          <span class={status.level} style:width="{Math.min(100, status.percent)}%"></span>
        </div>
      {:else}
        <p class="muted" style="margin: 6px 0 0">{t("usage.budgetUnset")}</p>
      {/each}
    {/if}
  </div>

  {#if summary}
    {#if summary.total.runs === 0}
      <div class="card empty-usage">
        <p class="muted">{t("usage.empty")}</p>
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

      {#if daily.length}
        <div class="card daily-card">
          <h3>{t("usage.daily")}</h3>
          <svg class="trend" viewBox={`0 0 ${Math.max(daily.length * 28, 120)} 104`} role="img" aria-label={t("usage.daily")}>
            {#each daily as d, i (d.date)}
              {const h = $derived(barHeight(d))}
              <g transform={`translate(${i * 28 + 4}, 0)`}>
                <title>{d.date}: {value(d.totals)} ({runs(d.totals.runs)})</title>
                <rect x="0" y={86 - h} width="20" height={h} rx="3" class="trend-bar" />
                <text x="10" y="100" text-anchor="middle" class="trend-label">{d.date.slice(5)}</text>
              </g>
            {/each}
          </svg>
        </div>
      {/if}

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
        {#if (summary.by_kind ?? []).length}
          <div class="card">
            <h3>{t("usage.byKind")}</h3>
            <ul>
              {#each summary.by_kind ?? [] as g (g.key ?? "legacy")}
                <li>
                  <div class="row">
                    <span class="name">{kindLabel(g.key)}</span>
                    <span class="amount">{value(g.totals)}</span>
                  </div>
                  <div class="bar" aria-hidden="true"><span style:width="{share(g, summary.by_kind ?? [])}%"></span></div>
                  <span class="muted runs">{runs(g.totals.runs)}</span>
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </div>
      <p class="muted footnote">{t("usage.footnote")}</p>
    {/if}
  {/if}
</section>

<style>
  .usage { margin-bottom: 28px; display: grid; gap: 12px; }
  .usage-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; }
  .usage-head h2 { margin: 0; }
  .head-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .segments { display: flex; background: #f4f4f5; border-radius: 8px; padding: 3px; gap: 2px; font-size: 13px; }
  .segments button { all: unset; padding: 4px 10px; border-radius: 6px; cursor: pointer; white-space: nowrap; }
  .segments button.active { background: #fff; box-shadow: 0 1px 2px rgb(0 0 0 / 0.08); font-weight: 500; }
  .segments button:focus-visible { outline: 2px solid #2563eb; }
  .budget-card { padding: 14px 16px; }
  .budget-form { display: flex; gap: 10px; align-items: end; flex-wrap: wrap; margin-top: 10px; }
  .budget-form label { display: grid; gap: 4px; font-size: 12px; }
  .budget-form fieldset { display: flex; gap: 10px; align-items: end; flex-wrap: wrap; border: 0; margin: 0; padding: 0; flex-basis: 100%; }
  .budget-form legend { font-size: 13px; font-weight: 600; padding: 0; margin-bottom: 6px; }
  .budget-hint { font-size: 12px; margin: 12px 0 0; line-height: 1.55; }
  .budget-meta { margin-top: 8px; align-items: center; }
  .budget-badge { font-size: 11px; padding: 2px 8px; border-radius: 999px; font-weight: 600; }
  .budget-badge.ok { background: var(--ok-bg); color: var(--ok-fg); }
  .budget-badge.warn { background: var(--warn-bg); color: var(--warn-fg); }
  .budget-badge.exceeded { background: var(--err-bg); color: var(--err-fg); }
  .budget-bar span.ok { background: #16a34a; }
  .budget-bar span.warn { background: #ca8a04; }
  .budget-bar span.exceeded { background: #dc2626; }
  .empty-usage p { margin: 0; }
  .figures { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; }
  .figure { display: flex; flex-direction: column; gap: 2px; padding: 14px 16px; border: 1px solid #e4e4e7; border-radius: 12px; background: #fff; }
  .figure-label { font-size: 12px; color: var(--text-muted); }
  .figure-value { font-size: 22px; font-weight: 600; font-variant-numeric: tabular-nums; }
  .figure-sub { font-size: 12px; color: var(--text-subtle); }
  .daily-card { padding: 16px; overflow-x: auto; }
  .trend { width: 100%; max-height: 120px; display: block; }
  .trend-bar { fill: #2563eb; }
  .trend-label { font-size: 8px; fill: #71717a; }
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
  .footnote { font-size: 12px; margin: 0; }
  @media (max-width: 760px) {
    .figures, .breakdown { grid-template-columns: 1fr; }
  }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .segments { background: #27272a; }
    :global(:root:not([data-theme="light"])) .segments button.active { background: #09090b; }
    :global(:root:not([data-theme="light"])) .figure { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .bar { background: #27272a; }
    :global(:root:not([data-theme="light"])) .bar span, :global(:root:not([data-theme="light"])) .trend-bar { fill: #60a5fa; background: #60a5fa; }
    :global(:root:not([data-theme="light"])) .trend-label { fill: #a1a1aa; }
  }
  :global(:root[data-theme="dark"]) .segments { background: #27272a; }
  :global(:root[data-theme="dark"]) .segments button.active { background: #09090b; }
  :global(:root[data-theme="dark"]) .figure { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .bar { background: #27272a; }
  :global(:root[data-theme="dark"]) .bar span, :global(:root[data-theme="dark"]) .trend-bar { fill: #60a5fa; background: #60a5fa; }
  :global(:root[data-theme="dark"]) .trend-label { fill: #a1a1aa; }
</style>
