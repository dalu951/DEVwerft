<script lang="ts">
  import { triage, type TriageItem, type TriageReport } from "$lib/care";

  let { repo }: { repo: string } = $props();

  const filters = ["Alle", "Ohne Label", "Liegt still", "Pull Requests"] as const;
  let filter = $state<(typeof filters)[number]>("Alle");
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
  const shownFilters = $derived(filters.filter((f) => f !== "Ohne Label" || report?.labels !== false));
  const counts = $derived({
    Alle: items.length,
    "Ohne Label": items.filter((i) => i.issue.labels.length === 0).length,
    "Liegt still": items.filter((i) => i.stale).length,
    "Pull Requests": items.filter((i) => i.issue.is_pull_request).length,
  });
  const visible = $derived(
    items.filter((i) =>
      filter === "Ohne Label" ? i.issue.labels.length === 0
      : filter === "Liegt still" ? i.stale
      : filter === "Pull Requests" ? i.issue.is_pull_request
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
      notice = `Labels für ${list.length} ${list.length === 1 ? "Eintrag" : "Einträge"} gesetzt.`;
      await load();
    });
  }

  function startClose(item: TriageItem) {
    closing = keyOf(item);
    comment = `Hier hat sich seit ${item.idle_days} Tagen nichts getan, daher schließe ich das vorerst. Wenn es noch aktuell ist, gern wieder öffnen.`;
  }

  function close(item: TriageItem) {
    run(async () => {
      await triage.close(repo, item.issue.number, item.issue.is_pull_request, comment);
      notice = `#${item.issue.number} geschlossen.`;
      closing = null;
      await load();
    });
  }

  run(load);
</script>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if report}
  <div class="toolbar">
    <span class="muted">{report.repo} · {report.account}</span>
    <span class="spacer"></span>
    <label class="inline"><span>liegt still ab</span>
      <input type="number" min="7" max="3650" bind:value={staleDays} class="ui-input days" aria-label="Tage ohne Änderung" /> <span>Tagen</span>
    </label>
    <button class="secondary" onclick={() => run(load)} disabled={busy}>Neu laden</button>
  </div>

  <div class="chips" role="tablist">
    {#each shownFilters as name}
      <button role="tab" aria-selected={filter === name} class:active={filter === name} onclick={() => (filter = name)}>
        {name} <span class="count">{counts[name]}</span>
      </button>
    {/each}
    <span class="spacer"></span>
    {#if withSuggestions.length}
      <button class="primary" onclick={() => applyLabels(withSuggestions)} disabled={busy}>
        {withSuggestions.length} Label-Vorschläge übernehmen
      </button>
    {/if}
  </div>

  {#if report.labels === false}
    <p class="muted hint">Dieser Dienst kennt keine Labels und keine eigenen Issues. Hier geht es um liegen gebliebene Pull Requests.</p>
  {/if}

  {#if visible.length === 0}
    <section class="card empty">
      <p><strong>Nichts zu tun</strong></p>
      <p class="muted">In dieser Ansicht gibt es keine offenen Einträge.</p>
    </section>
  {:else}
    <ul class="items card">
      {#each visible as item (keyOf(item))}
        <li>
          <div class="main">
            <div class="title">
              <span class="ui-badge {item.issue.is_pull_request ? 'ui-neutral' : 'ui-ok'}">{item.issue.is_pull_request ? (item.issue.draft ? "PR-Entwurf" : "PR") : (item.issue.html_url.includes("/_workitems/") ? "Work Item" : "Issue")}</span>
              <span class="num">#{item.issue.number}</span>
              <span class="text">{item.issue.title}</span>
            </div>
            <div class="meta">
              {item.issue.author} · {item.idle_days === 0 ? "heute geändert" : item.idle_days === 1 ? "gestern geändert" : `seit ${item.idle_days} Tagen unverändert`}{item.issue.comments ? ` · ${item.issue.comments} ${item.issue.comments === 1 ? "Kommentar" : "Kommentare"}` : ""}
              {#each item.issue.labels as label}<span class="label">{label}</span>{/each}
              {#if item.stale}<span class="ui-badge ui-warn">liegt still</span>{/if}
            </div>
            {#if closing === keyOf(item)}
              <div class="close-box">
                <textarea bind:value={comment} aria-label="Abschlusskommentar"></textarea>
                <div class="row-end">
                  <button class="secondary" onclick={() => (closing = null)} disabled={busy}>Abbrechen</button>
                  <button class="ui-btn danger" onclick={() => close(item)} disabled={busy}>Kommentieren und schließen</button>
                </div>
              </div>
            {/if}
          </div>
          <div class="side">
            {#if item.suggested_labels.length}
              <button class="secondary" onclick={() => applyLabels([item])} disabled={busy} title="Vorgeschlagene Labels setzen">
                + {item.suggested_labels.join(", ")}
              </button>
            {/if}
            {#if item.stale && closing !== keyOf(item)}
              <button class="secondary" onclick={() => startClose(item)} disabled={busy}>Schließen …</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
{:else if !error}
  <p class="muted">Lade offene Issues und Pull Requests …</p>
{/if}

<style>
  .hint { margin: 0 0 12px; font-size: 13px; }
  .spacer { flex: 1; }
  .inline { display: flex; align-items: center; gap: 6px; }
  .inline span { color: #71717a; }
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
  .num { color: #71717a; font-variant-numeric: tabular-nums; }
  .text { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { color: #71717a; font-size: 12.5px; margin-top: 4px; display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }
  .label { border: 1px solid #e4e4e7; border-radius: 999px; padding: 0 8px; font-size: 11.5px; color: #3f3f46; }
  .side { display: flex; gap: 8px; align-items: flex-start; }
  .side button { white-space: nowrap; }
  .close-box { margin-top: 10px; }
  .row-end { display: flex; justify-content: flex-end; gap: 8px; margin-top: 8px; }
  @media (prefers-color-scheme: dark) {
    .chips > button[role="tab"], .label { border-color: #27272a; color: inherit; }
    .chips > button.active { background: #fafafa; color: #09090b; }
    ul.items li { border-color: #27272a; }
  }
</style>
