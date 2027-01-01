<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Eine Auswahlfrage mit einem ? daneben: Es erklärt sie ausführlich und ohne
  // Fachwörter (ADR-0107).
  import type { Snippet } from "svelte";
  import { explanations, type Asker, type Choice } from "#lib/explain.svelte";
  import { t } from "#lib/i18n/index.svelte";

  let {
    choice,
    by,
    nr = 0,
    large = false,
    children,
  }: {
    choice: Choice;
    /** Ohne ihn, etwa bei einem älteren Rechner, steht nur die Frage da. */
    by: Asker | null;
    /** Die wievielte Frage der Karte. */
    nr?: number;
    /** Größere Fläche zum Tippen am Handy. */
    large?: boolean;
    /** Die Frage selbst. */
    children: Snippet;
  } = $props();

  const id = $props.id();
  let open = $state(false);
  const entry = $derived(by && explanations.get(choice, by));

  function load() {
    if (by) explanations.ask(choice, by, nr);
  }

  function toggle() {
    open = !open;
    if (open) load();
  }
</script>

<div class="head">
  <div class="question">{@render children()}</div>
  {#if by && choice.options.length > 0}
    <button
      type="button"
      class={["toggle", { large }]}
      title={t(open ? "explain.close" : "explain.open")}
      aria-expanded={open}
      aria-controls={id}
      aria-label={t(open ? "explain.closeLabel" : "explain.openLabel", { question: choice.question })}
      onclick={toggle}
    >
      <span class="mark" aria-hidden="true">?</span>
    </button>
  {/if}
</div>
{#if by}
  <div {id} class="panel" hidden={!open} aria-live="polite">
    {#if entry?.state === "done"}
      {const e = $derived(entry.explanation)}
      <p>{e.about}</p>
      <ul>
        {#each choice.options as option, i (i)}
          {const o = $derived(e.options[i])}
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
      <p class="err"><Pointed text={entry.error} /></p>
      <button type="button" class="ui-btn" onclick={load}>{t("explain.retry")}</button>
    {:else}
      <p class="wait"><span class="spin" aria-hidden="true"></span>{t("explain.busy")}</p>
    {/if}
  </div>
{/if}

<style>
  .head { display: flex; align-items: flex-start; gap: 4px; }
  .question { min-width: 0; overflow-wrap: anywhere; }
  .toggle { flex: none; display: grid; place-items: center; --size: 28px; width: var(--size); height: var(--size); font: inherit; /* Mittig zur ersten Zeile der Frage. */ margin: calc((1lh - var(--size)) / 2) 0; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--accent); cursor: pointer; }
  .toggle.large { --size: 44px; }
  .toggle:focus-visible { outline: 2px solid var(--accent); outline-offset: 0; }
  .mark { display: grid; place-items: center; width: 20px; height: 20px; box-sizing: border-box; border: 1.5px solid currentColor; border-radius: 50%; font-size: 12px; font-weight: 700; line-height: 1; }
  .large .mark { width: 24px; height: 24px; font-size: 14px; }
  .toggle:hover .mark, .toggle[aria-expanded="true"] .mark { background: var(--accent); border-color: var(--accent); color: var(--surface); }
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
