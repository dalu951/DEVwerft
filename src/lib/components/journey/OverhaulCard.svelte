<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { said, t } from "#lib/i18n/index.svelte";
  import { price, reason, versions, type Overhaul } from "#lib/overhaul";

  let {
    overhaul,
    busy,
    onAnswer,
  }: {
    overhaul: Overhaul;
    busy: boolean;
    /** Ja heißt jetzt umbauen, Nein heißt später. */
    onAnswer: (yes: boolean) => void;
  } = $props();
</script>

{#if overhaul.wanted}
  {@const jump = overhaul.wanted.jump}
  <section class="ui-card" aria-labelledby="overhaul-title">
    <h2 id="overhaul-title">{t("overhaul.waiting")}</h2>
    <p>{t("overhaul.waitingText", { name: jump.name, from: versions(jump).from })}</p>
    <div class="row"><button class="ui-btn" onclick={() => onAnswer(false)} disabled={busy}>{t("overhaul.drop")}</button></div>
  </section>
{:else if overhaul.offer}
  {@const offer = overhaul.offer}
  <section class="ui-card" aria-labelledby="overhaul-title">
    <h2 id="overhaul-title">{t(offer.holes.length ? "overhaul.titleHole" : "overhaul.title")}</h2>
    <p>{reason(offer)}</p>
    <p>{t("overhaul.safe")}</p>
    {#if offer.guess}<p>{price(offer.guess).join(" ")}</p>{/if}
    <div class="row">
      <button class="ui-btn primary" onclick={() => onAnswer(true)} disabled={busy}>{t("overhaul.start")}</button>
      <button class="ui-btn" onclick={() => onAnswer(false)} disabled={busy}>{t("overhaul.later")}</button>
    </div>
    <p class="ui-muted small">{t("overhaul.laterHint")}</p>
  </section>
{:else if overhaul.failed}
  {@const { jump, reason: why } = overhaul.failed}
  <section class="ui-card" aria-labelledby="overhaul-title">
    <h2 id="overhaul-title">{t("overhaul.failed")}</h2>
    <p>{t("overhaul.failedText", { name: jump.name, from: versions(jump).from })}</p>
    <details>
      <summary>{t("overhaul.why")}</summary>
      <p class="ui-muted small"><Pointed text={said(why)} /></p>
    </details>
    <div class="row">
      <button class="ui-btn primary" onclick={() => onAnswer(false)} disabled={busy}>{t("overhaul.dismiss")}</button>
      <button class="ui-btn" onclick={() => onAnswer(true)} disabled={busy}>{t("overhaul.again")}</button>
    </div>
  </section>
{/if}

<style>
  h2 { font-size: 15px; margin: 0; }
  p { margin: 8px 0 0; line-height: 1.5; overflow-wrap: anywhere; }
  .small { font-size: 12px; }
  .row { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 14px; }
  details { margin-top: 10px; font-size: 13px; }
  summary { cursor: pointer; }
</style>
