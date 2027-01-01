<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import StartCard from "#lib/components/StartCard.svelte";
  import { invoke } from "#lib/tauri";
  import { trapFocus } from "#lib/focusTrap";
  import { HOOKS_KEY, hooksConsent, versionLabel, type HarnessInfo, type HarnessKind, type Readiness } from "#lib/harness";
  import { LOCALES, i18n, t, type MessageKey, said } from "#lib/i18n/index.svelte";
  import { STEPS, onboarding } from "#lib/onboarding.svelte";
  import { prefs } from "#lib/prefs.svelte";
  import { workspace } from "#lib/projects.svelte";

  type Target = "Mein Produkt" | "Neues Projekt" | "Dienste" | "Modelle" | "Handy";
  let { onNavigate }: { onNavigate: (section: Target) => void } = $props();

  const isMac = globalThis.navigator?.platform?.startsWith("Mac") ?? false;

  let harnesses = $state<HarnessInfo[] | null>(null);
  let readiness = $state<Record<string, Readiness | null>>({});
  let busy = $state(false);
  let error = $state<string | null>(null);
  let hooks = $state(hooksConsent());
  let added = $state<string | null>(null);
  let dialog = $state<HTMLElement | null>(null);

  const installed = $derived(harnesses?.filter((h) => h.installed) ?? []);
  const pending = $derived(
    installed.filter((h) => readiness[h.kind]?.state === "needs-setup" && h.setup_scope === "home"),
  );
  const readyCount = $derived(
    installed.filter((h) => ["ready", "per-project"].includes(readiness[h.kind]?.state ?? "")).length,
  );

  async function loadAgents() {
    error = null;
    harnesses = null;
    try {
      const list = await invoke<HarnessInfo[]>("harnesses");
      harnesses = list;
      await Promise.all(
        list
          .filter((h) => h.installed)
          .map(async (h) => {
            readiness[h.kind] = null;
            readiness[h.kind] = await invoke<Readiness>("setup_check", { harness: h.kind, workdir: null });
          }),
      );
    } catch (err) {
      error = String(err);
      harnesses ??= [];
    }
  }

  async function setupAll() {
    busy = true;
    error = null;
    try {
      for (const h of pending) {
        readiness[h.kind] = await invoke<Readiness>("setup_prepare", { harness: h.kind as HarnessKind, workdir: null, hooks });
      }
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  function badge(r: Readiness | null | undefined): { key: MessageKey; tone: string } {
    if (!r) return { key: "onboarding.agents.checking", tone: "ui-neutral" };
    switch (r.state) {
      case "ready":
        return { key: "onboarding.agents.ready", tone: "ui-ok" };
      case "needs-setup":
        return { key: "onboarding.agents.needsSetup", tone: "ui-warn" };
      case "blocked":
        return { key: "onboarding.agents.blocked", tone: "ui-err" };
      case "per-project":
        return { key: "onboarding.agents.perProject", tone: "ui-neutral" };
    }
  }

  async function addFolder() {
    error = null;
    try {
      const entry = await workspace.addFromDialog();
      if (entry) {
        added = entry.name;
        onboarding.next();
      }
    } catch (err) {
      error = String(err);
    }
  }

  function go(section: Target) {
    onboarding.finish();
    onNavigate(section);
  }

  function startIdea() {
    prefs.setSimple(true);
    go("Mein Produkt");
  }

  $effect(() => {
    globalThis.localStorage?.setItem(HOOKS_KEY, String(hooks));
  });

  $effect(() => {
    if (onboarding.step === "agents" && harnesses === null) loadAgents();
  });

  $effect(() => {
    if (dialog) return trapFocus(dialog, () => onboarding.finish());
  });

  // Fokus beim Schrittwechsel auf die Überschrift, damit Tastatur und
  // Bildschirmleser mitkommen.
  $effect(() => {
    void onboarding.step;
    dialog?.querySelector<HTMLElement>("h1")?.focus();
  });

  const stepIndex = $derived(STEPS.indexOf(onboarding.step));
</script>

<div class="overlay">
  <div class="dialog ui-card" role="dialog" aria-modal="true" aria-label={t("onboarding.label")} bind:this={dialog}>
    <div class="top">
      <div class="dots" role="img" aria-label={t("onboarding.step", { n: stepIndex + 1, total: STEPS.length })}>
        {#each STEPS as s, i (s)}<span class={{ on: i <= stepIndex }}></span>{/each}
      </div>
      {#if onboarding.step !== "done"}
        <button class="link" onclick={() => onboarding.finish()}>{t("onboarding.skip")}</button>
      {/if}
    </div>

    {#if error}<p class="banner ui-err" role="alert"><Pointed text={error} /></p>{/if}

    {#if onboarding.step === "language"}
      <img src="/favicon.svg" alt="" width="44" height="44" />
      <h1 tabindex="-1">{t("onboarding.language.title")}</h1>
      <p class="ui-muted">{t("onboarding.language.text")}</p>
      <p class="question">{t("onboarding.language.choose")}</p>
      <div class="choices two" role="radiogroup" aria-label={t("language.title")}>
        {#each LOCALES as l (l)}
          <button
            class={["choice", i18n.locale === l && "selected"]}
            role="radio"
            aria-checked={i18n.locale === l}
            lang={l}
            onclick={() => i18n.set(l)}
          >
            <strong>{t(`language.${l}`)}</strong>
          </button>
        {/each}
      </div>
    {:else if onboarding.step === "agents"}
      <h1 tabindex="-1">{t("onboarding.agents.title")}</h1>
      <p class="ui-muted">{t("onboarding.agents.text")}</p>
      <StartCard onModels={() => go("Modelle")} onChanged={loadAgents} />
      {#if harnesses === null || installed.length > 0}
      <div class="list">
        {#if harnesses === null}
          <p class="ui-muted">{t("onboarding.agents.searching")}</p>
        {:else}
          {#each installed as h (h.kind)}
            {const r = $derived(readiness[h.kind])}
            {const b = $derived(badge(r))}
            <div class="row">
              <div class="info">
                <span class="name">{h.label}</span>
                <span class="ui-muted small">{versionLabel(h)}</span>
              </div>
              <span class="ui-badge {b.tone}">{t(b.key)}</span>
            </div>
            {#if r?.state === "blocked"}<p class="reason"><Pointed text={said(r.reason)} /></p>{/if}
          {/each}
        {/if}
      </div>
      <div class="agent-actions">
        {#if harnesses}
          <span class="ui-muted small">{t("onboarding.agents.found", { count: readyCount })}</span>
        {/if}
        <span class="spacer"></span>
        <button class="ui-btn" onclick={loadAgents} disabled={busy || harnesses === null}>{t("onboarding.agents.recheck")}</button>
        {#if pending.length}
          <button class="ui-btn primary" onclick={setupAll} disabled={busy}>
            {busy ? t("onboarding.agents.settingUp") : t("onboarding.agents.setupAll")}
          </button>
        {/if}
      </div>
      {/if}
      <label class="option">
        <input type="checkbox" bind:checked={hooks} />
        <span>
          <strong>{t("onboarding.agents.checks")}</strong>
          <span class="ui-muted small block">{t("onboarding.agents.checksHint")}</span>
        </span>
      </label>
    {:else if onboarding.step === "project"}
      <h1 tabindex="-1">{t("onboarding.project.title")}</h1>
      <p class="ui-muted">{t("onboarding.project.text")}</p>
      <div class="choices">
        <button class="choice idea" onclick={startIdea}>
          <strong>{t("onboarding.project.idea")}</strong>
          <span class="ui-muted small">{t("onboarding.project.ideaHint")}</span>
        </button>
        <button class="choice" onclick={addFolder}>
          <strong>{t("onboarding.project.add")}</strong>
          <span class="ui-muted small">{t("onboarding.project.addHint")}</span>
        </button>
        <button class="choice" onclick={() => go("Neues Projekt")}>
          <strong>{t("onboarding.project.new")}</strong>
          <span class="ui-muted small">{t("onboarding.project.newHint")}</span>
        </button>
      </div>
    {:else}
      <h1 tabindex="-1">{t("onboarding.done.title")}</h1>
      {#if added}<p class="added">{t("onboarding.project.added", { name: added })}</p>{/if}
      <p class="ui-muted">{t("onboarding.done.text")}</p>
      <div class="choices">
        <button class="choice" onclick={() => go("Dienste")}>
          <strong>{t("onboarding.done.forges")}</strong>
          <span class="ui-muted small">{t("onboarding.done.forgesHint")}</span>
        </button>
        <button class="choice" onclick={() => go("Modelle")}>
          <strong>{t("onboarding.done.models")}</strong>
          <span class="ui-muted small">{t("onboarding.done.modelsHint")}</span>
        </button>
        <button class="choice" onclick={() => go("Handy")}>
          <strong>{t("onboarding.done.companion")}</strong>
          <span class="ui-muted small">{t("onboarding.done.companionHint")}</span>
        </button>
      </div>
      <p class="ui-muted small tip">
        {t("onboarding.done.tip", { shortcut: isMac ? "⌘K" : `${t("palette.ctrl")}+K` })}
      </p>
    {/if}

    <div class="nav">
      {#if stepIndex > 0}
        <button class="ui-btn" onclick={() => onboarding.back()}>{t("onboarding.back")}</button>
      {/if}
      <span class="spacer"></span>
      {#if onboarding.step === "done"}
        <button class="ui-btn primary" onclick={() => onboarding.finish()}>{t("onboarding.done.start")}</button>
      {:else if onboarding.step === "project"}
        <button class="ui-btn" onclick={() => onboarding.next()}>{t("onboarding.later")}</button>
      {:else}
        <button class="ui-btn primary" onclick={() => onboarding.next()}>{t("onboarding.next")}</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .overlay {
    position: fixed; inset: 0; z-index: 90; display: grid; place-items: center; padding: 24px;
    background: rgba(250, 250, 250, 0.92); backdrop-filter: blur(6px);
  }
  .dialog { width: min(560px, 100%); max-height: calc(100vh - 48px); overflow-y: auto; box-sizing: border-box; padding: 28px; box-shadow: 0 24px 60px rgba(0, 0, 0, 0.1); }
  .top { display: flex; justify-content: space-between; align-items: center; margin-bottom: 20px; }
  .dots { display: flex; gap: 6px; }
  .dots span { width: 22px; height: 4px; border-radius: 2px; background: #e4e4e7; }
  .dots span.on { background: #18181b; }
  .link { font: inherit; font-size: 13px; background: none; border: none; color: var(--text-muted); cursor: pointer; padding: 4px; }
  h1 { font-size: 22px; margin: 12px 0 6px; outline: none; }
  .question { font-weight: 500; margin: 20px 0 10px; }
  .choices { display: grid; gap: 10px; margin-top: 16px; }
  .choices.two { grid-template-columns: 1fr 1fr; margin-top: 0; }
  .choice {
    font: inherit; color: inherit; text-align: left; display: flex; flex-direction: column; gap: 3px;
    padding: 14px 16px; border: 1px solid #e4e4e7; border-radius: 10px; background: transparent; cursor: pointer;
  }
  .choice:hover { border-color: #a1a1aa; }
  .choice.selected { border-color: #18181b; box-shadow: inset 0 0 0 1px #18181b; }
  .choice.idea { border-color: var(--accent); background: var(--accent-soft); }
  .list { margin-top: 16px; border: 1px solid #f4f4f5; border-radius: 10px; padding: 2px 14px; }
  .row { display: flex; align-items: center; gap: 12px; padding: 10px 0; border-bottom: 1px solid #f4f4f5; }
  .row:last-of-type { border-bottom: none; }
  .info { flex: 1; display: flex; flex-direction: column; }
  .name { font-weight: 500; }
  .reason { margin: 0 0 10px; color: var(--err-fg); font-size: 13px; }
  .agent-actions { display: flex; align-items: center; gap: 8px; margin-top: 12px; }
  .option { display: flex; gap: 10px; align-items: flex-start; margin-top: 18px; cursor: pointer; }
  .small { font-size: 12px; }
  .block { display: block; margin-top: 2px; }
  .added { color: var(--ok-fg); font-weight: 500; margin: 0 0 4px; }
  .tip { margin-top: 16px; }
  .banner { padding: 10px 14px; border-radius: 8px; white-space: pre-wrap; }
  .nav { display: flex; gap: 8px; margin-top: 24px; }
  .spacer { flex: 1; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .overlay { background: rgba(9, 9, 11, 0.92); }
    :global(:root:not([data-theme="light"])) .dots span { background: #3f3f46; }
    :global(:root:not([data-theme="light"])) .dots span.on, :global(:root:not([data-theme="light"])) .choice.selected { background: #fafafa; border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .choice.selected { background: transparent; box-shadow: inset 0 0 0 1px #fafafa; }
    :global(:root:not([data-theme="light"])) .choice, :global(:root:not([data-theme="light"])) .list, :global(:root:not([data-theme="light"])) .row { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .overlay { background: rgba(9, 9, 11, 0.92); }
  :global(:root[data-theme="dark"]) .dots span { background: #3f3f46; }
  :global(:root[data-theme="dark"]) .dots span.on, :global(:root[data-theme="dark"]) .choice.selected { background: #fafafa; border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .choice.selected { background: transparent; box-shadow: inset 0 0 0 1px #fafafa; }
  :global(:root[data-theme="dark"]) .choice, :global(:root[data-theme="dark"]) .list, :global(:root[data-theme="dark"]) .row { border-color: #27272a; }
</style>
