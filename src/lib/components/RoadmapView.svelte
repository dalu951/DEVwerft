<script lang="ts">
  import { open, save } from "@tauri-apps/plugin-dialog";
  import {
    fmt, roadmap as api, roadmapEdit, type Change, type Draft, type Edited, type NextTask, type PlanRequest, type Refresh,
  } from "$lib/roadmap";
  import Overview from "./roadmap/Overview.svelte";
  import PlanForm from "./roadmap/PlanForm.svelte";
  import { runAgent } from "./roadmap/agent";

  const AUTO_KEY = "devwerft.roadmap.auto";

  // Der Ordner kommt aus dem gewählten Projekt (ADR-0016).
  let { repo }: { repo: string } = $props();
  let current = $state<Refresh | null>(null);
  let next = $state<NextTask[]>([]);
  let draft = $state<Draft | null>(null);
  let request = $state<PlanRequest | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let agentBusy = $state<string | null>(null); // Was der Agent gerade tut
  let agentLine = $state("");
  let undoSteps = $state(0);
  let auto = $state(localStorage.getItem(AUTO_KEY) !== "false");
  // Änderungen, die eingeplant werden sollen, während der Agent noch arbeitet.
  let pendingRipple: string | null = null;

  async function load() {
    if (!repo) return;
    loading = true;
    try {
      current = await api.refresh(repo);
      next = current ? await api.nextTasks(repo, 4) : [];
      undoSteps = await roadmapEdit.undoSteps(repo);
      // Ein offener Entwurf übersteht einen Neustart der App.
      if (!draft && (await api.hasDraft(repo))) draft = await api.loadDraft(repo, null);
      error = null;
    } catch (err) {
      error = String(err);
    } finally {
      loading = false;
    }
  }

  async function agent(label: string, brief: string): Promise<boolean> {
    if (!repo) return false;
    agentBusy = label;
    agentLine = "Startet …";
    try {
      const result = await runAgent(repo, brief, (line) => (agentLine = line));
      if (!result.success) {
        error = result.summary || "Der Agent ist nicht fertig geworden.";
        return false;
      }
      return true;
    } catch (err) {
      error = String(err);
      return false;
    } finally {
      agentBusy = null;
    }
  }

  async function plan(req: PlanRequest) {
    if (!repo) return;
    request = req;
    error = null;
    try {
      const brief = await api.planningBrief(req);
      if (!(await agent("Plant die Roadmap", brief))) return;
      draft = await api.loadDraft(repo, req);
    } catch (err) {
      error = String(err);
    }
  }

  async function acceptDraft() {
    if (!repo) return;
    try {
      await api.acceptDraft(repo, request);
      draft = null;
      notice = "Roadmap übernommen. Sie gleicht sich ab jetzt mit Git ab.";
      await load();
    } catch (err) {
      error = String(err);
    }
  }

  async function discardDraft() {
    if (!repo) return;
    await api.discardDraft(repo);
    draft = null;
  }

  /** Nutzer-Änderung: sofort neu rechnen, Nachbarn im Hintergrund einplanen. */
  async function edit(changes: Change[]) {
    if (!repo) return;
    let out: Edited;
    try {
      out = await roadmapEdit.edit(repo, changes);
      notice = out.applied.lines.join(" · ");
      await load();
    } catch (err) {
      error = String(err);
      throw err;
    }
    // Im Hintergrund, das Formular ist sofort wieder frei.
    if (auto && out.ripple_brief) void ripple(out.ripple_brief);
  }

  async function ripple(brief: string, retry = true) {
    if (!repo) return;
    if (agentBusy) {
      pendingRipple = brief; // der neueste Stand reicht, er enthält alle Änderungen
      return;
    }
    let failure: string | null = null;
    if (await agent("Plant die Änderung ein", brief)) {
      try {
        const applied = await roadmapEdit.applyAgentChanges(repo);
        notice = applied.lines.length
          ? `Eingeplant: ${applied.lines.join(" · ")}`
          : "Eingeplant: keine weiteren Anpassungen nötig.";
      } catch (err) {
        failure = String(err);
      }
      await load();
    }
    if (failure && retry) {
      // Einmal mit der Begründung nachbessern lassen, damit der Betrieb weiterläuft.
      await ripple(`${brief}\n\nDeine letzte Änderungsliste wurde abgelehnt: ${failure}\nSchreibe sie korrigiert neu.`, false);
      return;
    }
    if (failure) error = `Einplanen fehlgeschlagen: ${failure}`;
    if (pendingRipple) {
      const nextBrief = pendingRipple;
      pendingRipple = null;
      await ripple(nextBrief);
    }
  }

  async function maintain() {
    if (!repo) return;
    try {
      const brief = await api.maintenanceBrief(repo);
      await ripple(brief);
    } catch (err) {
      error = String(err);
    }
  }

  async function importTemplate() {
    if (!repo) return;
    const file = await open({
      multiple: false,
      title: "Roadmap-Vorlage importieren",
      filters: [{ name: "Roadmap-Vorlage", extensions: ["html", "htm", "json"] }],
    });
    if (typeof file !== "string") return;
    try {
      const had = !!current;
      const result = await api.importTemplate(repo, file);
      draft = null;
      const parts = [`„${result.roadmap.meta.title}“ importiert: ${result.roadmap.phases.length} Phasen, ${result.roadmap.tasks.length} Aufgaben.`];
      if (had) parts.push("Die bisherige Roadmap lässt sich mit „Rückgängig“ zurückholen.");
      if (result.warnings.length) parts.push(`Hinweise: ${result.warnings.join(" · ")}`);
      notice = parts.join(" ");
      error = null;
      await load();
    } catch (err) {
      error = String(err);
    }
  }

  async function exportTemplate() {
    if (!repo || !current) return;
    const name = current.roadmap.meta.title.replace(/[\\/:*?"<>|]+/g, " ").trim() || "Roadmap";
    const file = await save({
      title: "Roadmap exportieren",
      defaultPath: `${name}.html`,
      filters: [
        { name: "Roadmap-Seite (HTML)", extensions: ["html"] },
        { name: "Datenblock (JSON)", extensions: ["json"] },
      ],
    });
    if (!file) return;
    try {
      const format = file.toLowerCase().endsWith(".json") ? "json" : "html";
      await api.exportTemplate(repo, file, format);
      notice = `Roadmap exportiert: ${file}`;
      error = null;
    } catch (err) {
      error = String(err);
    }
  }

  async function undo() {
    if (!repo) return;
    await roadmapEdit.undo(repo);
    notice = "Letzte Änderung zurückgenommen.";
    await load();
  }

  async function answer(index: number, text: string) {
    if (!repo) return;
    await api.answerDecision(repo, index, text);
    await load();
  }

  function toggleAuto() {
    auto = !auto;
    localStorage.setItem(AUTO_KEY, String(auto));
  }

  $effect(() => {
    if (repo) load();
  });
</script>

<header>
  <h1>Roadmap</h1>
  <div class="row">
    {#if current}
      <label class="switch" title="Änderungen werden im Hintergrund in die Stufen davor und danach eingeplant">
        <input type="checkbox" checked={auto} onchange={toggleAuto} /> Automatisch einplanen
      </label>
      <button class="secondary" onclick={undo} disabled={undoSteps === 0 || !!agentBusy}>Rückgängig{undoSteps ? ` (${undoSteps})` : ""}</button>
      <button class="secondary" onclick={maintain} disabled={!!agentBusy}>Pflegen</button>
      <button class="secondary" onclick={load} disabled={loading}>Abgleichen</button>
      <button class="secondary" onclick={exportTemplate} disabled={!!agentBusy}>Exportieren …</button>
    {/if}
    {#if repo && !draft}
      <button class="secondary" onclick={importTemplate} disabled={!!agentBusy}>Importieren …</button>
    {/if}
  </div>
</header>

{#if current && current.open_prs != null}
  <p class="muted sync">Abgleich mit Git und {current.open_prs === 1 ? "einem offenen Pull Request" : `${current.open_prs} offenen Pull Requests`} des Dienstes.</p>
{:else if current?.pr_note}
  <p class="muted sync" title={current.pr_note}>Abgleich nur mit Git. Offene Pull Requests fehlen: {current.pr_note}</p>
{/if}
{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice && !error}<div class="notice ok" role="status">{notice}</div>{/if}
{#if agentBusy}
  <div class="agent" role="status" aria-live="polite">
    <span class="spinner" aria-hidden="true"></span>
    <div><strong>{agentBusy}</strong><p class="muted">{agentLine}</p></div>
  </div>
{/if}

{#if draft}
  <div class="draft-bar card">
    <div>
      <strong>Entwurf prüfen</strong>
      <p class="muted">{draft.added_tasks.length} Aufgaben in {draft.roadmap.phases.length} Phasen, fertig voraussichtlich {draft.schedule.facts.finish ? fmt(draft.schedule.facts.finish) : "offen"}.</p>
    </div>
    <div class="row">
      <button class="secondary" onclick={discardDraft}>Verwerfen</button>
      <button class="primary" onclick={acceptDraft}>Übernehmen</button>
    </div>
  </div>
  <Overview roadmap={draft.roadmap} schedule={draft.schedule} />
{:else if loading && !current}
  <p class="muted">Lädt …</p>
{:else if current}
  <Overview
    roadmap={current.roadmap}
    schedule={current.schedule}
    findings={current.findings}
    {next}
    onanswer={answer}
    onedit={edit}
    nextId={() => roadmapEdit.nextTaskId(repo!)}
  />
{:else}
  <PlanForm busy={!!agentBusy} onsubmit={plan} />
{/if}

<style>
  header .row { gap: 8px; flex-wrap: wrap; justify-content: flex-end; }
  header .row button, header .row .switch { white-space: nowrap; }
  .sync { margin: -8px 0 16px; font-size: 12px; }
  .switch { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; margin-right: 4px; }
  .agent { display: flex; gap: 12px; align-items: center; padding: 12px 14px; border: 1px solid #c7d7ea; background: #eef4fb; border-radius: 10px; margin-bottom: 12px; }
  .agent p { margin: 2px 0 0; font-size: 12.5px; }
  .spinner { width: 16px; height: 16px; border-radius: 50%; border: 2px solid #1e4f7a; border-right-color: transparent; animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .draft-bar { display: flex; justify-content: space-between; align-items: center; gap: 16px; margin-bottom: 20px; border-color: #1e4f7a; }
  .draft-bar p { margin: 4px 0 0; }
  @media (prefers-color-scheme: dark) { .agent { background: #172554; border-color: #1e3a8a; } }
</style>
