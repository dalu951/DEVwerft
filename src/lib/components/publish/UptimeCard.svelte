<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Läuft das veröffentlichte Produkt noch? (ADR-0073) Nachgesehen wird im
  // Hintergrund, hier stehen Ergebnis und Hilfe.
  import { untrack } from "svelte";
  import GuardCard from "#lib/components/publish/GuardCard.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { t } from "#lib/i18n/index.svelte";
  import { when } from "#lib/history";
  import { inbox } from "#lib/inbox.svelte";
  import {
    checkedText,
    day,
    canRepair,
    faultText,
    repairText,
    republishHelps,
    restartHelps,
    restartCommand,
    troubleHelp,
    beingRepaired,
    troubleTitle,
    uptimeApi,
    type UptimeChoice,
    type UptimeState,
  } from "#lib/uptime";

  let {
    path,
    ask,
    onRepublish,
    onPublish,
    busy,
  }: {
    path: string;
    /** Das Produkt läuft auf einem eigenen Server, dessen Adresse nur der Mensch kennt. */
    ask: boolean;
    onRepublish: (() => void) | null;
    /** Bereitet die jetzige Fassung vor. Online geht sie erst nach einem weiteren Klick. */
    onPublish: () => void;
    busy: boolean;
  } = $props();

  const SHOWN = 5;

  let view = $state<UptimeState | null>(null);
  let address = $state("");
  let checking = $state(false);
  let asking = $state(false);
  let error = $state<string | null>(null);
  let box = $state<HTMLElement | null>(null);
  const wanted = untrack(() => inbox.take(path, ["live"]));

  /** Läuft auf dem eigenen Server, dort kann nur der Mensch selbst etwas tun. */
  const server = $derived(ask && !!view?.own_address);

  // Vom Posteingang aus gleich zur richtigen Stelle.
  $effect(() => {
    if (wanted && box) box.scrollIntoView({ block: "center" });
  });

  async function run(work: () => Promise<UptimeState>) {
    error = null;
    try {
      view = await work();
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    const project = path;
    untrack(() => run(() => uptimeApi.get(project)));
    const again = (e: { payload: string }) => {
      if (e.payload === project) run(() => uptimeApi.get(project));
    };
    // Wie weit eine Reparatur ist, weiß der Weg zum Produkt.
    const stops = ["uptime-changed", "journey-changed"].map((name) => listen<string>(name, again));
    return () => stops.forEach((stop) => void stop.then((off) => off()).catch(() => {}));
  });

  async function check() {
    checking = true;
    await run(() => uptimeApi.check(path));
    checking = false;
  }

  async function repair() {
    asking = true;
    await run(() => uptimeApi.repair(path));
    asking = false;
  }

  /** Lehnt der Kern ab, soll das Häkchen wieder zeigen, was gilt. */
  async function repairAlone(box: HTMLInputElement) {
    await run(() => uptimeApi.repairAlone(path, box.checked));
    box.checked = !!view?.repair?.alone;
  }

  async function save(change: Partial<UptimeChoice>) {
    if (!view) return;
    const own = view.own_address ? view.url : null;
    await run(() => uptimeApi.save(path, { enabled: view!.enabled, domain: view!.domain, address: own, ...change }));
  }

  async function watchAddress(event: SubmitEvent) {
    event.preventDefault();
    await save({ address, enabled: true });
    if (!error) await check();
  }
</script>

{#snippet form()}
  <form onsubmit={watchAddress}>
    <label for="uptime-address">{t("uptime.address")}</label>
    <div class="row">
      <input id="uptime-address" type="url" bind:value={address} placeholder="https://" required />
      <button class="ui-btn" disabled={!address.trim()}>{t("uptime.addressSave")}</button>
    </div>
  </form>
{/snippet}

{#if view?.url}
  <section bind:this={box} aria-labelledby="uptime-title">
    <div class="row">
      <h3 id="uptime-title">{t("uptime.title")}</h3>
      {#if !view.enabled}<span class="ui-badge ui-neutral">{t("uptime.off")}</span>
      {:else if beingRepaired(view)}<span class="ui-badge ui-warn">{t("uptime.repairing")}</span>
      {:else if view.troubles.length}<span class="ui-badge ui-err">{t("uptime.bad")}</span>
      {:else if view.unsure}<span class="ui-badge ui-warn">{t("uptime.unsure")}</span>
      {:else if view.checked_at}<span class="ui-badge ui-ok">{t("uptime.good")}</span>{/if}
      <button class="ui-btn check" onclick={check} disabled={checking || busy}>{t(checking ? "uptime.checking" : "uptime.now")}</button>
    </div>
    {#if view.own_address}<p class="address">{view.url.replace(/^https?:\/\//, "")}</p>{/if}
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

    {#each view.troubles as trouble (trouble.trouble)}
      {@const report = trouble.trouble === "faults" ? view.repair?.report : null}
      <div class="notice {trouble.trouble.endsWith('-soon') || (report && report.state !== 'given-up') ? 'warn' : 'error'}" role="status">
        <p><strong>{troubleTitle(trouble)}</strong>
          {#if "since" in trouble}{t("uptime.since", { time: when(trouble.since) })}{/if}</p>
        {#if trouble.trouble === "faults"}
          <ul>
            {#each trouble.faults.slice(0, SHOWN) as fault, i (i)}<li>{faultText(fault)}</li>{/each}
            {#if trouble.faults.length > SHOWN}<li>{t("uptime.more", { count: trouble.faults.length - SHOWN })}</li>{/if}
          </ul>
        {/if}
        <p>{#if report}<Pointed text={repairText(report)} />{:else}{troubleHelp(trouble, server)}{/if}</p>
        {#if server && restartHelps(trouble)}<code>{restartCommand(view.url)}</code>{/if}
        {#if trouble.trouble === "faults"}
          {#if report?.state === "ready"}
            <button class="ui-btn primary" onclick={onPublish} disabled={busy}>{t(ask ? "uptime.repair.server" : "uptime.repair.publish")}</button>
          {:else if view.repair && canRepair(report)}
            <button class="ui-btn" onclick={repair} disabled={asking}>{t(report ? "uptime.repair.again" : "uptime.repair")}</button>
          {/if}
        {:else if onRepublish && republishHelps(trouble)}
          <button class="ui-btn" onclick={onRepublish} disabled={busy}>{t("uptime.republish")}</button>
        {/if}
      </div>
    {/each}

    <p class="ui-muted">
      {#if !view.enabled}{t("uptime.paused")}
      {:else}
        {view.checked_at ? checkedText(view.checked_at) : t("uptime.soon")}
        {#if view.unsure}{t("uptime.unsureText")}{/if}
        {#if view.certificate && !view.troubles.some((x) => x.trouble === "untrusted" || x.trouble === "certificate-soon")}{t("uptime.certificateUntil", { date: day(view.certificate.until) })}{/if}
        {#if view.domain && view.registration}
          {view.registration.until ? t("uptime.domainUntil", { name: view.registration.name, date: day(view.registration.until) }) : t("uptime.domainUnknown", { name: view.registration.name })}
        {/if}
        {#if view.tells_faults && !view.unsure && !view.troubles.some((x) => "since" in x || x.trouble === "faults")}{t("uptime.noFaults")}{/if}
        {#if !view.guard}{t("uptime.limit")}{/if}
      {/if}
    </p>

    {#if view.can_guard}<GuardCard {path} guarding={view.guard} onChanged={(next) => (view = next)} {busy} />{/if}

    <details>
      <summary>{t("uptime.settings")}</summary>
      <label class="choice"><input type="checkbox" checked={view.enabled} onchange={(e) => save({ enabled: e.currentTarget.checked })} /> {t("uptime.enabled")}</label>
      {#if view.can_ask_domain}
        <label class="choice"><input type="checkbox" checked={view.domain} disabled={!view.enabled} onchange={(e) => save({ domain: e.currentTarget.checked })} /> {t("uptime.domain")}</label>
        <p class="ui-muted small">{t("uptime.domainHint")}</p>
      {/if}
      {#if view.own_address && view.repair}
        <label class="choice"><input type="checkbox" checked={view.repair.alone} disabled={!view.enabled} onchange={(e) => repairAlone(e.currentTarget)} /> {t("uptime.repair.alone")}</label>
        <p class="ui-muted small">{t("uptime.repair.aloneHint")}</p>
      {/if}
      {#if view.own_address}
        <button class="ui-btn" onclick={() => save({ address: null })}>{t("uptime.addressRemove")}</button>
      {/if}
    </details>
  </section>
{:else if view}
  {#if ask}
    <section>
      <h3>{t("uptime.title")}</h3>
      <p class="ui-muted">{t("uptime.addressAsk")}</p>
      {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
      {@render form()}
    </section>
  {:else}
    <details>
      <summary>{t("uptime.addressElse")}</summary>
      <p class="ui-muted">{t("uptime.addressAsk")}</p>
      {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
      {@render form()}
    </details>
  {/if}
{/if}

<style>
  section { display: flex; flex-direction: column; gap: 10px; padding-top: 14px; border-top: 1px solid var(--border); }
  h3 { font-size: 14px; margin: 0; }
  p { margin: 0; line-height: 1.55; }
  .row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .check { margin-left: auto; }
  .address { font-weight: 600; overflow-wrap: anywhere; user-select: text; }
  .notice { margin: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 8px; line-height: 1.5; white-space: normal; overflow-wrap: anywhere; }
  .notice ul { margin: 0; padding-left: 18px; }
  code { user-select: text; }
  .small { font-size: 12px; }
  summary { cursor: pointer; font-weight: 500; }
  .choice { display: flex; gap: 8px; align-items: center; margin-top: 10px; }
  details .small { margin: 4px 0 0 24px; }
  details > p { margin-top: 8px; }
  details > .ui-btn { margin-top: 12px; }
  form { display: flex; flex-direction: column; gap: 6px; }
  form label { font-weight: 500; }
  input[type="url"] { flex: 1; min-width: 220px; }
</style>
