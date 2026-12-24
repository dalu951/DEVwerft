<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { blockText, checkBudget } from "#lib/budget.svelte";
  import { t } from "#lib/i18n/index.svelte";

  // Sagt, warum im Hintergrund gerade nichts startet (ADR-0049).
  let { project }: { project: string } = $props();

  let text = $state<string | null>(null);

  $effect(() => {
    const path = project;
    let current = true;
    const look = () =>
      checkBudget(path)
        .then((block) => (block ? blockText(block) : null))
        // Unlesbare Zahlen halten die Agenten ebenfalls an.
        .catch((err) => String(err))
        .then((next) => {
          if (current) text = next;
        });
    look();
    const timer = setInterval(look, 30_000);
    return () => {
      current = false;
      clearInterval(timer);
    };
  });
</script>

{#if text}<div class="notice warn" role="status">{text} <Pointed text={t("budget.paused")} /></div>{/if}
