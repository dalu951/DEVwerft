<script lang="ts">
  import type { RemotePins } from "#lib/afarPins.svelte";
  import PinCard from "#lib/components/companion/PinCard.svelte";
  import { said, t } from "#lib/i18n/index.svelte";
  import { sorted } from "#lib/lead";

  // Die Pins der Projektleitung am Handy: ansehen, antworten, anhalten, fortsetzen (ADR-0144).
  let {
    pins,
    name,
    online,
    canSteer,
  }: {
    pins: RemotePins;
    name: string;
    online: boolean;
    /** Am Rechner freigegeben. */
    canSteer: boolean;
  } = $props();

  let sure = $state(false);

  const view = $derived(pins.view);
  const lists = $derived(sorted(view?.threads ?? []));
  const busy = $derived(pins.busy || !online);
  const works = $derived(view?.busy || lists.open.some((pin) => pin.state === "running" || pin.state === "waiting"));
  const paused = $derived(lists.open.some((pin) => pin.state === "paused"));

  async function stopAll() {
    if (!sure) return void (sure = true);
    sure = false;
    await pins.stop();
  }
</script>

<h1>{t("mobile.pinsOf", { name })}</h1>
{#if pins.error}<div class="notice error" role="alert">{pins.error}</div>{/if}

{#if !view}
  {#if !pins.error}<p class="muted small">{t("common.loading")}</p>{/if}
{:else}
  <div class="cards">
    {#if view.busy}
      <p class="ui-card" role="status">{t("mobile.leadThinks")}</p>
    {:else if view.said}
      <section class="ui-card" aria-labelledby="lead-said">
        <h2 id="lead-said">{t(view.said.from === "app" ? "mobile.appSaid" : "mobile.leadSaid")}</h2>
        <p class="said">{view.said.from === "app" ? said(view.said.text) : view.said.text}</p>
      </section>
    {/if}

    {#if canSteer && (works || paused)}
      <div class="actions">
        {#if works}<button class="ui-btn" onclick={stopAll} disabled={busy}>{t(sure ? "mobile.confirmStop" : "lead.stopAll")}</button>{/if}
        {#if paused}<button class="ui-btn" onclick={() => pins.goOn()} disabled={busy}>{t("lead.goOnAll")}</button>{/if}
      </div>
    {:else if !canSteer}
      <p class="muted small">{t("mobile.steerOff")}</p>
    {/if}

    {#each lists.open as pin (pin.id)}
      <PinCard
        {pin}
        board={view}
        {busy}
        {canSteer}
        onNote={(text) => pins.note(pin.id, text)}
        onStop={() => pins.stop(pin.id)}
        onGoOn={() => pins.goOn(pin.id)}
      />
    {:else}
      <p class="muted small">{t("mobile.noPins")}</p>
    {/each}
    {#if view.more}<p class="muted small">{t("mobile.morePins", { count: view.more })}</p>{/if}

    {#if lists.ended.length}
      <h2>{t("mobile.pinsEnded")}</h2>
      {#each lists.ended as pin (pin.id)}
        <PinCard {pin} board={view} {busy} canSteer={false} onNote={async () => false} onStop={() => {}} onGoOn={() => {}} />
      {/each}
    {/if}
  </div>
{/if}

<style>
  h1 { font-size: 20px; line-height: 1.3; margin: 0 0 6px; overflow-wrap: anywhere; }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 0; }
  .small { font-size: 12.5px; line-height: 1.5; }
  .cards { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; margin-top: 16px; }
  section { display: grid; gap: 8px; }
  .said { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.5; font-size: 14px; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .ui-btn { min-height: 44px; }
</style>
