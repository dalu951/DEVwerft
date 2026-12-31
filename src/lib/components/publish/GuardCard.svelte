<script lang="ts">
  // Der kleine Wächter auf dem eigenen Server (ADR-0164). Dorthin kommt er nur auf Klick.
  import { untrack } from "svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { ago } from "#lib/ideas";
  import { eventText, guardApi, testText, type Guarding } from "#lib/serverGuard";
  import type { UptimeState } from "#lib/uptime";

  let {
    path,
    guarding,
    onChanged,
    busy,
  }: {
    path: string;
    guarding: Guarding | null;
    onChanged: (next: UptimeState) => void;
    busy: boolean;
  } = $props();

  const SHOWN = 10;

  let to = $state(untrack(() => guarding?.guard.order.to ?? ""));
  let doing = $state<"set" | "off" | "read" | "test" | null>(null);
  let error = $state<string | null>(null);
  let tested = $state<string | null>(null);

  const guard = $derived(guarding?.guard ?? null);
  const locked = $derived(busy || !!doing);
  const events = $derived(guard ? guard.events.slice(-SHOWN).reverse() : []);

  async function run(what: NonNullable<typeof doing>, work: () => Promise<UptimeState | string>) {
    doing = what;
    error = tested = null;
    try {
      const out = await work();
      if (typeof out === "string") tested = out;
      else onChanged(out);
    } catch (err) {
      error = String(err);
    } finally {
      doing = null;
    }
  }

  const set = (address: string) => run("set", () => guardApi.set(path, address));
</script>

{#snippet form(label: "uptime.guard.set" | "uptime.guard.save")}
  <form onsubmit={(e) => { e.preventDefault(); set(to); }}>
    <label for="guard-to">{t("uptime.guard.to")}</label>
    <div class="row">
      <input id="guard-to" class="ui-input" type="email" autocomplete="email" bind:value={to} />
      <button class="ui-btn" disabled={locked}>{t(doing === "set" ? "uptime.guard.setting" : label)}</button>
    </div>
  </form>
{/snippet}

<div class="guard">
  <div class="row">
    <h4>{t("uptime.guard.title")}</h4>
    {#if guard}
      <span class="ui-badge {guard.awake ? 'ui-ok' : 'ui-err'}">{t(guard.awake ? "uptime.guard.awake" : "uptime.guard.asleep")}</span>
      <button class="ui-btn check" onclick={() => run("read", () => guardApi.read(path))} disabled={locked}>{t(doing === "read" ? "uptime.checking" : "uptime.guard.fetch")}</button>
    {/if}
  </div>
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

  {#if !guard || !guarding}
    <p class="ui-muted">{t("uptime.guard.ask")} {t("uptime.guard.limit")}</p>
    {@render form("uptime.guard.set")}
  {:else}
    {#if guarding.refused}<div class="notice warn">{t("uptime.guard.refused")}</div>
    {:else if !guard.awake}
      <div class="notice error" role="status">
        <p>{t("uptime.guard.asleepHelp")}</p>
        <button class="ui-btn" onclick={() => set(guard.order.to ?? "")} disabled={locked}>{t(doing === "set" ? "uptime.guard.setting" : "uptime.guard.again")}</button>
      </div>
    {/if}
    <p class="ui-muted">
      {guard.order.to ? t("uptime.guard.mails", { address: guard.order.to }) : t("uptime.guard.noAddress")}
      {t("uptime.guard.limit")}
      {t("uptime.guard.read", { time: ago(guarding.read_at) }).replace(/\.\.$/, ".")}
    </p>
    {#if guard.order.to}
      {#if guard.mailbox}
        <button class="ui-btn" onclick={() => run("test", async () => testText(await guardApi.test(path)))} disabled={locked}>{t(doing === "test" ? "uptime.guard.testing" : "uptime.guard.test")}</button>
      {:else if guard.awake}<div class="notice warn"><p>{t("uptime.guard.noMailbox")}</p></div>{/if}
    {/if}
    <p role="status" class:empty={!tested}>{tested ?? ""}</p>
    {#if events.length}
      <h5>{t("uptime.guard.events")}</h5>
      <ul>{#each events as event (`${event.kind}${event.at}`)}<li>{eventText(event)}</li>{/each}</ul>
    {:else}<p class="ui-muted">{t("uptime.guard.none")}</p>{/if}
    <details>
      <summary>{t("uptime.guard.change")}</summary>
      {@render form("uptime.guard.save")}
      <button class="ui-btn" onclick={() => run("off", () => guardApi.off(path))} disabled={locked}>{t("uptime.guard.off")}</button>
    </details>
  {/if}
</div>

<style>
  .guard { display: flex; flex-direction: column; align-items: flex-start; gap: 10px; padding-top: 12px; border-top: 1px solid var(--border); }
  .row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; align-self: stretch; }
  .check { margin-left: auto; }
  h4, h5 { font-size: 13px; margin: 0; }
  p { margin: 0; line-height: 1.55; }
  .empty { display: none; }
  ul { margin: 0; padding-left: 18px; line-height: 1.55; }
  form { display: flex; flex-direction: column; gap: 6px; align-self: stretch; }
  form label { font-weight: 500; }
  input { flex: 1; min-width: 220px; }
  .notice { margin: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 8px; line-height: 1.5; white-space: normal; }
  summary { cursor: pointer; font-weight: 500; }
  details { align-self: stretch; }
  details form { margin: 10px 0; }
</style>
