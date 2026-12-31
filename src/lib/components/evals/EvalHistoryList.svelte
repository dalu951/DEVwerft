<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { formatDate, percent, type ReportInfo } from "#lib/evals";

  let {
    history,
    activeId,
    running,
    onOpen,
    onRemove,
  }: {
    history: ReportInfo[];
    activeId: string | null;
    running: boolean;
    onOpen: (id: string) => void;
    onRemove: (id: string) => void;
  } = $props();
</script>

<h3 class="history-title">{t("evals.history")}</h3>
<section class="card">
  <ul class="history">
    {#each history as h (h.id)}
      <li class={{ active: activeId === h.id }}>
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
        <div class="row actions">
          <button class="secondary" onclick={() => onOpen(h.id)} disabled={running}>{t("evals.open")}</button>
          <button class="secondary" onclick={() => onRemove(h.id)} disabled={running}>{t("evals.remove")}</button>
        </div>
      </li>
    {/each}
  </ul>
</section>

<style>
  h3 { margin: 0; font-size: 15px; }
  .history-title { margin-top: 20px; margin-bottom: 8px; }
  .history { list-style: none; margin: 0; padding: 0; display: grid; }
  .history li { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 10px 0; border-bottom: 1px solid var(--border-subtle); }
  .history li:last-child { border-bottom: 0; }
  .history li.active .when { text-decoration: underline; }
  .pair { margin-right: 14px; }
  .actions { gap: 6px; }
  .small { font-size: 12px; }
</style>
