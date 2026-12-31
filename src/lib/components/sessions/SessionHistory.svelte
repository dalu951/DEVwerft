<script lang="ts">
  import type { HarnessKind } from "#lib/harness";
  import { spentLine, statusClass, statusLabel, when, type SessionSummary, type UsageTotals } from "#lib/history";
  import { t } from "#lib/i18n/index.svelte";

  // Liste bisheriger freier Sitzungen mit Monatsverbrauch und zweistufigem Löschen.
  let {
    history,
    monthUsage,
    agentLabel,
    onOpen,
    onRemove,
    onHistory,
  }: {
    history: SessionSummary[];
    monthUsage: UsageTotals | null;
    agentLabel: (kind: HarnessKind) => string;
    onOpen: (item: SessionSummary) => void;
    onRemove: (id: string) => void;
    onHistory?: () => void;
  } = $props();

  let confirmDelete = $state<string | null>(null);

  const monthLine = $derived.by(() => {
    if (!monthUsage) return "";
    const u = monthUsage;
    const runs = t("history.runs", { count: u.runs });
    const rest = spentLine(u.priced_runs ? u.cost_usd : null, { input: u.input_tokens, output: u.output_tokens });
    return rest ? `${runs} · ${rest}` : runs;
  });

  function requestRemove(id: string) {
    if (confirmDelete !== id) {
      confirmDelete = id;
      return;
    }
    confirmDelete = null;
    onRemove(id);
  }
</script>

<section class="history" aria-labelledby="h-history">
  <div class="history-head">
    <h2 id="h-history">{t("history.title")}</h2>
    {#if monthUsage && monthUsage.runs > 0}
      <span class="ui-muted small">
        {t("history.month", { line: monthLine })}
      </span>
    {/if}
    {#if onHistory}<button class="ui-btn small-btn" onclick={onHistory}>{t("archive.all")}</button>{/if}
  </div>
  {#if history.length === 0}
    <p class="ui-muted small empty-history">
      {t("history.empty")}
    </p>
  {:else}
    <ul class="history-list">
      {#each history as item (item.id)}
        <li>
          <button class="history-open" onclick={() => onOpen(item)}>
            <span class="history-title">{item.title || t("history.untitled")}</span>
            <span class="history-sub ui-muted">
              {[
                when(item.updated_at),
                agentLabel(item.harness),
                item.model,
                item.turns > 1 ? t("history.turns", { n: item.turns }) : null,
                spentLine(item.cost_usd, item.tokens),
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </button>
          {#if item.status !== "done"}
            <span class="ui-badge {statusClass[item.status]}">{statusLabel[item.status]}</span>
          {/if}
          {#if item.status !== "running"}
            <button
              class={["ui-btn small-btn", confirmDelete === item.id && "confirm"]}
              onclick={() => requestRemove(item.id)}
              onblur={() => confirmDelete === item.id && (confirmDelete = null)}
              aria-label={t("history.remove", { title: item.title })}
            >
              {confirmDelete === item.id ? t("history.confirm") : t("common.remove")}
            </button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  h2 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .small { font-size: 12px; }
  .history { margin-top: 28px; }
  .history-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; margin-bottom: 8px; }
  .empty-history { padding: 14px 0; }
  .history-list { list-style: none; margin: 0; padding: 0; border: 1px solid var(--border); border-radius: 12px; overflow: hidden; }
  .history-list li { display: flex; align-items: center; gap: 10px; padding: 0 12px 0 0; border-top: 1px solid var(--border-subtle); }
  .history-list li:first-child { border-top: none; }
  .history-open { all: unset; flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; padding: 11px 16px; cursor: pointer; }
  .history-open:hover .history-title { text-decoration: underline; }
  .history-open:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .history-title { font-size: 14px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .history-sub { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .small-btn { font-size: 12px; padding: 4px 8px; white-space: nowrap; border-color: transparent; background: transparent; color: var(--text-muted); }
  .small-btn:hover { color: inherit; }
  .small-btn.confirm { color: var(--err-fg); }
</style>
