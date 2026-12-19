<script lang="ts">
  import { kindForm, kindName } from "$lib/forge";
  import { relativeTime } from "$lib/git";
  import { fmt } from "$lib/roadmap";
  import { byStatus, ideasApi, kindLabel, type Idea } from "$lib/ideas";
  import {
    ciLabel,
    projectApi,
    since,
    workspace,
    type HintArea,
    type Overview,
    type ProjectView,
    type RemoteOverview,
    type RunningAgent,
    type Section,
  } from "$lib/projects.svelte";

  let {
    project,
    agents = [],
    onNavigate,
  }: { project: ProjectView; agents?: RunningAgent[]; onNavigate: (section: Section) => void } = $props();

  let local = $state<Overview | null>(null);
  let remote = $state<RemoteOverview | null>(null);
  let loadingLocal = $state(false);
  let loadingRemote = $state(false);
  let error = $state<string | null>(null);
  let editing = $state(false);
  let newName = $state("");
  let copied = $state<string | null>(null);
  let ideas = $state<Idea[] | null>(null);
  let ideasSearching = $state(false);

  const roadmap = $derived(local?.roadmap ?? null);
  const git = $derived(local?.git ?? null);
  const percent = $derived(roadmap ? Math.round(roadmap.progress * 100) : 0);
  const prWord = $derived(remote?.kind ? kindForm[remote.kind].prName : "Pull Requests");
  const prShort = $derived(remote?.kind ? kindForm[remote.kind].prShort : "PR");

  const areaTarget: Record<HintArea, Section> = {
    git: "Git",
    roadmap: "Roadmap",
    branches: "Repo-Pflege",
    releases: "Repo-Pflege",
  };

  async function loadLocal() {
    loadingLocal = true;
    try {
      local = await projectApi.overview(project.path);
      error = null;
    } catch (err) {
      error = String(err);
    } finally {
      loadingLocal = false;
    }
  }

  async function loadIdeas() {
    try {
      const out = await ideasApi.list(project.path);
      ideas = byStatus(out.ideas, "new");
      ideasSearching = out.searching;
    } catch {
      ideas = [];
    }
  }

  async function loadRemote() {
    loadingRemote = true;
    try {
      remote = await projectApi.remote(project.path);
    } catch (err) {
      remote = { kind: null, repo: null, pull_requests: [], ci: null, ci_branch: null, problem: String(err) };
    } finally {
      loadingRemote = false;
    }
  }

  function refresh() {
    loadLocal();
    loadRemote();
    loadIdeas();
  }

  // Lokales alle 30 s, der Dienst seltener, damit keine Rate-Limits drohen.
  $effect(() => {
    refresh();
    const fast = setInterval(() => {
      loadLocal();
      loadIdeas();
    }, 30_000);
    const slow = setInterval(loadRemote, 120_000);
    return () => {
      clearInterval(fast);
      clearInterval(slow);
    };
  });

  function startRename() {
    newName = project.name;
    editing = true;
  }

  async function saveName() {
    const name = newName.trim();
    editing = false;
    if (!name || name === project.name) return;
    try {
      await workspace.rename(project.id, name);
    } catch (err) {
      error = String(err);
    }
  }

  async function copy(text: string) {
    await navigator.clipboard?.writeText(text);
    copied = text;
    setTimeout(() => (copied = null), 1500);
  }

  const ciClass = (state: string) =>
    state === "success" ? "ui-ok" : state === "failure" ? "ui-err" : state === "pending" ? "ui-warn" : "ui-neutral";
  const severityClass = (s: string) => (s === "critical" ? "ui-err" : s === "warning" ? "ui-warn" : "ui-neutral");
  const severityLabel = (s: string) => (s === "critical" ? "Dringend" : s === "warning" ? "Achtung" : "Hinweis");
  const agentKind: Record<string, string> = { flow: "Feature", ideas: "Ideen", roadmap: "Roadmap" };
  const healthLabel: Record<string, string> = { on_track: "im Plan", tight: "knapp", late: "verspätet", open: "ohne Termin" };
</script>

<header class="head">
  <div class="title">
    {#if editing}
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="ui-input rename"
        bind:value={newName}
        aria-label="Projektname"
        autofocus
        onkeydown={(e) => { if (e.key === "Enter") saveName(); if (e.key === "Escape") editing = false; }}
        onblur={saveName}
      />
    {:else}
      <h1>{project.name}</h1>
      <button class="icon" title="Umbenennen" aria-label="Projekt umbenennen" onclick={startRename}>✎</button>
      {#if project.kind === "game"}<span class="ui-badge ui-neutral">Spiel</span>{/if}
    {/if}
  </div>
  <button class="ui-btn" onclick={refresh} disabled={loadingLocal || loadingRemote}>
    {loadingLocal || loadingRemote ? "Lädt …" : "Aktualisieren"}
  </button>
</header>
<p class="ui-muted path" title={project.path}>{project.path}</p>

{#if project.missing}
  <div class="notice error" role="alert">Der Projektordner ist nicht mehr da. Wurde er verschoben? Entferne das Projekt in der Projektliste und füge den neuen Ort hinzu.</div>
{/if}
{#if error}<div class="notice error" role="alert">{error}</div>{/if}

<section class="tiles" aria-label="Kennzahlen">
  <button class="tile" onclick={() => onNavigate("Roadmap")}>
    <span class="tile-label">Roadmap</span>
    <span class="tile-value">{roadmap ? `${percent} %` : "–"}</span>
    <span class="tile-sub">{roadmap ? `${roadmap.tasks_done} von ${roadmap.tasks_total} Aufgaben` : "noch nicht geplant"}</span>
  </button>
  <button class="tile" onclick={() => onNavigate("Sitzungen")}>
    <span class="tile-label">Agenten</span>
    <span class="tile-value">{agents.length}</span>
    <span class="tile-sub">{agents.length ? "arbeiten gerade" : "alle ruhig"}</span>
  </button>
  <button class="tile" onclick={() => onNavigate("Dienste")}>
    <span class="tile-label">Offene {prShort}s</span>
    <span class="tile-value">{remote?.kind ? remote.pull_requests.length : "–"}</span>
    <span class="tile-sub">{remote?.kind ? kindName[remote.kind] : remote ? "kein Dienst verbunden" : "lädt …"}</span>
  </button>
  <div class="tile static">
    <span class="tile-label">CI</span>
    <span class="tile-value"><span class="ui-badge {ciClass(remote?.ci?.state ?? 'none')}">{remote?.ci ? ciLabel[remote.ci.state] : "–"}</span></span>
    <span class="tile-sub">{remote?.ci_branch ? `auf ${remote.ci_branch}` : "letzter Commit"}</span>
  </div>
</section>

<div class="grid">
  <section class="ui-card" aria-labelledby="h-roadmap">
    <div class="card-head">
      <h2 id="h-roadmap">Roadmap</h2>
      <button class="link" onclick={() => onNavigate("Roadmap")}>Öffnen</button>
    </div>
    {#if roadmap}
      <div class="bar" role="progressbar" aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100} aria-label="Fortschritt">
        <span style="width: {percent}%"></span>
      </div>
      <p class="facts">
        <span><strong>{percent} %</strong> erledigt</span>
        <span>{roadmap.in_progress} in Arbeit</span>
        {#if roadmap.blocked}<span class="warn-text">{roadmap.blocked} blockiert</span>{/if}
        {#if roadmap.open_questions}<span>{roadmap.open_questions} offene Fragen</span>{/if}
      </p>
      {#if roadmap.next_goal}
        <p class="goal">
          <span class="ui-muted">Nächstes Ziel</span>
          <strong>{roadmap.next_goal.label}</strong>
          {#if roadmap.next_goal.date}<span class="ui-muted">bis {fmt(roadmap.next_goal.date)}</span>{/if}
        </p>
      {/if}
      {#if roadmap.next_stage}
        <p class="goal">
          <span class="ui-muted">{roadmap.next_stage.short}</span>
          {#if roadmap.next_stage.forecast}<span>Prognose {fmt(roadmap.next_stage.forecast)}</span>{/if}
          <span class="ui-badge {roadmap.next_stage.health === 'late' ? 'ui-err' : roadmap.next_stage.health === 'tight' ? 'ui-warn' : 'ui-ok'}">{healthLabel[roadmap.next_stage.health]}</span>
        </p>
      {/if}
      {#if roadmap.next_tasks.length}
        <h3>Als Nächstes</h3>
        <ul class="list">
          {#each roadmap.next_tasks as task (task.id)}
            <li>
              <span class="id">{task.id}</span>
              <span class="grow">{task.title}</span>
              {#if task.resume}<span class="ui-badge ui-warn">begonnen</span>{/if}
            </li>
          {/each}
        </ul>
        <button class="ui-btn primary" onclick={() => onNavigate("Sitzungen")}>Nächste Aufgabe bauen</button>
      {/if}
    {:else if local}
      <p class="ui-muted">Noch keine Roadmap. Mit einer Roadmap weiß Devwerft, was als Nächstes dran ist, und gleicht den Fortschritt selbst mit Git ab.</p>
      <button class="ui-btn primary" onclick={() => onNavigate("Roadmap")}>Roadmap planen</button>
    {:else}
      <p class="ui-muted">Lädt …</p>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-ideas">
    <div class="card-head">
      <h2 id="h-ideas">Ideen und nächste Schritte</h2>
      <button class="link" onclick={() => onNavigate("Ideen")}>Alle</button>
    </div>
    {#if ideas === null}
      <p class="ui-muted">Lädt …</p>
    {:else if ideas.length}
      <ul class="list">
        {#each ideas.slice(0, 3) as idea (idea.id)}
          <li>
            <span class="grow">{idea.title}</span>
            <span class="ui-badge ui-neutral">{kindLabel[idea.kind]}</span>
          </li>
        {/each}
      </ul>
      {#if ideas.length > 3}<p class="ui-muted small">und {ideas.length - 3} weitere</p>{/if}
      <button class="ui-btn" onclick={() => onNavigate("Ideen")}>Ansehen und übernehmen</button>
    {:else}
      <p class="ui-muted">
        {ideasSearching
          ? "Ein Agent schaut sich das Projekt gerade an und sammelt Vorschläge."
          : "Gerade keine offenen Vorschläge. Nach dem nächsten Arbeitsschritt schlägt ein Agent von selbst vor, was als Nächstes kommt."}
      </p>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-agents">
    <div class="card-head">
      <h2 id="h-agents">Laufende Agenten</h2>
      <button class="link" onclick={() => onNavigate("Sitzungen")}>Sitzungen</button>
    </div>
    {#if agents.length}
      <ul class="list">
        {#each agents as agent (agent.key)}
          <li>
            <span class="pulse" aria-hidden="true"></span>
            <span class="grow">{agent.task || "Ohne Auftrag"}</span>
            <span class="ui-badge ui-neutral">{agentKind[agent.kind] ?? "Sitzung"}</span>
            <span class="ui-muted small">{since(agent.started)}</span>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="ui-muted">Gerade arbeitet kein Agent in diesem Projekt.</p>
      <button class="ui-btn" onclick={() => onNavigate("Sitzungen")}>Feature bauen</button>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-prs">
    <div class="card-head">
      <h2 id="h-prs">Offene {prWord}</h2>
      {#if remote?.repo}<span class="ui-muted small">{remote.repo}</span>{/if}
    </div>
    {#if !remote}
      <p class="ui-muted">Lädt …</p>
    {:else if !remote.kind}
      <p class="ui-muted">
        {git && !git.has_remote ? "Das Projekt liegt noch bei keinem Git-Dienst. Offene Pull Requests erscheinen hier, sobald es dort liegt." : (remote.problem ?? "Kein Git-Dienst verbunden.")}
      </p>
      {#if git?.has_remote}<button class="ui-btn" onclick={() => onNavigate("Dienste")}>Dienst verbinden</button>{/if}
    {:else if remote.pull_requests.length}
      <ul class="list">
        {#each remote.pull_requests.slice(0, 6) as pr (pr.number)}
          <li>
            <span class="id">#{pr.number}</span>
            <span class="grow" title="{pr.head} → {pr.base}">{pr.title}</span>
            {#if pr.draft}<span class="ui-badge ui-neutral">Entwurf</span>{/if}
            <span class="ui-muted small">{pr.author}</span>
            {#if pr.html_url}
              <button class="link small" onclick={() => copy(pr.html_url)}>{copied === pr.html_url ? "Kopiert" : "Link"}</button>
            {/if}
          </li>
        {/each}
      </ul>
      {#if remote.pull_requests.length > 6}
        <p class="ui-muted small">und {remote.pull_requests.length - 6} weitere</p>
      {/if}
    {:else}
      <p class="ui-muted">Keine offenen {prWord}.</p>
    {/if}
    {#if remote?.kind && remote.problem}<p class="warn-text small">{remote.problem}</p>{/if}
  </section>

  <section class="ui-card" aria-labelledby="h-ci">
    <div class="card-head">
      <h2 id="h-ci">CI-Status</h2>
    </div>
    {#if remote?.ci}
      <p class="ci">
        <span class="ui-badge {ciClass(remote.ci.state)}">{ciLabel[remote.ci.state]}</span>
        {#if remote.ci.total}
          <span>{remote.ci.total} Prüfung(en){remote.ci.failed ? `, ${remote.ci.failed} rot` : ""}{remote.ci.pending ? `, ${remote.ci.pending} laufen` : ""}</span>
        {/if}
      </p>
      <p class="ui-muted small">
        Letzter Commit{remote.ci_branch ? ` auf ${remote.ci_branch}` : ""}{git?.last_commit ? `: ${git.last_commit.summary}` : ""}
      </p>
      {#if remote.ci.url}
        <button class="link small" onclick={() => copy(remote!.ci!.url!)}>{copied === remote.ci.url ? "Kopiert" : "Link zur Prüfung kopieren"}</button>
      {/if}
    {:else if remote?.kind}
      <p class="ui-muted">Der letzte Commit ist beim Dienst noch nicht bekannt. Nach dem Übertragen erscheint hier der Status.</p>
    {:else}
      <p class="ui-muted">Der CI-Status kommt vom verbundenen Git-Dienst.</p>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-care">
    <div class="card-head">
      <h2 id="h-care">Pflege-Hinweise</h2>
      <button class="link" onclick={() => onNavigate("Repo-Pflege")}>Repo-Pflege</button>
    </div>
    {#if local?.hints.length}
      <ul class="list hints">
        {#each local.hints as hint}
          <li>
            <span class="ui-badge {severityClass(hint.severity)}">{severityLabel(hint.severity)}</span>
            <span class="grow">{hint.text}</span>
            <button class="link small" onclick={() => onNavigate(areaTarget[hint.area])}>Ansehen</button>
          </li>
        {/each}
      </ul>
    {:else if local}
      <p class="ui-muted">Alles in Ordnung. Devwerft meldet sich, wenn etwas zu tun ist.</p>
    {:else}
      <p class="ui-muted">Lädt …</p>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-git">
    <div class="card-head">
      <h2 id="h-git">Git</h2>
      <button class="link" onclick={() => onNavigate("Git")}>Öffnen</button>
    </div>
    {#if git}
      <dl class="git">
        <dt>Branch</dt>
        <dd>{git.branch ?? "losgelöst"}{git.ahead || git.behind ? ` (↑${git.ahead} ↓${git.behind})` : ""}</dd>
        <dt>Änderungen</dt>
        <dd>{git.changes ? `${git.changes} Datei(en) geändert` : "sauber"}</dd>
        <dt>Letzter Commit</dt>
        <dd>{git.last_commit ? `${git.last_commit.summary} · ${relativeTime(git.last_commit.time)}` : "noch keiner"}</dd>
      </dl>
    {:else if local}
      <p class="ui-muted">Dieser Ordner ist noch kein Git-Repository.</p>
    {:else}
      <p class="ui-muted">Lädt …</p>
    {/if}
  </section>
</div>

<style>
  .head { margin-bottom: 0; }
  .title { display: flex; align-items: center; gap: 8px; }
  .title h1 { margin: 0; }
  .rename { font-size: 20px; font-weight: 600; width: 360px; }
  .icon { all: unset; cursor: pointer; color: #a1a1aa; padding: 2px 6px; border-radius: 6px; }
  .icon:hover { background: #f4f4f5; color: inherit; }
  .path { margin: 4px 0 20px; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tiles { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; margin-bottom: 16px; }
  .tile { all: unset; box-sizing: border-box; display: flex; flex-direction: column; gap: 2px; padding: 14px 16px; background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; cursor: pointer; }
  .tile.static { cursor: default; }
  .tile:not(.static):hover { border-color: #d4d4d8; }
  .tile:focus-visible, .link:focus-visible, .icon:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .tile-label { font-size: 12px; color: #71717a; }
  .tile-value { font-size: 22px; font-weight: 600; font-variant-numeric: tabular-nums; min-height: 30px; display: flex; align-items: center; }
  .tile-value .ui-badge { font-size: 13px; }
  .tile-sub { font-size: 12px; color: #71717a; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px; align-items: start; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; margin-bottom: 12px; }
  .card-head h2 { margin: 0; }
  h3 { font-size: 12px; font-weight: 600; color: #71717a; text-transform: uppercase; letter-spacing: .03em; margin: 16px 0 6px; }
  .link { all: unset; cursor: pointer; color: #2563eb; font-weight: 500; font-size: 13px; }
  .small { font-size: 12px; }
  .bar { height: 8px; border-radius: 999px; background: #f4f4f5; overflow: hidden; }
  .bar span { display: block; height: 100%; background: #16a34a; border-radius: 999px; transition: width .3s; }
  .facts { display: flex; flex-wrap: wrap; gap: 6px 16px; margin: 10px 0 0; font-size: 13px; }
  .goal { display: flex; align-items: baseline; gap: 8px; margin: 10px 0 0; flex-wrap: wrap; }
  .warn-text { color: #b45309; }
  .list { list-style: none; margin: 0 0 12px; padding: 0; }
  .list li { display: flex; align-items: center; gap: 10px; padding: 7px 0; border-bottom: 1px solid #f4f4f5; }
  .list li:last-child { border-bottom: 0; }
  .grow { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: #71717a; }
  .hints .grow { white-space: normal; }
  .pulse { width: 8px; height: 8px; border-radius: 50%; background: #16a34a; flex: none; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { box-shadow: 0 0 0 5px rgba(22, 163, 74, 0.15); } }
  .ci { display: flex; align-items: center; gap: 10px; margin: 0 0 6px; }
  dl.git { margin: 0; grid-template-columns: 120px 1fr; }
  dl.git dd { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  @media (max-width: 980px) {
    .tiles { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .grid { grid-template-columns: 1fr; }
  }
  @media (prefers-color-scheme: dark) {
    .tile { background: #18181b; border-color: #27272a; }
    .bar { background: #27272a; }
    .list li { border-color: #27272a; }
    .icon:hover { background: #27272a; }
  }
</style>
