<script lang="ts">
  // Neben einer Auswahlfrage: dieselbe Frage ausführlich und ohne Fachwörter (ADR-0107).
  import { explanations, type Asker, type Choice } from "#lib/explain.svelte";
  import { t } from "#lib/i18n/index.svelte";

  let { choice, by }: { choice: Choice; by: Asker } = $props();

  const id = $props.id();
  let open = $state(false);
  const entry = $derived(explanations.get(choice, by));

  function toggle() {
    open = !open;
    if (open) explanations.ask(choice, by);
  }
</script>

<div class="explain">
  <button
    type="button"
    class="toggle"
    aria-expanded={open}
    aria-controls={id}
    aria-label={t(open ? "explain.closeLabel" : "explain.openLabel", { question: choice.question })}
    onclick={toggle}
  >
    <span class="mark" aria-hidden="true">?</span>{t(open ? "explain.close" : "explain.open")}
  </button>
  <div {id} class="panel" hidden={!open} aria-live="polite">
    {#if entry?.state === "done"}
      {@const e = entry.explanation}
      <p>{e.about}</p>
      <ul>
        {#each choice.options as option, i (i)}
          {@const o = e.options[i]}
          <li>
            <strong>{option.label}</strong>
            <p>{o.meaning}</p>
            {#if o.good}<p class="side"><span>{t("explain.good")}:</span> {o.good}</p>{/if}
            {#if o.mind}<p class="side"><span>{t("explain.mind")}:</span> {o.mind}</p>{/if}
          </li>
        {/each}
      </ul>
      {#if e.advice}<p><strong>{t("explain.unsure")}:</strong> {e.advice}</p>{/if}
      <p class="note">{t("explain.note")}</p>
    {:else if entry?.state === "failed"}
      <p class="err">{entry.error}</p>
      <button type="button" class="ui-btn" onclick={() => explanations.ask(choice, by)}>{t("explain.retry")}</button>
    {:else}
      <p class="wait"><span class="spin" aria-hidden="true"></span>{t("explain.busy")}</p>
    {/if}
  </div>
</div>

<style>
  .explain { display: grid; gap: 8px; justify-items: start; margin-top: 8px; }
  .toggle { display: inline-flex; align-items: center; gap: 7px; border: 0; background: transparent; color: var(--accent); font: inherit; font-size: 13px; padding: 4px 6px 4px 0; border-radius: 6px; cursor: pointer; }
  .toggle:hover { text-decoration: underline; }
  .toggle:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .mark { display: grid; place-items: center; width: 18px; height: 18px; box-sizing: border-box; border: 1.5px solid currentColor; border-radius: 50%; font-size: 11px; font-weight: 700; }
  .panel { box-sizing: border-box; width: 100%; padding: 14px 16px; border-radius: 10px; border: 1px solid var(--border); background: var(--surface); color: var(--text); font-size: 14px; font-weight: 400; line-height: 1.6; overflow-wrap: anywhere; }
  .panel:not([hidden]) { display: grid; gap: 12px; justify-items: start; }
  p { margin: 0; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 12px; width: 100%; }
  li { padding-left: 12px; border-left: 3px solid var(--border); }
  .side { margin-top: 4px; }
  .side span { font-weight: 600; }
  .note { font-size: 12.5px; color: var(--text-muted); }
  .err { color: var(--err-fg); }
  .wait { display: flex; align-items: center; gap: 10px; color: var(--text-muted); }
  .spin { flex: none; width: 16px; height: 16px; box-sizing: border-box; border-radius: 50%; border: 2px solid var(--border); border-top-color: var(--text); animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
</style>
