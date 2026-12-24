<script lang="ts">
  import Dialog from "#lib/components/Dialog.svelte";
  import { consent } from "#lib/consent.svelte";
  import { t } from "#lib/i18n/index.svelte";

  // Fragt vor der ersten Nachricht, ob sie an einen KI-Anbieter gehen darf (ADR-0094).
  let { demo }: { demo: boolean } = $props();
</script>

<Dialog open={consent.asking} label={t("consent.title")} onClose={() => consent.answer(false)}>
  <div class="ask">
    <h2>{t("consent.title")}</h2>
    {#if demo}<p class="ui-badge ui-warn">{t("consent.demo")}</p>{/if}
    <p>{t("consent.what")}</p>
    <p>{t("consent.who")}</p>
    <p>{t("consent.tip")}</p>
    <p class="muted">{t("consent.undo")}</p>
    <button class="ui-btn primary" onclick={() => consent.answer(true)}>{t("consent.yes")}</button>
    <button class="ui-btn" onclick={() => consent.answer(false)}>{t("consent.no")}</button>
  </div>
</Dialog>

<style>
  .ask { display: grid; gap: 12px; font-size: 14.5px; line-height: 1.5; }
  h2 { margin: 0; font-size: 19px; }
  p { margin: 0; }
  .ui-badge { white-space: normal; border-radius: 8px; padding: 8px 10px; }
  .ui-btn { min-height: 44px; justify-content: center; }
</style>
