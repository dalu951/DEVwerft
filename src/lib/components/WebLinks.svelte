<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Links nach draußen öffnen sich im Browser. Klappt das nicht, steht hier die Adresse.
  import { t } from "#lib/i18n/index.svelte";
  import { clickedLink, openLink } from "#lib/webLinks";

  let error = $state<string | null>(null);

  async function follow(event: MouseEvent) {
    const url = clickedLink(event);
    if (!url) return;
    event.preventDefault();
    error = null;
    try {
      await openLink(url);
    } catch (err) {
      error = String(err);
    }
  }
</script>

<svelte:window onclick={follow} />

{#if error}
  <div class="notice error" role="alert">
    <Pointed text={error} />
    <button class="ui-btn" onclick={() => (error = null)}>{t("common.close")}</button>
  </div>
{/if}
