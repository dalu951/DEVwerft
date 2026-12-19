<script lang="ts">
  // Ideen und nächste Schritte (ADR-0031): Ein Agent schaut sich das Projekt
  // nach jedem Arbeitsschritt, nach Merges und regelmäßig nur lesend an und
  // schlägt vor, was als Nächstes kommt. Per Klick wird daraus eine Aufgabe in
  // der Roadmap, die der Agent dann im Hintergrund einplant.
  import { invoke } from "@tauri-apps/api/core";
  import type { HarnessInfo } from "$lib/harness";
  import {
    INTERVALS,
    ago,
    byStatus,
    effortLabel,
    ideasApi,
    kindLabel,
    triggerLabel,
    type Idea,
    type IdeaSettings,
    type IdeaStatus,
    type IdeasOut,
  } from "$lib/ideas";
  import type { Section } from "$lib/projects.svelte";

  let { repo, onNavigate }: { repo: string; onNavigate?: (section: Section) => void } = $props();

  const tabs: { status: IdeaStatus; label: string }[] = [
    { status: "new", label: "Offen" },
    { status: "later", label: "Später" },
    { status: "adopted", label: "In der Roadmap" },
    { status: "dismissed", label: "Verworfen" },
  ];

  let data = $state<IdeasOut | null>(null);
  let tab = $state<IdeaStatus>("new");
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let settings = $state<IdeaSettings | null>(null);
  let showSettings = $state(false);
  let harnesses = $state<HarnessInfo[]>([]);
  let expanded = $state<Record<string, boolean>>({});

  const list = $derived(data ? byStatus(data.ideas, tab) : []);
  const count = (status: IdeaStatus) => data?.ideas.filter((i) => i.status === status).length ?? 0;
  const searching = $derived(data?.searching ?? false);

  async function load() {
    try {
      data = await ideasApi.list(repo);
      error = null;
    } catch (err) {
      error = String(err);
    }
  }

  // Während gesucht wird öfter nachsehen, sonst gemächlich.
  $effect(() => {
    load();
    const timer = setInterval(load, searching ? 3_000 : 20_000);
    return () => clearInterval(timer);
  });

  $effect(() => {
    ideasApi.settings().then((s) => (settings = s)).catch(() => {});
    invoke<HarnessInfo[]>("harnesses")
      .then((list) => (harnesses = list.filter((h) => h.installed && h.autonomy.includes("read-only"))))
      .catch(() => {});
  });

  async function search() {
    notice = null;
    try {
      const started = await ideasApi.search(repo);
      if (!started) notice = "Der Agent sucht schon.";
      await load();
    } catch (err) {
      error = String(err);
    }
  }

  async function adopt(idea: Idea) {
    busy = idea.id;
    notice = null;
    try {
      const out = await ideasApi.adopt(repo, idea.id);
      notice = out.planning
        ? `Als Aufgabe ${out.task} in der Roadmap. Der Agent plant sie gerade im Hintergrund ein.`
        : `Als Aufgabe ${out.task} in der Roadmap.`;
      error = null;
      await load();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  async function setStatus(idea: Idea, status: Exclude<IdeaStatus, "adopted">) {
    busy = idea.id;
    try {
      await ideasApi.setStatus(repo, idea.id, status);
      await load();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  async function saveSettings() {
    if (!settings) return;
    try {
      await ideasApi.saveSettings($state.snapshot(settings));
    } catch (err) {
      error = String(err);
    }
  }

  const kindClass = (k: Idea["kind"]) => (k === "next_step" ? "kind-next" : k === "improvement" ? "kind-improve" : "kind-quality");
  const statusLine = $derived.by(() => {
    if (searching) return "Der Agent schaut sich das Projekt gerade an …";
    if (!data?.last_run) return "Noch nicht gesucht.";
    const why = data.last_trigger ? ` ${triggerLabel[data.last_trigger]}` : "";
    return `Zuletzt gesucht ${ago(data.last_run)}${why}.`;
  });
</script>

<section class="ideas" aria-labelledby="h-ideas">
  <header class="head">
    <div>
      <h1 id="h-ideas">Ideen</h1>
      <p class="ui-muted sub">
        Nach jedem Arbeitsschritt, nach Merges und regelmäßig schlägt ein Agent vor, was als Nächstes kommt und was sich
        verbessern lässt. Er liest nur und ändert nichts.
      </p>
    </div>
    <div class="actions">
      <button class="ui-btn" onclick={() => (showSettings = !showSettings)} aria-expanded={showSettings}>Automatik</button>
      <button class="ui-btn primary" onclick={search} disabled={searching}>
        {#if searching}<span class="spinner" aria-hidden="true"></span>Sucht …{:else}Jetzt Ideen suchen{/if}
      </button>
    </div>
  </header>

  <p class="status" class:live={searching} aria-live="polite">
    {#if searching}<span class="pulse" aria-hidden="true"></span>{/if}{statusLine}
  </p>

  {#if showSettings && settings}
    <div class="ui-card settings">
      <label class="check"><input type="checkbox" bind:checked={settings.enabled} onchange={saveSettings} /> Von selbst Ideen suchen</label>
      <div class="opts" class:off={!settings.enabled}>
        <label class="check"><input type="checkbox" bind:checked={settings.after_steps} disabled={!settings.enabled} onchange={saveSettings} /> Wenn ein Agent mit einem Arbeitsschritt fertig ist</label>
        <label class="check"><input type="checkbox" bind:checked={settings.on_merge} disabled={!settings.enabled} onchange={saveSettings} /> Wenn auf dem Hauptbranch Neues ankommt</label>
        <label class="field">
          <span>Regelmäßig</span>
          <select class="ui-input" bind:value={settings.interval_hours} disabled={!settings.enabled} onchange={saveSettings}>
            {#each INTERVALS as i}<option value={i.hours}>{i.label}</option>{/each}
          </select>
        </label>
        <label class="field">
          <span>Agent</span>
          <select class="ui-input" bind:value={settings.harness} onchange={saveSettings}>
            <option value={null}>automatisch</option>
            {#each harnesses as h}<option value={h.kind}>{h.label}</option>{/each}
          </select>
        </label>
        <p class="ui-muted small">
          {settings.cooldown_minutes > 0 ? `Höchstens alle ${settings.cooldown_minutes} Minuten und nur, solange` : "Nur, solange"}
          weniger als {settings.max_open} Ideen offen sind. Gilt für alle Projekte.
        </p>
      </div>
    </div>
  {/if}

  {#if error}<div class="notice error" role="alert">{error}</div>{/if}
  {#if notice}
    <div class="notice ok" role="status">
      {notice}
      {#if onNavigate}<button class="link" onclick={() => onNavigate?.("Roadmap")}>Zur Roadmap</button>{/if}
    </div>
  {/if}
  {#if data?.last_error && !searching}
    <div class="notice warn" role="status">Die letzte Suche hat nicht geklappt: {data.last_error}</div>
  {/if}

  <div class="segments" role="tablist" aria-label="Status">
    {#each tabs as t}
      <button role="tab" aria-selected={tab === t.status} class:active={tab === t.status} onclick={() => (tab = t.status)}>
        {t.label}{#if count(t.status)}<span class="n">{count(t.status)}</span>{/if}
      </button>
    {/each}
  </div>

  {#if !data}
    <p class="ui-muted">Lädt …</p>
  {:else if list.length === 0}
    <div class="ui-card empty">
      {#if tab === "new"}
        <p><strong>Gerade keine offenen Ideen.</strong></p>
        <p class="ui-muted">
          {searching
            ? "Sobald der Agent fertig ist, erscheinen seine Vorschläge hier."
            : "Neue Vorschläge kommen von selbst, wenn ein Agent fertig ist oder Neues gemergt wird. Du kannst auch jetzt suchen lassen."}
        </p>
      {:else}
        <p class="ui-muted">Hier ist noch nichts.</p>
      {/if}
    </div>
  {:else}
    <ul class="cards">
      {#each list as idea (idea.id)}
        <li class="ui-card idea">
          <div class="meta">
            <span class="ui-badge {kindClass(idea.kind)}">{kindLabel[idea.kind]}</span>
            <span class="ui-badge ui-neutral">Aufwand {effortLabel[idea.effort]}</span>
            {#if idea.task}<span class="ui-badge ui-ok">Aufgabe {idea.task}</span>{/if}
            <span class="ui-muted small grow">{ago(idea.created)} · {triggerLabel[idea.trigger]}</span>
          </div>
          <h2>{idea.title}</h2>
          {#if idea.detail}<p class="detail">{idea.detail}</p>{/if}
          {#if idea.why}<p class="why"><span class="ui-muted">Warum:</span> {idea.why}</p>{/if}
          {#if idea.acceptance.length}
            <button class="link small" onclick={() => (expanded[idea.id] = !expanded[idea.id])} aria-expanded={!!expanded[idea.id]}>
              {expanded[idea.id] ? "Weniger" : `Fertig, wenn … (${idea.acceptance.length})`}
            </button>
            {#if expanded[idea.id]}
              <ul class="accept">
                {#each idea.acceptance as a}<li>{a}</li>{/each}
              </ul>
            {/if}
          {/if}
          <div class="buttons">
            {#if idea.status === "new" || idea.status === "later"}
              <button class="ui-btn primary" onclick={() => adopt(idea)} disabled={busy === idea.id}>
                {busy === idea.id ? "Übernimmt …" : "In die Roadmap"}
              </button>
              {#if idea.status === "new"}
                <button class="ui-btn" onclick={() => setStatus(idea, "later")} disabled={busy === idea.id}>Später</button>
              {:else}
                <button class="ui-btn" onclick={() => setStatus(idea, "new")} disabled={busy === idea.id}>Wieder öffnen</button>
              {/if}
              <button class="ui-btn quiet" onclick={() => setStatus(idea, "dismissed")} disabled={busy === idea.id}>Verwerfen</button>
            {:else if idea.status === "dismissed"}
              <button class="ui-btn" onclick={() => setStatus(idea, "new")} disabled={busy === idea.id}>Wiederherstellen</button>
            {:else if onNavigate}
              <button class="ui-btn" onclick={() => onNavigate?.("Roadmap")}>In der Roadmap ansehen</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .ideas { max-width: 860px; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .head h1 { margin: 0 0 4px; }
  .sub { margin: 0; max-width: 560px; }
  .actions { display: flex; gap: 8px; flex-shrink: 0; }
  .status { display: flex; align-items: center; gap: 8px; font-size: 13px; color: #71717a; margin: 14px 0; }
  .status.live { color: #2563eb; }
  .settings { display: flex; flex-direction: column; gap: 10px; margin-bottom: 14px; }
  .opts { display: flex; flex-direction: column; gap: 10px; padding-left: 24px; }
  .opts.off { opacity: 0.55; }
  .check { display: flex; align-items: center; gap: 8px; }
  .field { display: flex; align-items: center; gap: 10px; }
  .field span { min-width: 90px; }
  .segments { display: inline-flex; background: #f4f4f5; border-radius: 8px; padding: 3px; gap: 2px; font-size: 13px; margin-bottom: 14px; }
  .segments button { border: 0; background: transparent; padding: 5px 12px; border-radius: 6px; cursor: pointer; color: inherit; display: flex; align-items: center; gap: 6px; }
  .segments button.active { background: #fff; box-shadow: 0 1px 2px rgb(0 0 0 / 0.08); font-weight: 500; }
  .n { font-size: 11px; min-width: 16px; height: 16px; padding: 0 4px; border-radius: 999px; background: #e4e4e7; display: grid; place-items: center; box-sizing: border-box; }
  .cards { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 12px; }
  .idea h2 { font-size: 16px; margin: 10px 0 6px; }
  .meta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .grow { flex: 1; text-align: right; }
  .detail { margin: 0 0 6px; line-height: 1.5; }
  .why { margin: 0 0 6px; font-size: 13px; line-height: 1.5; }
  .accept { margin: 6px 0 0; padding-left: 20px; font-size: 13px; }
  .buttons { display: flex; gap: 8px; margin-top: 12px; }
  .quiet { border-color: transparent; background: transparent; color: #71717a; }
  .kind-next { background: #dbeafe; color: #1e40af; }
  .kind-improve { background: #ede9fe; color: #5b21b6; }
  .kind-quality { background: #dcfce7; color: #166534; }
  .small { font-size: 12px; }
  .link { border: 0; background: transparent; color: #2563eb; cursor: pointer; padding: 0; font: inherit; }
  .notice.ok { background: #dcfce7; color: #166534; display: flex; gap: 12px; align-items: center; }
  .notice.warn { background: #fef9c3; color: #854d0e; }
  .empty p { margin: 0 0 6px; }
  .pulse { width: 8px; height: 8px; border-radius: 50%; background: #2563eb; animation: pulse 1.4s infinite; }
  .spinner { display: inline-block; width: 12px; height: 12px; margin-right: 6px; border: 2px solid currentColor; border-right-color: transparent; border-radius: 50%; animation: spin 0.8s linear infinite; vertical-align: -2px; }
  @keyframes pulse { 50% { opacity: 0.3; } }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-color-scheme: dark) {
    .segments { background: #27272a; }
    .segments button.active { background: #09090b; }
    .n { background: #3f3f46; }
    .kind-next { background: #1e3a8a; color: #dbeafe; }
    .kind-improve { background: #4c1d95; color: #ede9fe; }
    .kind-quality { background: #14532d; color: #dcfce7; }
  }
</style>
