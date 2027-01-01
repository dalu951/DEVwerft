<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { triage, type TriageItem, type TriageReport } from "#lib/care";

  let { repo, onBuildIssue }: { repo: string; onBuildIssue?: (item: TriageItem) => void } = $props();

  const filters = ["all", "unlabeled", "stale", "prs"] as const;
  let filter = $state<(typeof filters)[number]>("all");
  let staleDays = $state(60);
  let report = $state<TriageReport | null>(null);
  let closing = $state<string | null>(null);
  let comment = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  const items = $derived(report?.items ?? []);
  // Work Items und Pull Requests können bei Azure DevOps dieselbe Nummer haben.
  const keyOf = (i: TriageItem) => `${i.issue.is_pull_request ? "pr" : "issue"}-${i.issue.number}`;
  const shownFilters = $derived(filters.filter((f) => f !== "unlabeled" || report?.labels !== false));
  const counts = $derived({
    all: items.length,
    "unlabeled": items.filter((i) => i.issue.labels.length === 0).length,
    "stale": items.filter((i) => i.stale).length,
    "prs": items.filter((i) => i.issue.is_pull_request).length,
  });
  const visible = $derived(
    items.filter((i) =>
      filter === "unlabeled" ? i.issue.labels.length === 0
      : filter === "stale" ? i.stale
      : filter === "prs" ? i.issue.is_pull_request
      : true,
    ),
  );
  const withSuggestions = $derived(items.filter((i) => i.suggested_labels.length > 0));

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function load() {
    report = await triage.load(repo, staleDays);
  }

  function applyLabels(list: TriageItem[]) {
    run(async () => {
      for (const item of list) {
        await triage.label(repo, item.issue.number, item.issue.is_pull_request, item.suggested_labels);
      }
      notice = t("triage.labeled", { count: list.length });
      await load();
    });
  }

  function startClose(item: TriageItem) {
    closing = keyOf(item);
    comment = t("triage.closeComment", { days: item.idle_days });
  }

  function close(item: TriageItem) {
    run(async () => {
      await triage.close(repo, item.issue.number, item.issue.is_pull_request, comment);
      notice = t("triage.closed", { number: String(item.issue.number) });
      closing = null;
      await load();
    });
  }

  run(load);
</script>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if report}
  <div class="toolbar">
    <span class="muted">{report.repo} · {report.account}</span>
    <span class="spacer"></span>
    <label class="inline"><span>{t("branches.staleFrom")}</span>
      <input type="number" min="7" max="3650" bind:value={staleDays} class="ui-input days" aria-label={t("triage.daysLabel")} /> <span>{t("branches.days")}</span>
    </label>
    <button class="secondary" onclick={() => run(load)} disabled={busy}>{t("triage.reload")}</button>
  </div>

  <div class="chips" role="tablist">
    {#each shownFilters as name (name)}
      <button role="tab" aria-selected={filter === name} class={{ active: filter === name }} onclick={() => (filter = name)}>
        {t(`triage.filter.${name}`)} <span class="count">{counts[name]}</span>
      </button>
    {/each}
    <span class="spacer"></span>
    {#if withSuggestions.length}
      <button class="primary" onclick={() => applyLabels(withSuggestions)} disabled={busy}>
        {t("triage.applyAll", { n: withSuggestions.length })}
      </button>
    {/if}
  </div>

  {#if report.labels === false}
    <p class="muted hint">{t("triage.noLabels")}</p>
  {/if}

  {#if report.truncated}
    <p class="muted hint">{t("triage.truncated", { n: items.length })}</p>
  {/if}

  {#if visible.length === 0}
    <section class="card empty">
      <p><strong>{t("triage.nothing")}</strong></p>
      <p class="muted">{t("triage.nothingText")}</p>
    </section>
  {:else}
    <ul class="items card">
      {#each visible as item (keyOf(item))}
        <li>
          <div class="main">
            <div class="title">
              <span class="ui-badge {item.issue.is_pull_request ? 'ui-neutral' : 'ui-ok'}">{item.issue.is_pull_request ? (item.issue.draft ? t("triage.prDraft") : "PR") : (item.issue.html_url.includes("/_workitems/") ? "Work Item" : "Issue")}</span>
              <span class="num">#{item.issue.number}</span>
              <span class="text">{item.issue.title}</span>
            </div>
            <div class="meta">
              {item.issue.author} · {item.idle_days === 0 ? t("triage.changedToday") : item.idle_days === 1 ? t("triage.changedYesterday") : t("triage.unchangedFor", { n: item.idle_days })}{item.issue.comments ? ` · ${t("triage.comments", { count: item.issue.comments })}` : ""}
              {#each item.issue.labels as label (label)}<span class="label">{label}</span>{/each}
              {#if item.stale}<span class="ui-badge ui-warn">{t("triage.stale")}</span>{/if}
            </div>
            {#if closing === keyOf(item)}
              <div class="close-box">
                <textarea bind:value={comment} aria-label={t("triage.commentLabel")}></textarea>
                <div class="row-end">
                  <button class="secondary" onclick={() => (closing = null)} disabled={busy}>{t("common.cancel")}</button>
                  <button class="ui-btn danger" onclick={() => close(item)} disabled={busy}>{t("triage.commentClose")}</button>
                </div>
              </div>
            {/if}
          </div>
          <div class="side">
            {#if !item.issue.is_pull_request && onBuildIssue}
              <button class="primary" onclick={() => onBuildIssue(item)} disabled={busy}>{t("triage.buildFeature")}</button>
            {/if}
            {#if item.suggested_labels.length}
              <button class="secondary" onclick={() => applyLabels([item])} disabled={busy} title={t("triage.suggested")}>
                + {item.suggested_labels.join(", ")}
              </button>
            {/if}
            {#if item.stale && closing !== keyOf(item)}
              <button class="secondary" onclick={() => startClose(item)} disabled={busy}>{t("triage.close")}</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
{:else if !error}
  <p class="muted">{t("triage.loading")}</p>
{/if}

<style>
  .hint { margin: 0 0 12px; font-size: 13px; }
  .spacer { flex: 1; }
  .inline { display: flex; align-items: center; gap: 6px; }
  .inline span { color: var(--text-muted); }
  .days { width: 72px; padding: 6px 8px; }
  .chips { display: flex; gap: 6px; align-items: center; margin-bottom: 12px; }
  .chips > button[role="tab"] { all: unset; cursor: pointer; padding: 5px 12px; border-radius: 999px; border: 1px solid #e4e4e7; font-size: 13px; }
  .chips > button.active { background: #18181b; color: #fff; border-color: #18181b; }
  .chips .count { opacity: 0.6; margin-left: 4px; }
  ul.items { list-style: none; margin: 0; padding: 0; }
  ul.items li { display: flex; gap: 16px; padding: 14px 18px; border-bottom: 1px solid #f4f4f5; }
  ul.items li:last-child { border-bottom: 0; }
  .main { flex: 1; min-width: 0; }
  .title { display: flex; align-items: center; gap: 8px; }
  .num { color: var(--text-muted); font-variant-numeric: tabular-nums; }
  .text { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { color: var(--text-muted); font-size: 12.5px; margin-top: 4px; display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
  .label { border: 1px solid #e4e4e7; border-radius: 999px; padding: 0 8px; font-size: 11.5px; color: #3f3f46; }
  .side { display: flex; gap: 8px; align-items: flex-start; }
  .side button { white-space: nowrap; }
  .close-box { margin-top: 10px; }
  .row-end { display: flex; justify-content: flex-end; gap: 8px; margin-top: 8px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .chips > button[role="tab"], :global(:root:not([data-theme="light"])) .label { border-color: #27272a; color: inherit; }
    :global(:root:not([data-theme="light"])) .chips > button.active { background: #fafafa; color: #09090b; }
    :global(:root:not([data-theme="light"])) ul.items li { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .chips > button[role="tab"], :global(:root[data-theme="dark"]) .label { border-color: #27272a; color: inherit; }
  :global(:root[data-theme="dark"]) .chips > button.active { background: #fafafa; color: #09090b; }
  :global(:root[data-theme="dark"]) ul.items li { border-color: #27272a; }
</style>
