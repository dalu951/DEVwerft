<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { healthLabel, type EccStatus } from "$lib/ecc";
  import { workspace } from "$lib/projects.svelte";
  import { LOCALES, i18n, t } from "$lib/i18n/index.svelte";
  import { onboarding } from "$lib/onboarding.svelte";
  import {
    HOOKS_KEY,
    hooksConsent,
    readinessLabel,
    type HarnessInfo,
    type HarnessKind,
    type Readiness,
  } from "$lib/harness";

  let harnesses = $state<HarnessInfo[] | null>(null);
  let readiness = $state<Record<string, Readiness | null>>({});
  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
  let hooks = $state(hooksConsent());
  let details = $state<EccStatus | null>(null);
  // Agenten, die je Projekt eingerichtet werden, prüft Devwerft im gewählten
  // Projekt.
  const workdir = $derived(workspace.active?.path ?? null);

  async function load() {
    error = null;
    try {
      harnesses = await invoke<HarnessInfo[]>("harnesses");
      for (const h of harnesses.filter((h) => h.installed)) {
        readiness[h.kind] = null;
        invoke<Readiness>("setup_check", { harness: h.kind, workdir })
          .then((r) => (readiness[h.kind] = r))
          .catch((err) => (error = String(err)));
      }
    } catch (err) {
      error = String(err);
    }
  }

  async function prepare(harness: HarnessKind) {
    busy = harness;
    error = null;
    try {
      readiness[harness] = await invoke<Readiness>("setup_prepare", { harness, workdir, hooks });
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  async function loadDetails() {
    details = await invoke<EccStatus>("ecc_status").catch(() => null);
  }

  $effect(() => {
    globalThis.localStorage?.setItem(HOOKS_KEY, String(hooks));
  });

  load();
</script>

<header>
  <h1>Einrichtung</h1>
  <div class="actions">
    <button class="ui-btn" onclick={() => onboarding.start()}>{t("onboarding.restart")}</button>
    <button class="ui-btn" onclick={load}>Erneut prüfen</button>
  </div>
</header>
<p class="ui-muted intro">
  Devwerft richtet deine Agenten selbst ein und hält sie in Ordnung. Normalerweise musst du hier nichts
  tun.
</p>

{#if error}
  <p class="banner ui-err" role="alert">{error}</p>
{/if}

<section class="ui-card list">
  {#if !harnesses}
    <p class="ui-muted">Suche Agenten …</p>
  {:else}
    {#each harnesses as h}
      {@const r = readiness[h.kind] ?? null}
      <div class="row">
        <div class="info">
          <span class="name">{h.label}</span>
          <span class="ui-muted small">{h.installed ? (h.version ?? "installiert") : "nicht installiert"}</span>
        </div>
        {#if h.installed}
          <span
            class="ui-badge {r?.state === 'ready'
              ? 'ui-ok'
              : r?.state === 'blocked'
                ? 'ui-err'
                : r && r.state !== 'per-project'
                  ? 'ui-warn'
                  : 'ui-neutral'}">{readinessLabel(r)}</span
          >
          {#if r?.state === "needs-setup"}
            <button class="ui-btn" disabled={busy !== null} onclick={() => prepare(h.kind)}>
              {busy === h.kind ? "Richte ein …" : "Jetzt einrichten"}
            </button>
          {/if}
        {:else}
          <span class="ui-badge ui-neutral">Optional</span>
        {/if}
      </div>
      {#if r?.state === "blocked"}
        <p class="reason">{r.reason}</p>
      {:else if r?.state === "per-project"}
        <p class="reason info">Devwerft richtet {h.label} beim ersten Start in jedem Projekt selbst ein.</p>
      {/if}
    {/each}
  {/if}
</section>

<section class="ui-card option">
  <label>
    <input type="checkbox" bind:checked={hooks} />
    <span>
      <strong>Automatische Prüfungen beim Arbeiten</strong>
      <span class="ui-muted small block">
        Der Agent formatiert, prüft und sichert seine Arbeit nach jedem Schritt selbst. Gilt für neue
        Einrichtungen.
      </span>
    </span>
  </label>
</section>

<section class="ui-card option language">
  <div>
    <strong>{t("language.title")}</strong>
    <span class="ui-muted small block">{t("language.hint")}</span>
  </div>
  <div class="segmented" role="radiogroup" aria-label={t("language.title")}>
    {#each LOCALES as l}
      <button
        class="ui-btn"
        class:primary={i18n.locale === l}
        role="radio"
        aria-checked={i18n.locale === l}
        lang={l}
        onclick={() => i18n.set(l)}>{t(`language.${l}`)}</button
      >
    {/each}
  </div>
</section>

<details ontoggle={(e) => (e.currentTarget as HTMLDetailsElement).open && loadDetails()}>
  <summary class="ui-muted">Technische Details</summary>
  {#if details}
    <dl>
      <dt>Node.js</dt>
      <dd>{details.node.state === "missing" ? "nicht gefunden" : details.node.version}</dd>
      <dt>ECC</dt>
      <dd>{details.ecc.state === "installed" ? details.ecc.version : details.ecc.state}</dd>
      {#if details.ecc.state === "installed"}
        {#each details.ecc.targets as t}
          <dt>{t.target}</dt>
          <dd>
            {healthLabel[t.health]}{#each t.issues as issue}<div class="ui-muted small">{issue.message}</div>{/each}
          </dd>
        {/each}
      {/if}
    </dl>
  {:else}
    <p class="ui-muted small">Lade …</p>
  {/if}
</details>

<style>
  header { display: flex; justify-content: space-between; align-items: center; }
  h1 { font-size: 22px; margin: 0; }
  .actions { display: flex; gap: 8px; }
  .intro { margin: 4px 0 16px; }
  .banner { display: block; padding: 10px 14px; border-radius: 8px; margin: 0 0 12px; white-space: pre-wrap; }
  .list { padding: 4px 16px; }
  .row { display: flex; align-items: center; gap: 12px; padding: 12px 0; border-bottom: 1px solid #f4f4f5; }
  .row:last-of-type { border-bottom: none; }
  .info { flex: 1; display: flex; flex-direction: column; gap: 2px; }
  .name { font-weight: 500; }
  .small { font-size: 12px; }
  .block { display: block; margin-top: 2px; }
  .reason { margin: 0 0 12px; color: #991b1b; font-size: 13px; }
  .reason.info { color: #71717a; }
  .option { margin-top: 16px; padding: 14px 16px; }
  .option label { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; }
  .language { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .segmented { display: flex; gap: 6px; }
  details { margin-top: 20px; }
  summary { cursor: pointer; font-size: 13px; }
  dl { display: grid; grid-template-columns: 120px 1fr; gap: 6px; margin: 12px 0 0; font-size: 13px; }
  dt { color: #71717a; }
  dd { margin: 0; }
  @media (prefers-color-scheme: dark) {
    .row { border-color: #27272a; }
  }
</style>
