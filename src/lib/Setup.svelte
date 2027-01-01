<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { invoke } from "#lib/tauri";
  import { open } from "@tauri-apps/plugin-dialog";
  import { healthLabel, type EccStatus } from "#lib/ecc";
  import { workspace } from "#lib/projects.svelte";
  import { LOCALES, i18n, t, said } from "#lib/i18n/index.svelte";
  import StartCard from "#lib/components/StartCard.svelte";
  import AwakeCard from "#lib/components/AwakeCard.svelte";
  import OwnToolsCard from "#lib/components/OwnToolsCard.svelte";
  import CheckLimitCard from "#lib/components/CheckLimitCard.svelte";
  import AntigravityRisk from "#lib/components/AntigravityRisk.svelte";
  import GeminiWayOut from "#lib/components/GeminiWayOut.svelte";
  import ProtectionCard from "#lib/components/ProtectionCard.svelte";
  import { crashReport } from "#lib/crashReport.svelte";
  import { diagnosticsApi } from "#lib/diagnostics";
  import { logins, maybeRetired, maySuspend, type Standing } from "#lib/logins";
  import { onboarding } from "#lib/onboarding.svelte";
  import { theme, type ThemeMode } from "#lib/theme.svelte";
  import { prefs, type DefaultAutonomy } from "#lib/prefs.svelte";
  import {
    HOOKS_KEY,
    compatHint,
    hooksConsent,
    readinessLabel,
    versionLabel,
    type HarnessInfo,
    type HarnessKind,
    type Readiness,
  } from "#lib/harness";

  let { onModels }: { onModels: () => void } = $props();

  const THEME_MODES: readonly ThemeMode[] = ["system", "light", "dark"];
  const isMac = globalThis.navigator?.platform?.startsWith("Mac") ?? false;
  const mod = $derived(isMac ? "⌘" : `${t("palette.ctrl")}+`);

  let harnesses = $state<HarnessInfo[] | null>(null);
  let readiness = $state<Record<string, Readiness | null>>({});
  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
  let hooks = $state(hooksConsent());
  let details = $state<EccStatus | null>(null);
  let accounts = $state<Standing[]>([]);
  const retired = $derived(accounts.some(maybeRetired));
  const risky = $derived(accounts.some(maySuspend));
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
    // Nur ein Hinweis: Ohne Auskunft bleibt er weg.
    accounts = await logins.view().catch(() => []);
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

  async function pickParent() {
    const chosen = await open({ directory: true, defaultPath: prefs.projectParent || undefined });
    if (typeof chosen === "string") prefs.setProjectParent(chosen);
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
  <h1>{t("setup.title")}</h1>
  <div class="actions">
    <button class="ui-btn" onclick={() => onboarding.start()}>{t("onboarding.restart")}</button>
    <button class="ui-btn" onclick={load}>{t("setup.recheck")}</button>
  </div>
</header>
<p class="ui-muted intro">{t("setup.intro")}</p>

{#if error}
  <p class="banner ui-err" role="alert"><Pointed text={error} /></p>
{/if}

<StartCard {onModels} onChanged={load} />

<section class="ui-card list">
  {#if !harnesses}
    <p class="ui-muted">{t("setup.searching")}</p>
  {:else}
    {#each harnesses as h (h.kind)}
      {const r = $derived(readiness[h.kind] ?? null)}
      <div class="row">
        <div class="info">
          <span class="name">{h.label}</span>
          <span class="ui-muted small">{versionLabel(h)}</span>
          {#if compatHint(h)}<span class="ui-muted small">{compatHint(h)}</span>{/if}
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
              {busy === h.kind ? t("setup.settingUp") : t("setup.setupNow")}
            </button>
          {/if}
        {:else}
          <span class="ui-badge ui-neutral">{t("setup.optional")}</span>
        {/if}
      </div>
      {#if r?.state === "blocked"}
        <p class="reason"><Pointed text={said(r.reason)} /></p>
      {:else if r?.state === "per-project"}
        <p class="reason info">{t("setup.perProject", { name: h.label })}</p>
      {/if}
      {#if h.kind === "antigravity" && h.installed && risky}
        <AntigravityRisk />
      {/if}
      {#if h.kind === "gemini" && h.installed && retired}
        <GeminiWayOut installed={harnesses.some((other) => other.kind === "antigravity" && other.installed)} />
      {/if}
    {/each}
  {/if}
</section>

<OwnToolsCard onChanged={load} />

<section class="ui-card option">
  <label>
    <input type="checkbox" bind:checked={hooks} />
    <span>
      <strong>{t("setup.checks")}</strong>
      <span class="ui-muted small block">{t("setup.checksHint")}</span>
    </span>
  </label>
</section>

<ProtectionCard project={workspace.active} />

<CheckLimitCard />

<AwakeCard />

<section class="ui-card option language">
  <div>
    <strong>{t("setup.themeTitle")}</strong>
    <span class="ui-muted small block">{t("setup.themeHint")}</span>
  </div>
  <div class="segmented" role="radiogroup" aria-label={t("setup.themeTitle")}>
    {#each THEME_MODES as m (m)}
      <button
        class={["ui-btn", theme.mode === m && "primary"]}
        role="radio"
        aria-checked={theme.mode === m}
        onclick={() => theme.set(m)}>{t(`setup.theme.${m}`)}</button
      >
    {/each}
  </div>
</section>

<section class="ui-card option language">
  <div>
    <strong>{t("language.title")}</strong>
    <span class="ui-muted small block">{t("language.hint")}</span>
  </div>
  <div class="segmented" role="radiogroup" aria-label={t("language.title")}>
    {#each LOCALES as l (l)}
      <button
        class={["ui-btn", i18n.locale === l && "primary"]}
        role="radio"
        aria-checked={i18n.locale === l}
        lang={l}
        onclick={() => i18n.set(l)}>{t(`language.${l}`)}</button
      >
    {/each}
  </div>
</section>

<section class="ui-card option defaults">
  <div>
    <strong>{t("setup.defaultsTitle")}</strong>
    <span class="ui-muted small block">{t("setup.defaultsHint")}</span>
  </div>
  <div class="default-grid">
    <label class="field">
      <span class="small">{t("setup.defaultAgent")}</span>
      <select
        class="ui-input"
        value={prefs.defaultAgent}
        onchange={(e) => prefs.setDefaultAgent((e.currentTarget as HTMLSelectElement).value as HarnessKind | "")}
      >
        <option value="">{t("setup.defaultAgentAuto")}</option>
        <option value="claude">Claude Code</option>
        <option value="codex">Codex</option>
        <option value="gemini">Gemini CLI</option>
        <option value="antigravity">Antigravity CLI</option>
        <option value="opencode">OpenCode</option>
        <option value="qwen">Qwen Code</option>
        <option value="kimi">Kimi Code</option>
      </select>
    </label>
    <label class="field">
      <span class="small">{t("setup.defaultAutonomy")}</span>
      <select
        class="ui-input"
        value={prefs.defaultAutonomy}
        onchange={(e) => prefs.setDefaultAutonomy((e.currentTarget as HTMLSelectElement).value as DefaultAutonomy)}
      >
        <option value="careful">{t("setup.autonomyCareful")}</option>
        <option value="autonomous">{t("setup.autonomyAutonomous")}</option>
      </select>
    </label>
  </div>
  <div class="field">
    <span class="small">{t("setup.defaultParent")}</span>
    <div class="pick">
      <input
        class="ui-input grow"
        value={prefs.projectParent}
        oninput={(e) => prefs.setProjectParent((e.currentTarget as HTMLInputElement).value)}
        placeholder={t("setup.defaultParentPlaceholder")}
      />
      <button class="ui-btn" onclick={pickParent}>{t("setup.browse")}</button>
    </div>
  </div>
</section>

<section class="ui-card option privacy">
  <strong>{t("setup.privacyTitle")}</strong>
  <p class="ui-muted small" style="margin: 6px 0 0; line-height: 1.5">{t("setup.privacyText")}</p>
</section>

<section class="ui-card option language">
  <div>
    <strong>{t("diagnostics.title")}</strong>
    <span class="ui-muted small block">{t("diagnostics.hint")}</span>
  </div>
  <button class="ui-btn" onclick={() => crashReport.show().catch((err) => (error = String(err)))}>{t("diagnostics.show")}</button>
</section>

<section class="ui-card option language">
  <div>
    <strong>{t("diagnostics.contentTitle")}</strong>
    <span class="ui-muted small block">{t("diagnostics.contentHint")}</span>
  </div>
  <button class="ui-btn" onclick={() => diagnosticsApi.reportContent().catch((err) => (error = String(err)))}>{t("diagnostics.contentReport")}</button>
</section>

<details>
  <summary class="ui-muted">{t("setup.shortcutsTitle")}</summary>
  <dl class="shortcuts">
    <dt><kbd>{mod}K</kbd></dt><dd>{t("setup.shortcutPalette")}</dd>
    <dt><kbd>{mod}S</kbd></dt><dd>{t("setup.shortcutSave")}</dd>
    <dt><kbd>{mod}F</kbd></dt><dd>{t("setup.shortcutFind")}</dd>
    <dt><kbd>{mod}P</kbd></dt><dd>{t("setup.shortcutQuickOpen")}</dd>
    <dt><kbd>Esc</kbd></dt><dd>{t("setup.shortcutClose")}</dd>
  </dl>
</details>

<details ontoggle={(e) => (e.currentTarget as HTMLDetailsElement).open && loadDetails()}>
  <summary class="ui-muted">{t("setup.details")}</summary>
  {#if details}
    <dl>
      <dt>Node.js</dt>
      <dd>{details.node.state === "missing" ? t("setup.notFound") : details.node.version}</dd>
      <dt>ECC</dt>
      <dd>{details.ecc.state === "installed" ? details.ecc.version : details.ecc.state}</dd>
      {#if details.ecc.state === "installed"}
        {#each details.ecc.targets as target (target.adapter_id || target.target)}
          <dt>{target.target}</dt>
          <dd>
            {healthLabel[target.health]}{#each target.issues as issue, i (`${issue.code}:${i}`)}<div class="ui-muted small"><Pointed text={said(issue.message)} /></div>{/each}
          </dd>
        {/each}
      {/if}
    </dl>
  {:else}
    <p class="ui-muted small">{t("common.loading")}</p>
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
  .reason { margin: 0 0 12px; color: var(--err-fg); font-size: 13px; }
  .reason.info { color: var(--text-muted); }
  .option { margin-top: 16px; padding: 14px 16px; }
  .option label { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; }
  .defaults { display: grid; gap: 12px; }
  .default-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 12px; }
  .defaults .field { display: flex; flex-direction: column; gap: 4px; align-items: stretch; cursor: default; }
  .pick { display: flex; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  .language { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .segmented { display: flex; gap: 6px; }
  details { margin-top: 16px; }
  summary { cursor: pointer; font-size: 13px; }
  dl { display: grid; grid-template-columns: 120px 1fr; gap: 6px; margin: 12px 0 0; font-size: 13px; }
  dl.shortcuts { grid-template-columns: 100px 1fr; }
  kbd { font: inherit; font-size: 11px; padding: 2px 6px; border: 1px solid #e4e4e7; border-radius: 5px; }
  dt { color: var(--text-muted); }
  dd { margin: 0; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .row { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) kbd { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .row { border-color: #27272a; }
  :global(:root[data-theme="dark"]) kbd { border-color: #27272a; }
</style>
