<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { blockText, budgetQuestion } from "#lib/budget.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { t } from "#lib/i18n/index.svelte";

  // Fragt nach, bevor ein von Hand gestarteter Agent über das Budget geht (ADR-0049).
  const block = $derived(budgetQuestion.block);
</script>

<Dialog open={block !== null} label={t("budget.ask")} onClose={() => budgetQuestion.answer(false)}>
  <h2>{t("budget.ask")}</h2>
  {#if block}<p>{blockText(block)}</p>{/if}
  <p class="ui-muted"><Pointed text={t("budget.askHint")} /></p>
  <div class="actions">
    <button class="ui-btn primary" onclick={() => budgetQuestion.answer(false)}>{t("budget.no")}</button>
    <button class="ui-btn" onclick={() => budgetQuestion.answer(true)}>{t("budget.yes")}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 16px; margin: 0 0 8px; }
  p { margin: 0 0 8px; line-height: 1.55; }
  .actions { display: flex; gap: 10px; flex-wrap: wrap; margin-top: 14px; }
</style>
