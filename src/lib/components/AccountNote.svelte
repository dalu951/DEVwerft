<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Hinweis, wo etwas von selbst startet: Der Agent darf das mit seiner Anmeldung nicht (ADR-0081).
  import type { HarnessKind } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import { agentName, barredText, logins, type Alone } from "#lib/logins";

  let { harness, project }: { harness: HarnessKind | null; project: string } = $props();

  let found = $state<Alone | null>(null);

  $effect(() => {
    let stale = false;
    found = null;
    if (!harness || !project.trim()) return;
    logins
      .alone(harness, project.trim())
      .then((value) => {
        if (!stale) found = value;
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  });
</script>

{#if harness && found?.barred}
  <div class="notice warn" role="status"><Pointed text={barredText(harness, found.barred)} /></div>
{:else if harness && found?.instead}
  <p class="note ui-muted" role="status">{t("logins.note.instead", { agent: agentName(harness), model: found.instead })}</p>
{/if}

<style>
  .notice { margin: 0; }
  .note { margin: 0; font-size: 12px; line-height: 1.5; }
</style>
