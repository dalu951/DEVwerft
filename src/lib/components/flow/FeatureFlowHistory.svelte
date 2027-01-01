<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import type { FlowSummary } from "#lib/flow";
  import { spentLine, statusClass, statusLabel, when } from "#lib/history";

  // Liste der letzten Feature-Abläufe mit Aktionen zum Öffnen, Fortsetzen, Wiederholen und Löschen.
  let {
    flows,
    harnesses,
    confirmDelete,
    onHistory,
    onOpen,
    onResume,
    onRetry,
    onRemove,
  }: {
    flows: FlowSummary[];
    harnesses: HarnessInfo[] | null;
    confirmDelete: string | null;
    onHistory?: () => void;
    onOpen: (summary: FlowSummary) => void;
    onResume: (summary: FlowSummary) => void;
    onRetry: (summary: FlowSummary) => void;
    onRemove: (id: string) => void;
  } = $props();

  function agentLabel(kind: HarnessKind): string {
    return harnesses?.find((h) => h.kind === kind)?.label ?? kind;
  }

  function metaLine(flow: FlowSummary): string {
    const spent = spentLine(flow.cost_usd, flow.tokens);
    const tail = flow.result?.pr_url
      ? " · Pull Request"
      : flow.result?.branch
        ? ` · ${flow.result.branch}`
        : "";
    return `${when(flow.started_at)} · ${agentLabel(flow.harness)}${flow.model ? ` · ${flow.model}` : ""}${spent ? ` · ${spent}` : ""}${tail}`;
  }
</script>

<section class="history" aria-label={t("flow.recent")}>
  <div class="history-head">
    <h2>{t("flow.recent")}</h2>
    {#if onHistory}<button class="ui-btn small" onclick={onHistory}>{t("archive.all")}</button>{/if}
  </div>
  <ul>
    {#each flows as f (f.id)}
      <li>
        <button class="open" onclick={() => onOpen(f)}>
          <span class="row-head">
            {#if f.issue}<span class="ui-badge ui-neutral">#{f.issue.number}</span>{/if}
            <strong>{f.title}</strong>
            <span class="ui-badge {statusClass[f.status]}">{statusLabel[f.status]}</span>
          </span>
          <span class="ui-muted meta">{metaLine(f)}</span>
        </button>
        <div class="row-actions">
          {#if f.resume && f.status !== "running"}
            <button class="ui-btn small" onclick={() => onResume(f)}>{t("resume.now")}</button>
          {:else if f.status === "failed" || f.status === "interrupted"}
            <button class="ui-btn small" onclick={() => onRetry(f)}>{t("flow.retry")}</button>
          {/if}
          {#if f.status !== "running"}
            <button
              class={["ui-btn small", confirmDelete === f.id && "danger"]}
              onclick={() => onRemove(f.id)}
            >
              {confirmDelete === f.id ? t("flow.confirmRemove") : t("flow.remove")}
            </button>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
</section>

<style>
  h2 { font-size: 15px; margin: 0 0 6px; }
  .ui-btn.small { padding: 2px 8px; font-size: 12px; }
  .history { margin-top: 22px; }
  .history-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .history ul { list-style: none; padding: 0; margin: 8px 0 0; display: flex; flex-direction: column; gap: 6px; }
  .history li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  .open { all: unset; cursor: pointer; flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .open:focus-visible { outline: 2px solid var(--text); outline-offset: 4px; border-radius: 6px; }
  .row-head { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .row-head strong { font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row-actions { display: flex; gap: 6px; flex: none; }
</style>
