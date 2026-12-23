<script lang="ts">
  // Kleiner Hinweis, ob Agenten in diesem Projekt abgeschottet laufen.
  import { t } from "#lib/i18n/index.svelte";
  import { protection, sandboxApi, type SandboxStatus } from "#lib/sandbox";

  let { project }: { project: string } = $props();
  let status = $state<SandboxStatus | null>(null);
  const info = $derived(status ? protection(status) : null);

  $effect(() => {
    let stale = false;
    status = null;
    sandboxApi
      .status(project)
      .then((s) => {
        if (!stale) status = s;
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  });
</script>

{#if info}
  <a class="ui-badge {info.tone}" href="#Einrichtung" title={t(info.text)} aria-label="{t(info.label)}: {t('sandbox.open')}"
    >{t(info.label)}</a
  >
{/if}

<style>
  a { text-decoration: none; }
  a:hover { text-decoration: underline; }
</style>
