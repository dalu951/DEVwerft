<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onDestroy } from "svelte";
  import { prefs } from "#lib/prefs.svelte";
  import { project } from "#lib/project";
  import { link, type LinkSettings, type LinkStatus, type PairingInfo } from "#lib/link";

  let status = $state<LinkStatus | null>(null);
  let pairing = $state<PairingInfo | null>(null);
  let left = $state(0);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let copied = $state(false);
  let settings = $state<LinkSettings>({ remote_control: false, history: false, follow_up: false, product: false, decide: false, begin: false, folder: null, changes: false, pins: false, steer: false, relay_url: "" });
  let settingsLoaded = $state(false);
  let timer: ReturnType<typeof setInterval> | undefined;

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function refresh() {
    const before = status?.devices.length ?? 0;
    status = await link.status();
    if (!settingsLoaded) {
      settings = { ...status.settings };
      // Ohne eigene Wahl derselbe Ordner wie bei „Mein Produkt“ am Rechner.
      settings.folder ??= prefs.projectParent || (await project.defaultParent().catch(() => null));
      settingsLoaded = true;
    }
    // Neues Gerät gekoppelt: QR-Code schließen.
    if (pairing && status.devices.length > before) {
      const device = status.devices[status.devices.length - 1];
      stopPairing();
      notice = t("companion.paired", { name: device.name });
    }
  }

  function saveSettings(event: SubmitEvent) {
    event.preventDefault();
    run(async () => {
      notice = null;
      status = await link.saveSettings(settings);
      settings = { ...status.settings };
      notice = t("companion.settingsSaved");
    });
  }

  async function pickFolder() {
    const chosen = await open({ directory: true, defaultPath: settings.folder || undefined });
    if (typeof chosen === "string") settings.folder = chosen;
  }

  function stopPairing() {
    pairing = null;
    clearInterval(timer);
  }

  function pair() {
    run(async () => {
      notice = null;
      pairing = await link.pair();
      status = await link.status();
      left = pairing.valid_seconds;
      clearInterval(timer);
      timer = setInterval(() => {
        left -= 1;
        if (left <= 0) {
          stopPairing();
          notice = t("companion.expired");
        } else if (left % 2 === 0) {
          refresh().catch(() => {});
        }
      }, 1000);
    });
  }

  function cancel() {
    run(async () => {
      await link.cancel();
      stopPairing();
    });
  }

  function remove(id: string, name: string) {
    run(async () => {
      await link.removeDevice(id);
      await refresh();
      notice = t("companion.removed", { name });
    });
  }

  async function copy() {
    if (!pairing) return;
    await navigator.clipboard?.writeText(pairing.ticket);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  const date = (s: number) =>
    s ? new Date(s * 1000).toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" }) : "";

  /** Prüft defensiv, dass das lokal erzeugte QR-SVG keinen ausführbaren Inhalt enthält. */
  function safeQrSvg(svg: string): string {
    const trimmed = svg.trim().replace(/^<\?xml[^?]*\?>\s*/i, "");
    if (!/^<svg[\s>][\s\S]*<\/svg>$/i.test(trimmed)) return "";
    if (/<(script|foreignObject|iframe|object|embed)\b|\bon\w+\s*=|javascript:/i.test(trimmed)) return "";
    return trimmed;
  }

  onDestroy(() => clearInterval(timer));
  run(refresh);
</script>

<header>
  <h1>{t("companion.title")}</h1>
  {#if !pairing}
    <button class="secondary" onclick={pair} disabled={busy}>{busy ? t("companion.creating") : t("companion.pair")}</button>
  {/if}
</header>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

<p class="muted intro">{t("companion.intro")}</p>

{#if pairing}
  <section class="card pairing" aria-label={t("companion.pairTitle")}>
    <div class="qr" aria-label={t("companion.qr")}>{@html safeQrSvg(pairing.qr_svg)}</div>
    <div class="steps">
      <h2 style="margin-top: 0">{t("companion.pairTitle")}</h2>
      <ol>
        <li>{t("companion.step1")}</li>
        <li>{t("companion.step2")}</li>
        <li>{t("companion.step3")}</li>
      </ol>
      <p class="muted">
        {t("companion.noScanner")}
      </p>
      <div class="row">
        <button class="secondary" onclick={copy}>{copied ? t("common.copied") : t("companion.copyText")}</button>
        <button class="secondary" onclick={cancel} disabled={busy}>{t("common.cancel")}</button>
      </div>
      <p class="muted small">
        {t("companion.valid", { time: `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}` })}
      </p>
    </div>
  </section>
{/if}

<h2>{t("companion.devices")}</h2>
<section class="card">
  {#if status?.devices.length}
    <ul class="devices">
      {#each status.devices as d (d.id)}
        <li>
          <div>
            <strong>{d.name}</strong>
            <span class="muted small">{t("companion.since", { date: date(d.paired_at) })}</span>
          </div>
          <button class="secondary" onclick={() => remove(d.id, d.name)} disabled={busy}>{t("common.remove")}</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="muted empty" style="padding: 24px">{t("companion.none")}</p>
  {/if}
</section>
{#if status}
  <p class="muted small">
    {status.running ? t("companion.reachable", { name: status.desktop }) : t("companion.unreachable", { name: status.desktop })}
  </p>
{/if}

<h2>{t("companion.settingsTitle")}</h2>
<form class="card settings" onsubmit={saveSettings}>
  <label class="toggle">
    <input type="checkbox" bind:checked={settings.remote_control} disabled={busy} />
    <span>
      <strong>{t("companion.remoteToggle")}</strong>
      <span class="muted small">{t("companion.remoteWarning")}</span>
    </span>
  </label>

  <label class="toggle">
    <input type="checkbox" bind:checked={settings.history} disabled={busy} />
    <span>
      <strong>{t("companion.historyToggle")}</strong>
      <span class="muted small">{t("companion.historyHint")}</span>
    </span>
  </label>

  <label class="toggle">
    <input
      type="checkbox"
      bind:checked={settings.follow_up}
      disabled={busy || !settings.remote_control || !settings.history}
    />
    <span>
      <strong>{t("companion.followToggle")}</strong>
      <span class="muted small">{t("companion.followHint")}</span>
    </span>
  </label>

  <label class="toggle">
    <input type="checkbox" bind:checked={settings.product} disabled={busy} />
    <span>
      <strong>{t("companion.productToggle")}</strong>
      <span class="muted small">{t("companion.productHint")}</span>
    </span>
  </label>

  <label class="toggle">
    <input
      type="checkbox"
      bind:checked={settings.decide}
      disabled={busy || !settings.remote_control || !settings.product}
    />
    <span>
      <strong>{t("companion.decideToggle")}</strong>
      <span class="muted small">{t("companion.decideHint")}</span>
    </span>
  </label>

  <label class="toggle">
    <input
      type="checkbox"
      bind:checked={settings.begin}
      disabled={busy || !settings.remote_control || !settings.product || !settings.decide}
    />
    <span>
      <strong>{t("companion.beginToggle")}</strong>
      <span class="muted small">{t("companion.beginHint")}</span>
    </span>
  </label>
  {#if settings.begin}
    <div class="field">
      <label for="begin-folder">{t("companion.folder")}</label>
      <div class="row">
        <input id="begin-folder" type="text" bind:value={settings.folder} disabled={busy} />
        <button type="button" class="secondary" onclick={pickFolder} disabled={busy}>{t("journey.new.pick")}</button>
      </div>
    </div>
  {/if}

  <label class="toggle">
    <input type="checkbox" bind:checked={settings.changes} disabled={busy} />
    <span>
      <strong>{t("companion.changesToggle")}</strong>
      <span class="muted small">{t("companion.changesHint")}</span>
    </span>
  </label>

  <label class="toggle">
    <input type="checkbox" bind:checked={settings.pins} disabled={busy} />
    <span>
      <strong>{t("companion.pinsToggle")}</strong>
      <span class="muted small">{t("companion.pinsHint")}</span>
    </span>
  </label>

  <label class="toggle">
    <input
      type="checkbox"
      bind:checked={settings.steer}
      disabled={busy || !settings.remote_control || !settings.pins}
    />
    <span>
      <strong>{t("companion.steerToggle")}</strong>
      <span class="muted small">{t("companion.steerHint")}</span>
    </span>
  </label>

  <label class="field">
    <span>{t("companion.relayLabel")}</span>
    <input
      type="url"
      bind:value={settings.relay_url}
      placeholder={t("companion.relayPlaceholder")}
      disabled={busy}
    />
    <span class="muted small">{t("companion.relayHint")}</span>
  </label>

  <div class="row">
    <button class="primary" type="submit" disabled={busy}>{t("companion.save")}</button>
  </div>
</form>

<style>
  .intro { max-width: 640px; margin-top: 0; }
  .pairing { display: grid; grid-template-columns: 260px 1fr; gap: 24px; align-items: start; max-width: 760px; }
  .qr { background: #fff; border-radius: 12px; padding: 8px; line-height: 0; }
  .qr :global(svg) { width: 100%; height: auto; }
  .steps ol { padding-left: 20px; line-height: 1.8; margin: 0 0 12px; }
  .small { font-size: 12px; }
  .settings { display: grid; gap: 16px; max-width: 640px; }
  .toggle { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; }
  .toggle input { margin-top: 3px; width: auto; }
  .toggle span { display: grid; gap: 3px; }
  .field { display: grid; gap: 6px; }
  .field .row input { flex: 1; min-width: 0; }
  .field input { font-family: ui-monospace, monospace; font-size: 12.5px; }
  ul.devices { list-style: none; margin: 0; padding: 0; }
  ul.devices li { display: flex; justify-content: space-between; align-items: center; padding: 10px 0; border-bottom: 1px solid var(--border-subtle, #f4f4f5); }
  ul.devices li:last-child { border-bottom: 0; }
  ul.devices li div { display: grid; gap: 2px; }
</style>
