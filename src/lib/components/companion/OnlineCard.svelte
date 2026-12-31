<script lang="ts">
  import { when } from "#lib/history";
  import { t } from "#lib/i18n/index.svelte";
  import { checkedText, day, faultText, faultWish, troubleTitle, type UptimeState } from "#lib/uptime";

  // Läuft das veröffentlichte Produkt noch? Am Handy zum Ansehen, Fehler lassen sich
  // von hier reparieren (ADR-0144). Online stellen geht nur am Rechner.
  let {
    uptime,
    busy,
    onWish,
  }: {
    uptime: UptimeState;
    busy: boolean;
    /** Fehlt, wenn das Handy keine Wünsche schicken darf. */
    onWish: ((text: string) => Promise<boolean>) | null;
  } = $props();

  const SHOWN = 3;
  let noted = $state(false);

  const [badge, label] = $derived.by(() => {
    if (!uptime.enabled) return ["ui-neutral", t("uptime.off")];
    if (uptime.troubles.length) return ["ui-err", t("uptime.bad")];
    if (uptime.unsure) return ["ui-warn", t("uptime.unsure")];
    return uptime.checked_at ? ["ui-ok", t("uptime.good")] : ["ui-neutral", t("mobile.onlineSoon")];
  });
</script>

{#if uptime.url}
  <section class="ui-card" aria-labelledby="online-title">
    <div class="head">
      <h2 id="online-title">{t("uptime.title")}</h2>
      <span class="ui-badge {badge}">{label}</span>
    </div>
    <p class="small address">{uptime.url.replace(/^https?:\/\//, "").replace(/\/$/, "")}</p>
    {#each uptime.troubles as trouble (trouble.trouble)}
      <div class="notice {trouble.trouble.endsWith('-soon') ? 'warn' : 'error'}">
        <p><strong>{troubleTitle(trouble)}</strong>
          {#if "since" in trouble}{t("uptime.since", { time: when(trouble.since) })}{/if}</p>
        {#if trouble.trouble === "faults"}
          <ul>
            {#each trouble.faults.slice(0, SHOWN) as fault, i (i)}<li>{faultText(fault)}</li>{/each}
            {#if trouble.faults.length > SHOWN}<li>{t("uptime.more", { count: trouble.faults.length - SHOWN })}</li>{/if}
          </ul>
          {#if noted}<p role="status">{t("uptime.repairNoted")}</p>
          {:else if onWish}
            <button class="ui-btn" disabled={busy} onclick={async () => (noted = await onWish(faultWish(trouble.faults)))}>{t("uptime.repair")}</button>
          {/if}
        {:else}
          <p>{t("mobile.onlineHelp")}</p>
        {/if}
      </div>
    {/each}
    <p class="muted small">
      {#if !uptime.enabled}{t("uptime.paused")}
      {:else}
        {uptime.checked_at ? checkedText(uptime.checked_at) : t("uptime.soon")}
        {#if uptime.unsure}{t("uptime.unsureText")}{/if}
        {#if uptime.certificate && !uptime.troubles.length}{t("uptime.certificateUntil", { date: day(uptime.certificate.until) })}{/if}
      {/if}
    </p>
  </section>
{/if}

<style>
  section { display: grid; gap: 10px; }
  .head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 0; line-height: 1.5; overflow-wrap: anywhere; }
  .small { font-size: 12.5px; }
  .address { font-weight: 600; }
  .notice { display: grid; justify-items: start; gap: 8px; margin: 0; font-size: 14px; white-space: normal; overflow-wrap: anywhere; }
  ul { margin: 0; padding-left: 18px; }
</style>
