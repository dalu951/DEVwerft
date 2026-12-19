<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import type { HarnessInfo } from "$lib/harness";
  import {
    joinPath,
    nameProblem,
    project,
    type CreatedProject,
    type ProjectKind,
    type PrerequisiteReport,
  } from "$lib/project";

  let {
    onStartSession,
    onCreated,
  }: { onStartSession: (path: string) => void; onCreated?: (path: string) => void } = $props();

  const PARENT_KEY = "devwerft.projectParent";

  let kind = $state<ProjectKind>("app");
  let name = $state("");
  let parent = $state(globalThis.localStorage?.getItem(PARENT_KEY) ?? "");
  let report = $state<PrerequisiteReport | null>(null);
  let hasClaude = $state<boolean | null>(null);
  let checking = $state(false);
  let installing = $state(false);
  let creating = $state(false);
  let created = $state<CreatedProject | null>(null);
  let error = $state<string | null>(null);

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
      created = await project.create(kind, parent, name);
      // Gleich in die Projektliste aufnehmen und wählen (ADR-0016).
      onCreated?.(created.path);
      globalThis.localStorage?.setItem(PARENT_KEY, parent);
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
  <p class="banner ui-err" role="alert">{error}</p>
{/if}

{#if created}
  <section class="ui-card done" aria-live="polite">
    <div class="done-icon" aria-hidden="true">✓</div>
    <h2>{created.kind === "game" ? t("newProject.readyGame") : t("newProject.ready")}</h2>
    <p class="ui-muted path">{created.path}</p>
    {#if created.kind === "game"}
      <p class="hint">{t("newProject.gameHint")}</p>
    {/if}
    <div class="actions">
      <button class="ui-btn" onclick={again}>{t("newProject.another")}</button>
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
      {#each kinds as k}
        <button
          type="button"
          role="radio"
          aria-checked={kind === k.id}
          class="option"
          class:selected={kind === k.id}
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
            {#each report.items as item}
              <div class="prereq">
                <span class="status" class:ok={item.found} aria-hidden="true">{item.found ? "✓" : "!"}</span>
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
                {#each report.plan.hints as hint}<li>{hint}</li>{/each}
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
  .form-card, .done { max-width: 620px; display: flex; flex-direction: column; gap: 20px; }
  .field { display: flex; flex-direction: column; gap: 8px; }
  .label { font-weight: 500; }
  .field-error { color: #b91c1c; font-size: 12px; }
  .small { font-size: 12px; }
  .option {
    all: unset; box-sizing: border-box; display: flex; gap: 14px; align-items: flex-start; padding: 14px 16px;
    border: 1px solid #e4e4e7; border-radius: 10px; cursor: pointer;
  }
  .option:hover { border-color: #a1a1aa; }
  .option.selected { border-color: #18181b; box-shadow: 0 0 0 1px #18181b; }
  .option:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .option-icon {
    flex: none; width: 32px; height: 32px; border-radius: 8px; display: grid; place-items: center;
    background: #f4f4f5; font-size: 16px;
  }
  .selected .option-icon { background: #18181b; color: #fff; }
  .option-text { display: flex; flex-direction: column; gap: 2px; }
  .pick { display: flex; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  .prereqs { border: 1px solid #e4e4e7; border-radius: 10px; padding: 0 14px; }
  .pad { margin: 12px 0; }
  .prereq { display: flex; align-items: center; gap: 12px; padding: 10px 0; border-bottom: 1px solid #f4f4f5; }
  .prereq:last-child { border-bottom: none; }
  .status {
    flex: none; width: 20px; height: 20px; border-radius: 999px; display: grid; place-items: center; font-size: 11px;
    background: #fef9c3; color: #854d0e; font-weight: 600;
  }
  .status.ok { background: #dcfce7; color: #166534; }
  .info { flex: 1; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .install { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .install.column { flex-direction: column; align-items: flex-start; }
  .hints { margin: 0; padding-left: 18px; font-size: 13px; }
  .note { margin: 0; padding: 10px 12px; border-radius: 8px; font-size: 13px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
  .done { align-items: center; text-align: center; padding: 32px; }
  .done h2 { margin: 0; font-size: 18px; }
  .done .actions { justify-content: center; }
  .done-icon {
    width: 44px; height: 44px; border-radius: 999px; display: grid; place-items: center; background: #dcfce7;
    color: #166534; font-size: 20px; font-weight: 600;
  }
  .path { margin: -12px 0 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; word-break: break-all; }
  .hint { margin: 0; max-width: 460px; }
  @media (prefers-color-scheme: dark) {
    .option, .prereqs { border-color: #27272a; }
    .option.selected { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
    .option-icon { background: #27272a; }
    .selected .option-icon { background: #fafafa; color: #09090b; }
    .prereq { border-color: #27272a; }
  }
</style>
