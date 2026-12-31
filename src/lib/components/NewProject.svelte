<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import { invoke } from "#lib/tauri";
  import { open } from "@tauri-apps/plugin-dialog";
  import StylePicker from "#lib/components/design/StylePicker.svelte";
  import type { DesignChoice } from "#lib/design";
  import type { HarnessInfo } from "#lib/harness";
  import {
    joinPath,
    nameProblem,
    project,
    type CreatedProject,
    type ProjectKind,
    type PrerequisiteReport,
    type StarterInfo,
    type StarterTemplate,
  } from "#lib/project";
  import { prefs } from "#lib/prefs.svelte";

  let {
    onStartSession,
    onCreated,
    onOpenSection,
  }: {
    onStartSession: (path: string) => void;
    onCreated?: (path: string) => void;
    onOpenSection?: (path: string, section: "Dateien" | "Roadmap") => void;
  } = $props();

  let kind = $state<ProjectKind>("app");
  let starter = $state<StarterTemplate>("blank");
  let design = $state<DesignChoice | null>(null);
  let starters = $state<StarterInfo[]>([]);
  let name = $state("");
  let parent = $state(prefs.projectParent);
  let report = $state<PrerequisiteReport | null>(null);
  let hasClaude = $state<boolean | null>(null);
  let checking = $state(false);
  let installing = $state(false);
  let creating = $state(false);
  let created = $state<CreatedProject | null>(null);
  let error = $state<string | null>(null);

  const withDesign = $derived(kind === "app" && (starters.find((s) => s.id === starter)?.has_ui ?? false));
  const problem = $derived(nameProblem(name));
  const missing = $derived(report?.items.filter((p) => !p.found) ?? []);
  const gitMissing = $derived(report?.items.some((p) => p.tool === "git" && !p.found) ?? true);
  const canCreate = $derived(
    !creating &&
      name.trim() !== "" &&
      problem === null &&
      parent.trim() !== "" &&
      (kind === "app" || (report !== null && !gitMissing)),
  );

  project.starters().then((list) => (starters = list)).catch(() => {});

  $effect(() => {
    if (!parent) project.defaultParent().then((p) => (parent ||= p ?? ""));
  });

  $effect(() => {
    if (kind === "game" && report === null && !checking) checkPrerequisites();
  });

  async function checkPrerequisites() {
    checking = true;
    error = null;
    try {
      report = await project.prerequisites();
      const harnesses = await invoke<HarnessInfo[]>("harnesses");
      hasClaude = harnesses.some((h) => h.kind === "claude" && h.installed);
    } catch (err) {
      error = String(err);
    } finally {
      checking = false;
    }
  }

  async function install() {
    installing = true;
    error = null;
    try {
      report = await project.installPrerequisites();
    } catch (err) {
      error = String(err);
      report = await project.prerequisites().catch(() => report);
    } finally {
      installing = false;
    }
  }

  async function pickParent() {
    const chosen = await open({ directory: true, defaultPath: parent || undefined });
    if (typeof chosen === "string") parent = chosen;
  }

  async function create() {
    creating = true;
    error = null;
    try {
      created = await project.create(kind, parent, name, kind === "app" ? starter : "blank", withDesign ? design : null);
      // Gleich in die Projektliste aufnehmen und wählen (ADR-0016).
      onCreated?.(created.path);
      prefs.setProjectParent(parent);
    } catch (err) {
      error = String(err);
    } finally {
      creating = false;
    }
  }

  function again() {
    created = null;
    name = "";
  }

  const kinds = $derived<{ id: ProjectKind; title: string; text: string; icon: string }[]>([
    { id: "app", title: t("newProject.kind.app"), text: t("newProject.kind.appText"), icon: "◧" },
    { id: "game", title: t("newProject.kind.game"), text: t("newProject.kind.gameText"), icon: "◆" },
  ]);
</script>

<header>
  <h1>{t("newProject.title")}</h1>
</header>
<p class="ui-muted intro">{t("newProject.intro")}</p>

{#if error}
  <p class="banner ui-err" role="alert"><Pointed text={error} /></p>
{/if}

{#if created}
  <section class="ui-card done" aria-live="polite">
    <div class="done-icon" aria-hidden="true">✓</div>
    <h2>{created.kind === "game" ? t("newProject.readyGame") : t("newProject.ready")}</h2>
    <p class="ui-muted path">{created.path}</p>
    {#if created.kind === "game"}
      <p class="hint">{t("newProject.gameHint")}</p>
    {/if}
    <div class="actions wrap">
      <button class="ui-btn" onclick={again}>{t("newProject.another")}</button>
      {#if onOpenSection}
        <button class="ui-btn" onclick={() => onOpenSection(created!.path, "Dateien")}>{t("newProject.openFiles")}</button>
        <button class="ui-btn" onclick={() => onOpenSection(created!.path, "Roadmap")}>{t("newProject.openRoadmap")}</button>
      {/if}
      <button class="ui-btn primary" onclick={() => onStartSession(created!.path)}>{t("newProject.firstSession")}</button>
    </div>
  </section>
{:else}
  <section class="ui-card form-card">
    <label class="field">
      <span class="label">{t("newProject.name")}</span>
      <input class="ui-input" bind:value={name} placeholder={kind === "game" ? t("newProject.placeholderGame") : t("newProject.placeholder")} />
      {#if problem}<span class="field-error">{problem}</span>{/if}
    </label>

    <div class="field" role="radiogroup" aria-label={t("newProject.kindLabel")}>
      <span class="label">{t("newProject.what")}</span>
      {#each kinds as k (k.id)}
        <button
          type="button"
          role="radio"
          aria-checked={kind === k.id}
          class={["option", kind === k.id && "selected"]}
          onclick={() => (kind = k.id)}
        >
          <span class="option-icon" aria-hidden="true">{k.icon}</span>
          <span class="option-text">
            <strong>{k.title}</strong>
            <span class="ui-muted small">{k.text}</span>
          </span>
        </button>
      {/each}
    </div>

    {#if kind === "app" && starters.length > 0}
      <div class="field" role="radiogroup" aria-label={t("newProject.starter")}>
        <span class="label">{t("newProject.starter")}</span>
        <span class="ui-muted small">{t("newProject.starterHint")}</span>
        <div class="starter-grid">
          {#each starters as s (s.id)}
            <button
              type="button"
              role="radio"
              aria-checked={starter === s.id}
              class={["starter-card", starter === s.id && "selected"]}
              onclick={() => (starter = s.id)}
            >
              <div class="starter-top">
                <strong>{said(s.label)}</strong>
                <span class="ui-badge ui-neutral">{s.stack}</span>
              </div>
              <span class="ui-muted small">{said(s.summary)}</span>
              <span class="ui-muted tiny">{t("newProject.starterFiles", { files: s.files.join(", ") })}</span>
            </button>
          {/each}
        </div>
      </div>
    {/if}

    {#if withDesign}
      <div class="field">
        <span class="label">{t("design.pickTitle")}</span>
        <span class="ui-muted small">{t("design.pickHint")}</span>
        <StylePicker bind:value={design} label={t("design.pickTitle")} />
      </div>
    {/if}

    <div class="field">
      <span class="label">{t("newProject.location")}</span>
      <div class="pick">
        <input class="ui-input grow" bind:value={parent} placeholder={t("newProject.chooseFolder")} />
        <button class="ui-btn" onclick={pickParent}>{t("newProject.browse")}</button>
      </div>
      {#if name.trim() && !problem && parent.trim()}
        <span class="ui-muted small">{t("newProject.createdAt", { path: joinPath(parent, name) })}</span>
      {/if}
    </div>

    {#if kind === "game"}
      <div class="field">
        <span class="label">{t("newProject.needs")}</span>
        <div class="prereqs">
          {#if !report}
            <p class="ui-muted small pad">{t("newProject.checking")}</p>
          {:else}
            {#each report.items as item (item.tool)}
              <div class="prereq">
                <span class={["status", item.found && "ok"]} aria-hidden="true">{item.found ? "✓" : "!"}</span>
                <span class="info">
                  <span>{item.label}</span>
                  <span class="ui-muted small">{item.found ? (item.detail ?? t("newProject.present")) : item.purpose}</span>
                </span>
                <span class="ui-badge {item.found ? 'ui-ok' : 'ui-warn'}">{item.found ? t("newProject.found") : t("newProject.missing")}</span>
              </div>
            {/each}
          {/if}
        </div>
        {#if report && missing.length > 0}
          {#if report.plan.kind === "automatic"}
            <div class="install">
              <span class="ui-muted small">
                {t("newProject.canInstall", { count: missing.length, manager: report.plan.manager })}
              </span>
              <button class="ui-btn" disabled={installing} onclick={install}>
                {installing ? t("newProject.installing") : t("newProject.installMissing")}
              </button>
            </div>
          {:else if report.plan.kind === "manual"}
            <div class="install column">
              <span class="ui-muted small">{t("newProject.manual")}</span>
              <ul class="hints">
                {#each report.plan.hints as hint, i (`${i}:${hint}`)}<li>{hint}</li>{/each}
              </ul>
              <button class="ui-btn" disabled={checking} onclick={checkPrerequisites}>{t("newProject.recheck")}</button>
            </div>
          {/if}
          {#if !gitMissing}
            <span class="ui-muted small">
              {t("newProject.anyway")}
            </span>
          {/if}
        {/if}
        {#if hasClaude === false}
          <p class="note ui-warn">
            {t("newProject.claudeOnly")}
          </p>
        {/if}
      </div>
    {/if}

    <div class="actions">
      <button class="ui-btn primary" disabled={!canCreate} onclick={create}>
        {creating ? (kind === "game" ? t("newProject.loadingStudio") : t("newProject.creating")) : t("newProject.create")}
      </button>
    </div>
  </section>
{/if}

<style>
  h1 { font-size: 22px; margin: 0; }
  .intro { margin: 4px 0 16px; }
  .banner { display: block; padding: 10px 14px; border-radius: 8px; margin: 0 0 12px; white-space: pre-wrap; }
  .form-card, .done { max-width: 720px; display: flex; flex-direction: column; gap: 20px; }
  .field { display: flex; flex-direction: column; gap: 8px; }
  .label { font-weight: 500; }
  .field-error { color: var(--err-fg); font-size: 12px; }
  .small { font-size: 12px; }
  .tiny { font-size: 11px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .option {
    all: unset; box-sizing: border-box; display: flex; gap: 14px; align-items: flex-start; padding: 14px 16px;
    border: 1px solid #e4e4e7; border-radius: 10px; cursor: pointer;
  }
  .option:hover, .starter-card:hover { border-color: #a1a1aa; }
  .option.selected, .starter-card.selected { border-color: #18181b; box-shadow: 0 0 0 1px #18181b; }
  .option:focus-visible, .starter-card:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .option-icon {
    flex: none; width: 32px; height: 32px; border-radius: 8px; display: grid; place-items: center;
    background: #f4f4f5; font-size: 16px;
  }
  .selected .option-icon { background: #18181b; color: #fff; }
  .option-text { display: flex; flex-direction: column; gap: 2px; }
  .starter-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 10px; }
  .starter-card {
    all: unset; box-sizing: border-box; display: flex; flex-direction: column; gap: 6px; padding: 12px 14px;
    border: 1px solid #e4e4e7; border-radius: 10px; cursor: pointer;
  }
  .starter-top { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .pick { display: flex; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  .prereqs { border: 1px solid #e4e4e7; border-radius: 10px; padding: 0 14px; }
  .pad { margin: 12px 0; }
  .prereq { display: flex; align-items: center; gap: 12px; padding: 10px 0; border-bottom: 1px solid #f4f4f5; }
  .prereq:last-child { border-bottom: none; }
  .status {
    flex: none; width: 20px; height: 20px; border-radius: 999px; display: grid; place-items: center; font-size: 11px;
    background: var(--warn-bg); color: var(--warn-fg); font-weight: 600;
  }
  .status.ok { background: var(--ok-bg); color: var(--ok-fg); }
  .info { flex: 1; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .install { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .install.column { flex-direction: column; align-items: flex-start; }
  .hints { margin: 0; padding-left: 18px; font-size: 13px; }
  .note { margin: 0; padding: 10px 12px; border-radius: 8px; font-size: 13px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  .actions.wrap { flex-wrap: wrap; }
  .done { align-items: center; text-align: center; padding: 32px; }
  .done h2 { margin: 0; font-size: 18px; }
  .done .actions { justify-content: center; }
  .done-icon {
    width: 44px; height: 44px; border-radius: 999px; display: grid; place-items: center; background: var(--ok-bg);
    color: var(--ok-fg); font-size: 20px; font-weight: 600;
  }
  .path { margin: -12px 0 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; word-break: break-all; }
  .hint { margin: 0; max-width: 460px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .option, :global(:root:not([data-theme="light"])) .starter-card, :global(:root:not([data-theme="light"])) .prereqs { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .option.selected, :global(:root:not([data-theme="light"])) .starter-card.selected { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
    :global(:root:not([data-theme="light"])) .option-icon { background: #27272a; }
    :global(:root:not([data-theme="light"])) .selected .option-icon { background: #fafafa; color: #09090b; }
    :global(:root:not([data-theme="light"])) .prereq { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .option, :global(:root[data-theme="dark"]) .starter-card, :global(:root[data-theme="dark"]) .prereqs { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .option.selected, :global(:root[data-theme="dark"]) .starter-card.selected { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
  :global(:root[data-theme="dark"]) .option-icon { background: #27272a; }
  :global(:root[data-theme="dark"]) .selected .option-icon { background: #fafafa; color: #09090b; }
  :global(:root[data-theme="dark"]) .prereq { border-color: #27272a; }

</style>
