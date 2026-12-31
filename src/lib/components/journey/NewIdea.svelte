<script lang="ts">
  import LowSpace from "#lib/components/LowSpace.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import BringAlong from "#lib/components/journey/BringAlong.svelte";
  import IdeaStarter from "#lib/components/journey/IdeaStarter.svelte";
  import TasteChoice from "#lib/components/journey/TasteChoice.svelte";
  import TasteEditor from "#lib/components/journey/TasteEditor.svelte";
  import TasteOffer from "#lib/components/journey/TasteOffer.svelte";
  import HelperField from "#lib/components/journey/HelperField.svelte";
  import StylePicker from "#lib/components/design/StylePicker.svelte";
  import type { DesignChoice } from "#lib/design";
  import { open } from "@tauri-apps/plugin-dialog";
  import { invoke } from "#lib/tauri";
  import { AttachmentDraft } from "#lib/attachments.svelte";
  import StartCard from "#lib/components/StartCard.svelte";
  import Attachments from "#lib/components/Attachments.svelte";
  import { hooksConsent, type HarnessInfo, type HarnessKind } from "#lib/harness";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { journeyApi, suggestName } from "#lib/journey";
  import { prefs } from "#lib/prefs.svelte";
  import { nameProblem, project as projects } from "#lib/project";
  import { applying, tasteApi, type Liking } from "#lib/taste";
  import { takeoverApi, type Brought } from "#lib/takeover";
  import { workspace, type ProjectView } from "#lib/projects.svelte";

  let {
    project,
    onStarted,
    onNavigate,
  }: {
    project: ProjectView | null;
    onStarted: () => void;
    onNavigate: (section: "Modelle") => void;
  } = $props();

  let idea = $state("");
  const attached = new AttachmentDraft();
  let typedName = $state<string | null>(null);
  let parent = $state(prefs.projectParent);
  let here = $state(false);
  let design = $state<DesignChoice | null>(null);
  let trust = $state(false);
  let agents = $state<HarnessInfo[] | null>(null);
  let picked = $state<HarnessKind | null>(null);
  let helper = $state<HarnessKind | null>(null);
  // Fehlt noch etwas (ADR-0104)? null: wird gerade nachgesehen.
  let equipped = $state<boolean | null>(null);
  let suggested = $state<HarnessKind | null>(null);
  let likings = $state<Liking[]>([]);
  /** Vorlieben, die diesmal nicht gelten sollen. */
  let off = $state<string[]>([]);
  let editing = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  // Schon angelegt, aber der Start schlug fehl: nicht noch einmal anlegen.
  let created = $state<string | null>(null);
  // Etwas Angefangenes statt einer neuen Idee (ADR-0127).
  let bringing = $state(false);
  let brought = $state<Brought | null>(null);
  let copyName = $state("");

  const wanted = $derived(agents?.find((a) => a.kind === (picked ?? prefs.defaultAgent))?.kind ?? null);
  const harness = $derived(wanted ?? agents?.find((a) => a.kind === suggested)?.kind ?? agents?.[0]?.kind ?? null);
  const others = $derived((agents ?? []).map((a) => a.kind).filter((kind) => kind !== harness));
  const name = $derived(typedName ?? suggestName(idea));
  const problem = $derived(here ? null : nameProblem(name));
  const settled = $derived(bringing ? brought !== null : idea.trim() !== "" && (here || (name.trim() !== "" && !problem && parent.trim() !== "")));
  const ready = $derived(
    !busy && attached.pending === 0 && harness !== null && equipped !== false && settled,
  );

  $effect(() => {
    if (!prefs.projectParent) projects.defaultParent().then((p) => (parent ||= p ?? "")).catch(() => {});
    loadAgents();
    tasteApi
      .get(null)
      .then((taste) => (likings = taste.likings))
      .catch((err) => (error = String(err)));
  });

  // Geholt, aber noch nicht begonnen: dort weitermachen, statt neu zu holen.
  $effect(() => {
    const open = project;
    if (!open) return;
    takeoverApi
      .look(open.path)
      .then((found) => {
        if (!found || brought) return;
        bringing = true;
        brought = { path: open.path, found };
        copyName = open.name;
      })
      .catch(() => {});
  });

  async function loadAgents() {
    try {
      const [kinds, all] = await Promise.all([journeyApi.agents(), invoke<HarnessInfo[]>("harnesses")]);
      agents = all.filter((a) => kinds.includes(a.kind));
    } catch (err) {
      agents ??= [];
      error = String(err);
    }
  }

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
      const taste = bringing ? [] : applying(likings, off);
      let label = project?.name ?? name.trim();
      if (bringing) {
        path = brought!.path;
        label = copyName;
        prefs.setProjectParent(parent);
      } else if (!here || !path) {
        label = name.trim();
        const look = design && !created ? await tasteApi.dress($state.snapshot(design) as DesignChoice, taste) : design;
        created ??= (await projects.create("app", parent, label, "blank", look)).path;
        path = created;
        prefs.setProjectParent(parent);
      }
      await journeyApi.start({ project: path, name: label, idea, harness, language: i18n.locale, trust, hooks: hooksConsent(), helper: helper === harness ? null : helper }, attached.selection(), taste);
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
  {#if !bringing}<p class="ui-muted intro">{t("journey.new.intro")}</p>{/if}
  <LowSpace project={here ? project?.path : null} />

  <fieldset>
    <legend>{t("takeover.what")}</legend>
    <label><input type="radio" name="takeover-what" bind:group={bringing} value={false} disabled={busy} /> {t("takeover.idea")}</label>
    <label><input type="radio" name="takeover-what" bind:group={bringing} value={true} disabled={busy} /> {t("takeover.bring")}</label>
  </fieldset>

  {#if error}<p class="notice error" role="alert"><Pointed text={error} /></p>{/if}

  <StartCard
    building
    preferred={wanted}
    onModels={() => onNavigate("Modelle")}
    onChanged={loadAgents}
    bind:ready={equipped}
    bind:suggested
  />

  {#if bringing}<BringAlong {parent} disabled={busy} bind:brought bind:name={copyName} />{/if}

  {#if !bringing || brought}
  <Attachments draft={attached} {harness} disabled={busy}>
  <Dictate bind:value={idea} disabled={busy}>
  <label class="idea">
    <span class={bringing ? "wish" : "sr"}>{t(bringing ? "takeover.wish" : "journey.new.idea")}</span>
    <textarea bind:value={idea} rows="4" placeholder={t(bringing ? "takeover.wishPlaceholder" : "journey.new.placeholder")} disabled={busy}></textarea>
  </label>
  </Dictate>
  </Attachments>
  {#if !bringing}
    <IdeaStarter bind:idea disabled={busy} />
    <TasteOffer project={null} onKept={(next) => (likings = next)} />
    {#if likings.length}<TasteChoice {likings} bind:off disabled={busy} onEdit={() => (editing = true)} />{/if}
  {/if}
  {/if}

  {#if project && !bringing}
    <fieldset>
      <legend>{t("journey.new.where")}</legend>
      <label><input type="radio" name="journey-where" bind:group={here} value={false} disabled={busy} /> {t("journey.new.own")}</label>
      <label><input type="radio" name="journey-where" bind:group={here} value={true} disabled={busy} /> {t("journey.new.here", { name: project.name })}</label>
    </fieldset>
  {/if}

  {#if !here && !bringing}
    <label class="field">
      <span>{t("journey.new.name")}</span>
      <input type="text" value={name} oninput={(e) => (typedName = e.currentTarget.value)} disabled={busy || !!created} />
    </label>
    {#if problem}<p class="problem" role="alert"><Pointed text={problem} /></p>{/if}
    <section class="look">
      <h2>{t("design.pickTitle")}</h2>
      <p class="ui-muted">{t("design.pickHint")}</p>
      <StylePicker bind:value={design} label={t("design.pickTitle")} />
    </section>
  {/if}

  <details>
    <summary>{t("journey.new.options")}</summary>
    <div class="options">
      {#if !here || bringing}
        <div class="field">
          <label for="journey-folder">{t("journey.new.folder")}</label>
          <input id="journey-folder" type="text" bind:value={parent} disabled={busy || !!created || !!brought} />
          <button type="button" class="ui-btn" onclick={pick} disabled={busy || !!created || !!brought}>{t("journey.new.pick")}</button>
        </div>
      {/if}
      <label class="field">
        <span>{t("journey.new.agent")}</span>
        <select value={harness} onchange={(e) => (picked = e.currentTarget.value as HarnessKind)} disabled={busy}>
          {#each agents ?? [] as agent (agent.kind)}<option value={agent.kind}>{agent.label}</option>{/each}
        </select>
      </label>
      {#if !likings.length && !bringing}<button type="button" class="ui-btn first" disabled={busy} onclick={() => (editing = true)}>{t("taste.first")}</button>{/if}
      <HelperField {others} value={helper === harness ? null : helper} {busy} onChange={(kind) => (helper = kind)} />
      <label class="check">
        <input type="checkbox" bind:checked={trust} disabled={busy} />
        <span>{t("journey.new.trust")}<small class="ui-muted">{t("journey.new.trustHint")}</small></span>
      </label>
    </div>
  </details>

  <div class="go">
    <button class="ui-btn primary big" disabled={!ready}>{t(busy ? "journey.new.starting" : bringing ? "takeover.start" : "journey.new.start")}</button>
    <p class="ui-muted">{t(equipped === false ? "toolbox.firstThis" : !bringing ? "journey.new.promise" : brought ? "takeover.promise" : "takeover.first")}</p>
  </div>
</form>

<TasteEditor open={editing} {likings} onChange={(next) => (likings = next)} onClose={() => (editing = false)} />

<style>
  .new { max-width: 680px; margin: 24px auto; display: flex; flex-direction: column; gap: 16px; }
  h1 { font-size: 28px; margin: 0; }
  .intro { margin: 0; font-size: 15px; line-height: 1.6; }
  .idea textarea { font-size: 16px; line-height: 1.6; padding: 14px 16px; border-radius: 12px; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .wish { display: block; font-weight: 500; margin-bottom: 8px; }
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
  .first { align-self: flex-start; }
  .check { display: flex; gap: 10px; align-items: flex-start; }
  small { display: block; margin-top: 2px; }
  .go { display: flex; align-items: center; gap: 18px; }
  .go p { margin: 0; font-size: 13px; line-height: 1.5; }
  .big { font-size: 16px; padding: 11px 24px; font-weight: 500; }
  .notice { margin: 0; }
</style>
