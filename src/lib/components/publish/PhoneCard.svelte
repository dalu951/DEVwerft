<script lang="ts">
  // Das Produkt kurz am eigenen Handy ansehen (ADR-0109, ADR-0133). Offen ist es nur auf
  // Klick, nur im eigenen Netz und nur, bis die Zeit um ist.
  import { untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import Pointed from "#lib/components/Pointed.svelte";
  import Qr from "#lib/components/publish/Qr.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import type { Obstacle } from "#lib/publish";
  import { restText, shareApi, type ShareState } from "#lib/share";

  let { path }: { path: string } = $props();

  let view = $state<ShareState | null>(null);
  let obstacle = $state<Obstacle | null>(null);
  let error = $state<string | null>(null);
  let ended = $state(false);
  let busy = $state(false);
  let copied = $state(false);
  let withCopy = $state(false);
  let now = $state(Date.now());

  const open = $derived(view?.open ?? null);
  const data = $derived(view?.data ?? null);

  async function load() {
    try {
      const next = await shareApi.get(path);
      // Beendet hat es niemand von Hand, also ist die Zeit um.
      if (view?.open && !next.open && !next.preparing && !busy) ended = true;
      view = next;
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    const project = path;
    untrack(load);
    const stop = listen<string>("share-changed", (e) => {
      if (e.payload === project) load();
    });
    return () => void stop.then((off) => off()).catch(() => {});
  });

  $effect(() => {
    const until = open?.until;
    if (!until) return;
    now = Date.now();
    const timer = setInterval(() => {
      now = Date.now();
      if (now >= until * 1000) load();
    }, 1000);
    return () => clearInterval(timer);
  });

  async function act(work: () => Promise<void>) {
    busy = true;
    ended = false;
    error = null;
    obstacle = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    } finally {
      await load();
      busy = false;
    }
  }

  const show = (address: string | null = null) =>
    act(async () => void (obstacle = (await shareApi.open(path, address, open?.product?.copied ?? withCopy)).obstacle));

  async function copy() {
    if (!open) return;
    await navigator.clipboard.writeText(open.url).catch((err) => (error = String(err)));
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }
</script>

{#if view}
  <section class="ui-card" aria-labelledby="share-title">
    <h2 id="share-title">{t("share.title")}</h2>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    {#if ended && !open}<div class="notice info" role="status">{t("share.ended")}</div>{/if}
    {#if obstacle}
      <div class="notice warn" role="alert">
        <p>{t(`share.blocked.${obstacle.reason}`)}</p>
        {#if obstacle.reason === "secrets"}
          <ul>{#each obstacle.files as file (file)}<li><code>{file}</code></li>{/each}</ul>
        {:else if obstacle.reason === "build"}
          <details><summary>{t("share.why")}</summary><pre>{obstacle.output}</pre></details>
        {/if}
      </div>
    {/if}

    {#if open}
      <Qr svg={open.qr_svg} label={t("share.qr")}>
        <ol>
          <li>{t("share.step1")}</li>
          <li>{t("share.step2")}</li>
        </ol>
        <p role="status">{#if open.visited}✓ {t(open.product ? "share.visited.one" : "share.visited")}{/if}</p>
        <p>{t(open.product ? "share.rest.one" : "share.rest", { time: restText(open.until, now) })}</p>
        {#if open.needs_server}<div class="notice warn">{t("share.server")}</div>{/if}
        <div class="actions">
          <button class="ui-btn" onclick={() => act(() => shareApi.close(path))} disabled={busy}>{t("share.close")}</button>
          {#if open.product}
            <button class="ui-btn" onclick={() => act(async () => void (await shareApi.renew(path)))} disabled={busy}>{t("share.renew")}</button>
          {/if}
          <button class="ui-btn" onclick={copy}>{t(copied ? "share.copied" : "share.copy")}</button>
        </div>
      </Qr>
      {#if open.product}
        <div class="notice warn">{t(open.product.accounts ? "share.plain.accounts" : "share.plain")}</div>
        <p class="ui-muted small">{t(open.product.copied ? "share.limits.copied" : "share.limits.empty")}</p>
      {:else}
        <p class="ui-muted small">{t("share.limits")}</p>
      {/if}
      <details>
        <summary>{t("share.help")}</summary>
        <ul class="help">
          <li>{t("share.help.wifi")}</li>
          <li>{t("share.help.firewall")}</li>
        </ul>
        {#if open.networks.length > 1}
          <fieldset disabled={busy}>
            <legend>{t("share.help.network")}</legend>
            {#each open.networks as network (network.address)}
              <label>
                <input type="radio" name="share-network" checked={network.address === open.address} onchange={() => show(network.address)} />
                {network.name} <span class="ui-muted">{network.address}</span>
              </label>
            {/each}
          </fieldset>
        {/if}
      </details>
    {:else if view.preparing}
      <div class="progress" aria-live="polite">
        <span class="pulse" aria-hidden="true"></span>
        <span class="grow">{t("share.preparing")}</span>
        <button class="ui-btn" onclick={() => shareApi.close(path)}>{t("share.stop")}</button>
      </div>
    {:else}
      <p class="ui-muted">{t("share.intro")}</p>
      {#if data?.accounts}
        <p class="ui-muted">{t("share.data.accounts")}</p>
      {:else if data?.entries}
        <fieldset disabled={busy}>
          <legend>{t("share.data")}</legend>
          <label><input type="radio" name="share-data" value={false} bind:group={withCopy} /> {t("share.data.empty")}</label>
          <label><input type="radio" name="share-data" value={true} bind:group={withCopy} /> {t("share.data.copy")}</label>
        </fieldset>
      {/if}
      <div class="actions"><button class="ui-btn" onclick={() => show()} disabled={busy}>{t("share.start")}</button></div>
    {/if}
  </section>
{/if}

<style>
  section { display: flex; flex-direction: column; gap: 12px; }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 0; line-height: 1.55; }
  p:empty { display: none; }
  .actions { display: flex; gap: 10px; flex-wrap: wrap; }
  .small { font-size: 12px; }
  .grow { flex: 1; min-width: 0; }
  .progress { display: flex; align-items: center; gap: 14px; }
  .pulse { width: 12px; height: 12px; border-radius: 50%; background: var(--accent); animation: pulse 1.6s infinite; }
  @keyframes pulse { 50% { opacity: 0.25; } }
  .notice { margin: 0; line-height: 1.5; overflow-wrap: anywhere; }
  .info { background: var(--accent-soft); }
  .warn { background: var(--warn-bg); color: var(--warn-fg); }
  summary { cursor: pointer; font-weight: 500; }
  .help { margin: 10px 0 0; padding-left: 18px; line-height: 1.55; }
  pre { white-space: pre-wrap; overflow-wrap: anywhere; font-size: 12px; max-height: 220px; overflow: auto; }
  fieldset { border: 0; margin: 12px 0 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  legend { padding: 0 0 8px; }
  label { display: flex; gap: 8px; align-items: center; }
</style>
