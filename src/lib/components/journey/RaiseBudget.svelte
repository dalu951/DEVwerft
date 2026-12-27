<script lang="ts">
  // Das Budget dort anheben, wo es den Weg aufhält, statt dafür den Bereich zu wechseln.
  import Pointed from "#lib/components/Pointed.svelte";
  import { blockText, checkBudget, raiseLimit, suggestLimit, type BudgetBlock } from "#lib/budget.svelte";
  import { t } from "#lib/i18n/index.svelte";

  let { project, busy, onRaised }: { project: string; busy: boolean; onRaised: () => void } = $props();

  let block = $state<BudgetBlock | null>(null);
  let limit = $state<string | number | null>(null);
  let saving = $state(false);
  let error = $state<string | null>(null);

  function show(next: BudgetBlock | null) {
    block = next;
    limit = next && suggestLimit(next);
  }

  $effect(() => {
    checkBudget(project).then(show, (err) => (error = String(err)));
  });

  async function raise(event: SubmitEvent) {
    event.preventDefault();
    if (!block) return;
    saving = true;
    error = null;
    try {
      // Gilt daneben noch eine zweite Grenze, kommt sie gleich dran.
      show(await raiseLimit(block, project, limit));
      if (!block) onRaised();
    } catch (err) {
      error = String(err);
    } finally {
      saving = false;
    }
  }
</script>

{#if error}<p class="err" role="alert"><Pointed text={error} /></p>{/if}
{#if block}
  <p class="ui-muted">{blockText(block)}</p>
  <form onsubmit={raise}>
    <label>
      {t(block.unit === "usd" ? "budget.raiseUsd" : "budget.raiseTokens")}
      <input class="ui-input" type="number" min="0" step="any" bind:value={limit} disabled={busy || saving} />
    </label>
    <button class="ui-btn primary" disabled={busy || saving}>{t("budget.raise")}</button>
  </form>
{/if}

<style>
  p { margin: 0; line-height: 1.5; }
  .err { color: var(--err-fg); }
  form { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 10px; }
  label { display: flex; flex-direction: column; gap: 6px; font-weight: 500; }
</style>
