<script lang="ts">
  // Hilfe vor dem leeren Feld (ADR-0135). Eigene Worte überschreibt sie nie:
  // Sobald etwas anderes im Feld steht, ist sie weg.
  import { examplesOf, GROUPS } from "#lib/examples";
  import { t } from "#lib/i18n/index.svelte";

  let { idea = $bindable(), disabled = false }: { idea: string; disabled?: boolean } = $props();

  const uid = $props.id();
  const groups = $derived(GROUPS.map((id) => ({ id, examples: examplesOf(id) })));
  const shown = $derived(idea.trim() === "" || groups.some((g) => g.examples.some((e) => e.text === idea)));
</script>

{#if shown}
  <section aria-labelledby={uid}>
    <p id={uid}><strong>{t("examples.title")}</strong> <span class="ui-muted">{t("examples.hint")}</span></p>
    {#each groups as group (group.id)}
      <div class="row" role="group" aria-labelledby="{uid}-{group.id}">
        <span id="{uid}-{group.id}" class="ui-muted">{t(`examples.group.${group.id}`)}</span>
        <div class="ideas">
          {#each group.examples as example (example.id)}
            <button
              type="button"
              class="ui-btn"
              aria-pressed={idea === example.text}
              {disabled}
              onclick={() => (idea = idea === example.text ? "" : example.text)}
            >{example.name}</button>
          {/each}
        </div>
      </div>
    {/each}
  </section>
{/if}

<style>
  section { display: grid; gap: 10px; font-size: 13px; }
  p { margin: 0; line-height: 1.5; }
  .row { display: grid; grid-template-columns: 110px 1fr; gap: 10px; align-items: baseline; }
  .ideas { display: flex; flex-wrap: wrap; gap: 8px; }
  button[aria-pressed="true"] { border-color: var(--accent); background: var(--accent-soft); }
  @media (max-width: 520px) { .row { grid-template-columns: 1fr; gap: 6px; } }
</style>
