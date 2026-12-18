<script lang="ts">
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

  const kinds: { id: ProjectKind; title: string; text: string; icon: string }[] = [
    {
      id: "app",
      title: "App oder Website",
      text: "Ein leeres Projekt mit Git. Der Agent baut es in der ersten Sitzung nach deinen Wünschen auf.",
      icon: "◧",
    },
    {
      id: "game",
      title: "Spiel",
      text: "Startet mit einem kompletten Spielstudio: Spielidee, Design, Prototyp, Playtests und Build.",
      icon: "◆",
    },
  ];
</script>

<header>
  <h1>Neues Projekt</h1>
</header>
<p class="ui-muted intro">Leg ein Projekt an. Devwerft richtet Git und die Arbeitsweise des Agenten gleich mit ein.</p>

{#if error}
  <p class="banner ui-err" role="alert">{error}</p>
{/if}

{#if created}
  <section class="ui-card done" aria-live="polite">
    <div class="done-icon" aria-hidden="true">✓</div>
    <h2>{created.kind === "game" ? "Dein Spielprojekt ist bereit" : "Dein Projekt ist bereit"}</h2>
    <p class="ui-muted path">{created.path}</p>
    {#if created.kind === "game"}
      <p class="hint">
        Beschreib in der ersten Sitzung einfach deine Spielidee, zum Beispiel „Mach mir ein Spiel, in dem …“.
        Das Spielstudio fragt nach und baut einen ersten Prototyp.
      </p>
    {/if}
    <div class="actions">
      <button class="ui-btn" onclick={again}>Weiteres Projekt</button>
      <button class="ui-btn primary" onclick={() => onStartSession(created!.path)}>Erste Sitzung starten</button>
    </div>
  </section>
{:else}
  <section class="ui-card form-card">
    <label class="field">
      <span class="label">Name</span>
      <input class="ui-input" bind:value={name} placeholder={kind === "game" ? "Sternenjäger" : "Mein Projekt"} />
      {#if problem}<span class="field-error">{problem}</span>{/if}
    </label>

    <div class="field" role="radiogroup" aria-label="Art des Projekts">
      <span class="label">Was baust du?</span>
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
      <span class="label">Speicherort</span>
      <div class="pick">
        <input class="ui-input grow" bind:value={parent} placeholder="Ordner wählen" />
        <button class="ui-btn" onclick={pickParent}>Durchsuchen</button>
      </div>
      {#if name.trim() && !problem && parent.trim()}
        <span class="ui-muted small">Wird angelegt unter {joinPath(parent, name)}</span>
      {/if}
    </div>

    {#if kind === "game"}
      <div class="field">
        <span class="label">Was das Spielstudio braucht</span>
        <div class="prereqs">
          {#if !report}
            <p class="ui-muted small pad">Prüfe dein System …</p>
          {:else}
            {#each report.items as item}
              <div class="prereq">
                <span class="status" class:ok={item.found} aria-hidden="true">{item.found ? "✓" : "!"}</span>
                <span class="info">
                  <span>{item.label}</span>
                  <span class="ui-muted small">{item.found ? (item.detail ?? "vorhanden") : item.purpose}</span>
                </span>
                <span class="ui-badge {item.found ? 'ui-ok' : 'ui-warn'}">{item.found ? "Vorhanden" : "Fehlt"}</span>
              </div>
            {/each}
          {/if}
        </div>
        {#if report && missing.length > 0}
          {#if report.plan.kind === "automatic"}
            <div class="install">
              <span class="ui-muted small">
                Devwerft kann {missing.length === 1 ? "das" : "alles"} mit {report.plan.manager} nachinstallieren.
                Dein System fragt dabei eventuell nach deinem Passwort.
              </span>
              <button class="ui-btn" disabled={installing} onclick={install}>
                {installing ? "Installiere …" : "Fehlendes installieren"}
              </button>
            </div>
          {:else if report.plan.kind === "manual"}
            <div class="install column">
              <span class="ui-muted small">Bitte installiere selbst und prüfe dann erneut:</span>
              <ul class="hints">
                {#each report.plan.hints as hint}<li>{hint}</li>{/each}
              </ul>
              <button class="ui-btn" disabled={checking} onclick={checkPrerequisites}>Erneut prüfen</button>
            </div>
          {/if}
          {#if !gitMissing}
            <span class="ui-muted small">
              Du kannst trotzdem anlegen. Ohne die fehlenden Werkzeuge laufen manche Prüfungen des Spielstudios nicht.
            </span>
          {/if}
        {/if}
        {#if hasClaude === false}
          <p class="note ui-warn">
            Das Spielstudio ist für Claude Code gebaut. Mit anderen Agenten fehlen seine Spezial-Werkzeuge, Grundfunktionen
            gehen aber.
          </p>
        {/if}
      </div>
    {/if}

    <div class="actions">
      <button class="ui-btn primary" disabled={!canCreate} onclick={create}>
        {creating ? (kind === "game" ? "Lade Spielstudio …" : "Lege an …") : "Projekt anlegen"}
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
