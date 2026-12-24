<script lang="ts">
  import { companion } from "#lib/companion";
  import { consent } from "#lib/consent.svelte";
  import { t } from "#lib/i18n/index.svelte";

  // Was mit den Daten geschieht, was von einer KI stammt und wie man es meldet (ADR-0094).
  let { onBack }: { onBack: () => void } = $props();

  const android = /Android/.test(globalThis.navigator?.userAgent ?? "");
  let error = $state<string | null>(null);

  async function open(page: "privacy" | "report") {
    error = null;
    try {
      await companion.open(page);
    } catch (err) {
      error = String(err).replace(/^Error: /, "");
    }
  }
</script>

<section class="about">
  <button class="back" onclick={onBack}>{t("about.back")}</button>
  <h1>{t("about.open")}</h1>
  {#if error}<div class="notice error" role="alert">{error}</div>{/if}

  <h2>{t("about.dataTitle")}</h2>
  <p>{t("about.data")}</p>
  <p>{t("about.network")}</p>
  {#if android}<p>{t("about.scanner")}</p>{/if}

  <h2>{t("about.aiTitle")}</h2>
  <p>{t("about.ai")}</p>
  <p>{t("about.provider")}</p>
  <p role="status">{t(consent.given ? "about.given" : "about.notGiven")}</p>
  {#if consent.given}
    <button class="ui-btn" onclick={() => consent.revoke()}>{t("about.revoke")}</button>
  {/if}

  <div class="links">
    <button class="ui-btn" onclick={() => open("privacy")}>{t("about.policy")}</button>
    <button class="ui-btn" onclick={() => open("report")}>{t("about.report")}</button>
  </div>
  <p class="muted">{t("about.external")}</p>
</section>

<style>
  .about { display: grid; gap: 10px; font-size: 14.5px; line-height: 1.55; }
  h1 { margin: 0; font-size: 22px; }
  h2 { margin: 12px 0 0; font-size: 16px; }
  p { margin: 0; }
  .back { all: unset; justify-self: start; color: var(--accent); cursor: pointer; padding: 4px 0; }
  .back:focus-visible { outline: 2px solid currentColor; outline-offset: 2px; }
  .ui-btn { min-height: 44px; justify-content: center; }
  .links { display: grid; gap: 10px; margin-top: 12px; }
</style>
