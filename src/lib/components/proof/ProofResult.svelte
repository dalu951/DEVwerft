<script lang="ts">
  // Was die Probe mit eingebauten Fehlern ergab (ADR-0083).
  import { t } from "#lib/i18n/index.svelte";
  import { outcomeText, rangesText, survivors, type ProofState } from "#lib/proof.svelte";

  let { state, onOpen }: { state: ProofState; /** Öffnet eine Stelle im Editor. */ onOpen?: (path: string, line: number) => void } = $props();

  const result = $derived(state.outcome ? outcomeText(state) : null);
  const missed = $derived(survivors(state));
  const coverage = $derived(state.coverage);
</script>

{#snippet place(path: string, line: number, label: string)}
  {#if onOpen}<button class="place" onclick={() => onOpen(path, line)}>{label}</button>{:else}<span class="place">{label}</span>{/if}
{/snippet}

<div class="proof">
  {#if result}<p class="outcome {result.tone}" role="status">{result.text}</p>{/if}
  {#if state.outcome?.outcome === "unusable" && state.outcome.output}
    <details><summary>{t("proof.output")}</summary><pre>{state.outcome.output}</pre></details>
  {/if}
  {#if missed.length}
    <h4>{t("proof.faults")}</h4>
    <ul>
      {#each missed as fault, i (i)}
        <li>
          {@render place(fault.path, fault.line, t("proof.line", { path: fault.path, line: fault.line }))}
          <div class="swap"><code class="new">{fault.after}</code><span>{t("proof.instead")}</span><code>{fault.before}</code></div>
        </li>
      {/each}
    </ul>
    <p class="hint">{t("proof.harmless")}</p>
  {/if}
  {#if coverage && coverage.lines}
    <p>{t("proof.coverage", { covered: coverage.covered, lines: coverage.lines })}</p>
    {#if coverage.gaps.length}
      <h4>{t("proof.gaps")}</h4>
      <ul>
        {#each coverage.gaps as gap (gap.path)}
          <li>{@render place(gap.path, gap.ranges[0]?.[0] ?? 1, t("proof.lines", { path: gap.path, lines: rangesText(gap) }))}</li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

<style>
  .proof { display: flex; flex-direction: column; gap: 8px; font-size: 13px; }
  p, h4 { margin: 0; }
  h4 { font-size: 13px; }
  .outcome { padding: 8px 12px; border-radius: 8px; background: var(--neutral-bg); color: var(--neutral-fg); font-weight: 500; }
  .outcome.ok { background: var(--ok-bg); color: var(--ok-fg); }
  .outcome.warn { background: var(--warn-bg); color: var(--warn-fg); }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; max-height: 360px; overflow: auto; }
  .place { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; overflow-wrap: anywhere; }
  button.place { all: unset; cursor: pointer; color: var(--accent); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; overflow-wrap: anywhere; }
  button.place:hover { text-decoration: underline; }
  button.place:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .swap { display: flex; flex-wrap: wrap; gap: 4px 8px; align-items: baseline; margin-top: 2px; }
  code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; padding: 1px 6px; border-radius: 4px; background: var(--neutral-bg); overflow-wrap: anywhere; }
  .new { background: var(--diff-del-bg); }
  .hint, .swap span { color: var(--text-muted); font-size: 12px; }
  summary { cursor: pointer; }
  pre { max-height: 220px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 12px; margin: 6px 0 0; }
</style>
