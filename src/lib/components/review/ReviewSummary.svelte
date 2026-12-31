<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";

  let {
    acceptedCount,
    openCount,
    notesCount,
    busy,
    onAcceptAll,
    onSendToAgent,
    onCommit,
  }: {
    acceptedCount: number;
    openCount: number;
    notesCount: number;
    busy: boolean;
    onAcceptAll: () => void;
    onSendToAgent: () => void;
    onCommit: () => void;
  } = $props();

  const total = $derived(openCount + acceptedCount);
</script>

<section class="summary card">
  <div class="progress">
    <div class="numbers">
      <strong>{t("hunks.progress", { done: acceptedCount, total })}</strong>
      <span class="muted">{t("hunks.progressLabel")}</span>
    </div>
    <div class="bar" aria-hidden="true"><span style="width: {total ? (acceptedCount / total) * 100 : 0}%"></span></div>
  </div>
  <div class="actions">
    {#if openCount > 1}
      <button class="secondary" onclick={onAcceptAll} disabled={busy}>{t("hunks.acceptAll")}</button>
    {/if}
    {#if notesCount}
      <button class="primary" onclick={onSendToAgent} disabled={busy}>
        {t("hunks.sendToAgent", { count: notesCount })}
      </button>
    {:else if acceptedCount && !openCount}
      <button class="primary" onclick={onCommit}>{t("hunks.toCommit")}</button>
    {/if}
  </div>
</section>

<style>
  .summary { display: flex; align-items: center; justify-content: space-between; gap: 24px; padding: 16px 20px; margin-bottom: 16px; position: sticky; top: 0; z-index: 5; }
  .progress { flex: 1; max-width: 420px; }
  .numbers { display: flex; gap: 6px; align-items: baseline; margin-bottom: 8px; }
  .bar { height: 6px; border-radius: 999px; background: var(--neutral-bg); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--lane-2); border-radius: 999px; transition: width .2s; }
  .actions { display: flex; gap: 8px; }
</style>
