<script lang="ts">
  // Sagt, warum Prüfungen nicht liefen (ADR-0095).
  import { said } from "#lib/i18n/index.svelte";
  import { reasons, type CheckNote } from "#lib/checkReasons";

  let { checks }: { checks: CheckNote[] } = $props();
</script>

{#each reasons(checks) as why (why)}
  <p class="why">{said(why)}</p>
{/each}

<style>
  .why { margin: 6px 0 0; font-size: 12px; color: var(--text-muted); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
