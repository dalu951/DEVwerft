<script lang="ts">
  import { when } from "#lib/history";
  import { t } from "#lib/i18n/index.svelte";
  import { checkedText, day, canRepair, faultText, faultWish, repairText, troubleHelp, troubleTitle, type Fault, type UptimeState } from "#lib/uptime";

  // Läuft das veröffentlichte Produkt noch? Am Handy zum Ansehen, Fehler lassen sich
  // von hier reparieren (ADR-0144). Online stellen geht nur am Rechner.
  let {
    uptime,
    busy,
    onWish,
    onRepair,
  }: {
    uptime: UptimeState;
    busy: boolean;
    /** Fehlt, wenn das Handy keine Wünsche schicken darf. */
    onWish: ((text: string) => Promise<boolean>) | null;
    onRepair: (() => Promise<boolean>) | null;
  } = $props();

  /** Ältere Rechner kennen nur den Wunsch (ADR-0150). */
  const ask = (faults: Fault[]) => (uptime.repair ? onRepair?.() : onWish?.(faultWish(faults)));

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
      {@const report = trouble.trouble === "faults" ? uptime.repair?.report : null}
      <div class="notice {trouble.trouble.endsWith('-soon') || (report && report.state !== 'given-up') ? 'warn' : 'error'}">
        <p><strong>{troubleTitle(trouble)}</strong>
          {#if "since" in trouble}{t("uptime.since", { time: when(trouble.since) })}{/if}</p>
        {#if trouble.trouble === "faults"}
          <ul>
            {#each trouble.faults.slice(0, SHOWN) as fault, i (i)}<li>{faultText(fault)}</li>{/each}
            {#if trouble.faults.length > SHOWN}<li>{t("uptime.more", { count: trouble.faults.length - SHOWN })}</li>{/if}
          </ul>
          {#if report}<p role="status">{repairText(report)}{#if report.state === "ready"}&nbsp;{t("uptime.repair.phone")}{/if}</p>{/if}
          {#if !canRepair(report)}<!-- Nichts zu tun. -->
          {:else if noted}<p role="status">{t("uptime.repairNoted")}</p>
          {:else if onWish && onRepair}
            <button class="ui-btn" disabled={busy} onclick={async () => (noted = !!(await ask(trouble.faults)))}>{t(report ? "uptime.repair.again" : "uptime.repair")}</button>
          {/if}
        {:else}
          <p>{"cause" in trouble && trouble.cause ? troubleHelp(trouble, uptime.own_address) : t("mobile.onlineHelp")}</p>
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
