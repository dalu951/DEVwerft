<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import StylePicker from "#lib/components/design/StylePicker.svelte";
  import type { DesignChoice } from "#lib/design";
  import { open } from "@tauri-apps/plugin-dialog";
  import { invoke } from "@tauri-apps/api/core";
  import { AttachmentDraft } from "#lib/attachments.svelte";
  import Attachments from "#lib/components/Attachments.svelte";
  import { hooksConsent, type HarnessInfo, type HarnessKind } from "#lib/harness";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { journeyApi, suggestName } from "#lib/journey";
  import { prefs } from "#lib/prefs.svelte";
  import { nameProblem, project as projects } from "#lib/project";
  import { workspace, type ProjectView } from "#lib/projects.svelte";

  let {
    project,
    onStarted,
    onNavigate,
  }: {
    project: ProjectView | null;
    onStarted: () => void;
    onNavigate: (section: "Einrichtung") => void;
  } = $props();

  let idea = $state("");
  const attached = new AttachmentDraft();
  let typedName = $state<string | null>(null);
  let parent = $state(prefs.projectParent);
  let here = $state(false);
  let design = $state<DesignChoice | null>(null);
  let trust = $state(false);
  let agents = $state<HarnessInfo[] | null>(null);
  let harness = $state<HarnessKind | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  // Schon angelegt, aber der Start schlug fehl: nicht noch einmal anlegen.
  let created = $state<string | null>(null);

  const name = $derived(typedName ?? suggestName(idea));
  const problem = $derived(here ? null : nameProblem(name));
  const ready = $derived(
    !busy && attached.pending === 0 && idea.trim() !== "" && harness !== null && (here || (name.trim() !== "" && !problem && parent.trim() !== "")),
  );

  $effect(() => {
    if (!prefs.projectParent) projects.defaultParent().then((p) => (parent ||= p ?? "")).catch(() => {});
    Promise.all([journeyApi.agents(), invoke<HarnessInfo[]>("harnesses")])
      .then(([kinds, all]) => {
        const list = all.filter((a) => kinds.includes(a.kind));
        agents = list;
        harness = list.find((a) => a.kind === prefs.defaultAgent)?.kind ?? list[0]?.kind ?? null;
      })
      .catch((err) => {
        agents = [];
        error = String(err);
      });
  });

  async function pick() {
    const chosen = await open({ directory: true, defaultPath: parent || undefined });
    if (typeof chosen === "string") parent = chosen;
  }

  async function start(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || !harness) return;
    busy = true;
    error = null;
    try {
      let path = project?.path;
      let label = project?.name ?? name.trim();
      if (!here || !path) {
        label = name.trim();
        created ??= (await projects.create("app", parent, label, "blank", design)).path;
        path = created;
        prefs.setProjectParent(parent);
      }
      await journeyApi.start({ project: path, name: label, idea, harness, language: i18n.locale, trust, hooks: hooksConsent() }, attached.selection());
      // Wechselt das Projekt, baut sich die Ansicht mit dem neuen Stand neu auf.
      if (path !== project?.path) await workspace.add(path, label);
      onStarted();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

<form class="new" onsubmit={start}>
  <h1>{t("journey.new.title")}</h1>
  <p class="ui-muted intro">{t("journey.new.intro")}</p>

  {#if error}<p class="notice error" role="alert">{error}</p>{/if}

  <Attachments draft={attached} {harness} disabled={busy}>
  <Dictate bind:value={idea} disabled={busy}>
  <label class="idea">
    <span class="sr">{t("journey.new.idea")}</span>
    <textarea bind:value={idea} rows="4" placeholder={t("journey.new.placeholder")} disabled={busy}></textarea>
  </label>
  </Dictate>
  </Attachments>

  {#if project}
    <fieldset>
      <legend>{t("journey.new.where")}</legend>
      <label><input type="radio" bind:group={here} value={false} disabled={busy} /> {t("journey.new.own")}</label>
      <label><input type="radio" bind:group={here} value={true} disabled={busy} /> {t("journey.new.here", { name: project.name })}</label>
    </fieldset>
  {/if}

  {#if !here}
    <label class="field">
      <span>{t("journey.new.name")}</span>
      <input type="text" value={name} oninput={(e) => (typedName = e.currentTarget.value)} disabled={busy || !!created} />
    </label>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <section class="look">
      <h2>{t("design.pickTitle")}</h2>
      <p class="ui-muted">{t("design.pickHint")}</p>
      <StylePicker bind:value={design} label={t("design.pickTitle")} />
    </section>
  {/if}

  {#if agents?.length === 0}
    <div class="notice warn">
      {t("journey.new.noAgent")}
      <button type="button" class="ui-btn" onclick={() => onNavigate("Einrichtung")}>{t("journey.toSetup")}</button>
    </div>
  {/if}

  <details>
    <summary>{t("journey.new.options")}</summary>
    <div class="options">
      {#if !here}
        <div class="field">
          <label for="journey-folder">{t("journey.new.folder")}</label>
          <input id="journey-folder" type="text" bind:value={parent} disabled={busy || !!created} />
          <button type="button" class="ui-btn" onclick={pick} disabled={busy || !!created}>{t("journey.new.pick")}</button>
        </div>
      {/if}
      <label class="field">
        <span>{t("journey.new.agent")}</span>
        <select bind:value={harness} disabled={busy}>
          {#each agents ?? [] as agent (agent.kind)}<option value={agent.kind}>{agent.label}</option>{/each}
        </select>
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={trust} disabled={busy} />
        <span>{t("journey.new.trust")}<small class="ui-muted">{t("journey.new.trustHint")}</small></span>
      </label>
    </div>
  </details>

  <div class="go">
    <button class="ui-btn primary big" disabled={!ready}>{t(busy ? "journey.new.starting" : "journey.new.start")}</button>
    <p class="ui-muted">{t("journey.new.promise")}</p>
  </div>
</form>

<style>
  .new { max-width: 680px; margin: 24px auto; display: flex; flex-direction: column; gap: 16px; }
  h1 { font-size: 28px; margin: 0; }
  .intro { margin: 0; font-size: 15px; line-height: 1.6; }
  .idea textarea { font-size: 16px; line-height: 1.6; padding: 14px 16px; border-radius: 12px; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  fieldset { border: 0; padding: 0; margin: 0; display: flex; flex-wrap: wrap; gap: 8px 20px; }
  legend { font-weight: 500; margin-bottom: 8px; padding: 0; }
  .field { display: flex; align-items: center; gap: 10px; }
  .field > :first-child { min-width: 80px; font-weight: 500; }
  .field input, .field select { flex: 1; min-width: 0; }
  .problem { color: var(--err-fg); margin: 0; }
  .look h2 { font-size: 15px; margin: 0; }
  .look p { margin: 4px 0 12px; font-size: 13px; }
  summary { cursor: pointer; color: var(--text-muted); }
  .options { display: flex; flex-direction: column; gap: 12px; padding-top: 14px; }
  .check { display: flex; gap: 10px; align-items: flex-start; }
  small { display: block; margin-top: 2px; }
  .go { display: flex; align-items: center; gap: 18px; }
  .go p { margin: 0; font-size: 13px; line-height: 1.5; }
  .big { font-size: 16px; padding: 11px 24px; font-weight: 500; }
  .notice { margin: 0; }
  .notice.warn { background: var(--warn-bg); color: var(--warn-fg); display: flex; align-items: center; gap: 14px; }
</style>
