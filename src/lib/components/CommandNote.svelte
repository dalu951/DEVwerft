<script lang="ts">
  // Hinweis vor dem Start: Hier führt der Agent trotz „Selbstständig“ keine Befehle aus.
  import { commandAccess, commandNote, type Autonomy, type CommandAccess, type HarnessKind } from "#lib/harness";

  let {
    harness,
    project,
    autonomy,
    asks = false,
  }: { harness: HarnessKind | null; project: string; autonomy: Autonomy; asks?: boolean } = $props();

  let access = $state<CommandAccess>("open");
  const note = $derived(autonomy === "autonomous" ? commandNote(access, asks) : null);

  $effect(() => {
    let stale = false;
    access = "open";
    if (!harness || !project.trim() || autonomy !== "autonomous") return;
    commandAccess(harness, project.trim())
      .then((value) => {
        if (!stale) access = value;
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  });
</script>

{#if note}<p class="note ui-muted" role="status">{note}</p>{/if}

<style>
  .note { flex-basis: 100%; grid-column: 1 / -1; margin: 0; font-size: 12px; line-height: 1.5; }
</style>
