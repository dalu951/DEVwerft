<script lang="ts">
  // Pause an der Nutzungsgrenze: Ein anderer Agent kann solange weiterbauen (ADR-0120).
  import Pointed from "#lib/components/Pointed.svelte";
  import type { HarnessKind } from "#lib/harness";
  import { said, t } from "#lib/i18n/index.svelte";
  import { journeyApi, type StandIn } from "#lib/journey";
  import { agentName } from "#lib/logins";

  let {
    path,
    preferred,
    blocked,
    busy,
    onCover,
  }: {
    path: string;
    /** Die erlaubte Vertretung, falls es eine gibt. */
    preferred: HarnessKind | null;
    /** Was sie hindert. */
    blocked: string | null;
    busy: boolean;
    onCover: (kind: HarnessKind) => void;
  } = $props();

  const uid = $props.id();
  let offers = $state<StandIn[]>([]);
  let picked = $state<HarnessKind | null>(null);
  const offer = $derived(offers.find((o) => o.kind === (picked ?? preferred)) ?? offers[0]);
  const agent = $derived(offer ? agentName(offer.kind) : "");

  $effect(() => {
    journeyApi
      .standIns(path)
      .then((found) => (offers = found))
      .catch(() => {});
  });
</script>

{#if offer}
  <section class="ui-card cover" aria-labelledby="{uid}-title">
    <h2 id="{uid}-title">{t("journey.cover.title")}</h2>
    {#if blocked && preferred}
      <p>{t("journey.cover.blocked", { agent: agentName(preferred) })} <Pointed text={said(blocked)} /></p>
    {/if}
    <p>{t("journey.cover.text", { agent })}</p>
    {#if offers.length > 1}
      <label>
        {t("journey.cover.who")}
        <select value={offer.kind} onchange={(e) => (picked = e.currentTarget.value as HarnessKind)} disabled={busy}>
          {#each offers as { kind } (kind)}<option value={kind}>{agentName(kind)}</option>{/each}
        </select>
      </label>
    {/if}
    <div id="{uid}-terms" class="terms">
      <p class:money={offer.billing === "usage"}>{t(`journey.cover.cost.${offer.billing}`, { agent })}</p>
      {#if !offer.alone}<p class="ui-muted">{t("journey.cover.attended", { agent })}</p>{/if}
      <p class="ui-muted">{t("journey.cover.hint", { agent })}</p>
    </div>
    <button class="ui-btn primary" onclick={() => onCover(offer.kind)} disabled={busy} aria-describedby="{uid}-terms">{t("journey.cover.go", { agent })}</button>
  </section>
{/if}

<style>
  .cover { display: flex; flex-direction: column; align-items: flex-start; gap: 12px; }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 0; line-height: 1.5; }
  label { display: flex; align-items: center; gap: 10px; font-weight: 500; flex-wrap: wrap; }
  .terms { display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
  .money { color: var(--warn-fg); font-weight: 500; }
</style>
