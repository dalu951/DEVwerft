<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { onDestroy } from "svelte";
  import BudgetHint from "#lib/components/BudgetHint.svelte";
  import TrustHint from "#lib/components/TrustHint.svelte";
  import CiGuard from "#lib/components/CiGuard.svelte";
  import { backup, badge, health, type BackupOverview } from "#lib/backup";
  import { onReport } from "#lib/ciwatch";
  import { kindForm, kindName } from "#lib/forge";
  import { relativeTime } from "#lib/git";
  import { fmt } from "#lib/roadmap";
  import { byStatus, ideasApi, kindLabel, type Idea } from "#lib/ideas";
  import {
    checkState,
    formatWatchTime,
    securityWatch,
    totalFindings,
    type WatchProjectStatus,
  } from "#lib/securityWatch";
  import { t, said } from "#lib/i18n/index.svelte";
  import { takeFocus } from "#lib/focusTrap";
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
    type StageForecast,
  } from "#lib/projects.svelte";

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
  let watchStatus = $state<WatchProjectStatus | null>(null);

  let saving = $state<BackupOverview | null>(null);
  const saved = $derived(saving?.projects.find((p) => p.path === project.path) ?? null);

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

  async function loadWatch() {
    watchStatus = await securityWatch.status(project.path).catch(() => null);
  }

  async function loadBackup() {
    saving = await backup.overview().catch(() => null);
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
    loadWatch();
    loadBackup();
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

  let refreshedFix: number | null = null;
  // Der CI-Wächter kennt den neuesten Stand früher als der langsame Abruf.
  const stopWatch = onReport((r) => {
    if (r.path !== project.path) return;
    if (remote && r.status) remote = { ...remote, ci: r.status, ci_branch: r.branch };
    // Nach einer Reparatur: neuer Pull Request und neuer Commit gleich sichtbar.
    const done = r.fix?.outcome ? r.fix.id : null;
    if (done !== null && done !== refreshedFix) {
      refreshedFix = done;
      refresh();
    }
  });
  onDestroy(() => stopWatch.then((f) => f()).catch(() => {}));
  const stopSecWatch = securityWatch.onChanged((changedRepo) => {
    if (!changedRepo || changedRepo === project.path) void loadWatch();
  });
  onDestroy(() => stopSecWatch.then((f) => f()).catch(() => {}));

  const stopBackup = backup.onChanged(() => void loadBackup());
  onDestroy(() => stopBackup.then((f) => f()).catch(() => {}));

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
  const severityLabel = (s: string) =>
    t(s === "critical" ? "home.care.critical" : s === "warning" ? "home.care.warning" : "home.care.info");
  const healthLabel = (h: StageForecast["health"]) => t(`home.health.${h}`);
  const agentKind = (kind: string) => t(kind === "flow" ? "home.agents.feature" : kind === "ideas" ? "home.agents.ideas" : kind === "roadmap" ? "home.agents.roadmap" : kind === "ci-fix" ? "home.agents.ciFix" : kind === "review" ? "home.agents.review" : kind === "talks" ? "home.agents.talks" : kind === "journey" ? "nav.product" : kind === "automation" ? "nav.automations" : kind === "lead" ? "nav.lead" : kind === "upgrade" ? "upgrade.agentKind" : kind === "care" ? "health.agentKind" : kind === "explain" ? "explain.agentKind" : "home.agents.session");
</script>

<header class="head">
  <div class="title">
    {#if editing}
      <input
        class="ui-input rename"
        bind:value={newName}
        aria-label={t("home.nameLabel")}
        use:takeFocus
        onkeydown={(e) => { if (e.key === "Enter") saveName(); if (e.key === "Escape") editing = false; }}
        onblur={saveName}
      />
    {:else}
      <h1>{project.name}</h1>
      <button class="icon" title={t("home.rename")} aria-label={t("home.renameLabel")} onclick={startRename}>✎</button>
      {#if project.kind === "game"}<span class="ui-badge ui-neutral">{t("common.game")}</span>{/if}
    {/if}
  </div>
  <button class="ui-btn" onclick={refresh} disabled={loadingLocal || loadingRemote}>
    {loadingLocal || loadingRemote ? t("common.loading") : t("common.refresh")}
  </button>
</header>
<p class="ui-muted path" title={project.path}>{project.path}</p>

{#if project.missing}
  <div class="notice error" role="alert"><Pointed text={t("home.missing")} /></div>
{/if}
{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
<BudgetHint project={project.path} />
<TrustHint project={project.path} />

<section class="tiles" aria-label={t("home.metrics")}>
  <button class="tile" onclick={() => onNavigate("Roadmap")}>
    <span class="tile-label">{t("home.tile.roadmap")}</span>
    <span class="tile-value">{roadmap ? `${percent} %` : "–"}</span>
    <span class="tile-sub">{roadmap ? t("home.tile.tasks", { done: roadmap.tasks_done, total: roadmap.tasks_total }) : t("home.tile.notPlanned")}</span>
  </button>
  <button class="tile" onclick={() => onNavigate("Sitzungen")}>
    <span class="tile-label">{t("home.tile.agents")}</span>
    <span class="tile-value">{agents.length}</span>
    <span class="tile-sub">{agents.length ? t("home.tile.working") : t("home.tile.idle")}</span>
  </button>
  <button class="tile" onclick={() => onNavigate("Dienste")}>
    <span class="tile-label">{t("home.tile.openPrs", { pr: prShort })}</span>
    <span class="tile-value">{remote?.kind ? remote.pull_requests.length : "–"}</span>
    <span class="tile-sub">{remote?.kind ? kindName[remote.kind] : remote ? t("home.tile.noForge") : t("common.loading")}</span>
  </button>
  <div class="tile static">
    <span class="tile-label">{t("home.tile.ci")}</span>
    <span class="tile-value"><span class="ui-badge {ciClass(remote?.ci?.state ?? 'none')}">{remote?.ci ? ciLabel[remote.ci.state] : "–"}</span></span>
    <span class="tile-sub">{remote?.ci_branch ? t("home.tile.onBranch", { branch: remote.ci_branch }) : t("home.tile.lastCommit")}</span>
  </div>
</section>

<div class="grid">
  <section class="ui-card" aria-labelledby="h-roadmap">
    <div class="card-head">
      <h2 id="h-roadmap">{t("home.tile.roadmap")}</h2>
      <button class="link" onclick={() => onNavigate("Roadmap")}>{t("common.open")}</button>
    </div>
    {#if roadmap}
      <div class="bar" role="progressbar" aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100} aria-label={t("home.roadmap.progress")}>
        <span style="width: {percent}%"></span>
      </div>
      <p class="facts">
        <span><strong>{t("home.roadmap.done", { percent })}</strong></span>
        <span>{t("home.roadmap.inProgress", { n: roadmap.in_progress })}</span>
        {#if roadmap.blocked}<span class="warn-text">{t("home.roadmap.blocked", { n: roadmap.blocked })}</span>{/if}
        {#if roadmap.open_questions}<span>{t("home.roadmap.questions", { count: roadmap.open_questions })}</span>{/if}
      </p>
      {#if roadmap.next_goal}
        <p class="goal">
          <span class="ui-muted">{t("home.roadmap.nextGoal")}</span>
          <strong>{roadmap.next_goal.label}</strong>
          {#if roadmap.next_goal.date}<span class="ui-muted">{t("home.roadmap.until", { date: fmt(roadmap.next_goal.date) })}</span>{/if}
        </p>
      {/if}
      {#if roadmap.next_stage}
        <p class="goal">
          <span class="ui-muted">{roadmap.next_stage.short}</span>
          {#if roadmap.next_stage.forecast}<span>{t("home.roadmap.forecast", { date: fmt(roadmap.next_stage.forecast) })}</span>{/if}
          <span class="ui-badge {roadmap.next_stage.health === 'late' ? 'ui-err' : roadmap.next_stage.health === 'tight' ? 'ui-warn' : 'ui-ok'}">{healthLabel(roadmap.next_stage.health)}</span>
        </p>
      {/if}
      {#if roadmap.next_tasks.length}
        <h3>{t("home.roadmap.next")}</h3>
        <ul class="list">
          {#each roadmap.next_tasks as task (task.id)}
            <li>
              <span class="id">{task.id}</span>
              <span class="grow">{task.title}</span>
              {#if task.resume}<span class="ui-badge ui-warn">{t("home.roadmap.started")}</span>{/if}
            </li>
          {/each}
        </ul>
        <button class="ui-btn primary" onclick={() => onNavigate("Sitzungen")}>{t("home.roadmap.buildNext")}</button>
      {/if}
    {:else if local}
      <p class="ui-muted">{t("home.roadmap.none")}</p>
      <button class="ui-btn primary" onclick={() => onNavigate("Roadmap")}>{t("home.roadmap.plan")}</button>
    {:else}
      <p class="ui-muted">{t("common.loading")}</p>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-ideas">
    <div class="card-head">
      <h2 id="h-ideas">{t("ideas.homeTitle")}</h2>
      <button class="link" onclick={() => onNavigate("Ideen")}>{t("ideas.homeAll")}</button>
    </div>
    {#if ideas === null}
      <p class="ui-muted">{t("ideas.loading")}</p>
    {:else if ideas.length}
      <ul class="list">
        {#each ideas.slice(0, 3) as idea (idea.id)}
          <li>
            <span class="grow">{idea.title}</span>
            <span class="ui-badge ui-neutral">{kindLabel[idea.kind]}</span>
          </li>
        {/each}
      </ul>
      {#if ideas.length > 3}<p class="ui-muted small">{t("ideas.more", { count: ideas.length - 3 })}</p>{/if}
      <button class="ui-btn" onclick={() => onNavigate("Ideen")}>{t("ideas.homeReview")}</button>
    {:else}
      <p class="ui-muted">
        {ideasSearching
          ? t("ideas.homeSearching")
          : t("ideas.homeEmpty")}
      </p>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-agents">
    <div class="card-head">
      <h2 id="h-agents">{t("home.agents.title")}</h2>
      <button class="link" onclick={() => onNavigate("Sitzungen")}>{t("nav.sessions")}</button>
    </div>
    {#if agents.length}
      <ul class="list">
        {#each agents as agent (agent.key)}
          <li>
            <span class="pulse" aria-hidden="true"></span>
            <span class="grow">{agent.task || t("home.agents.noTask")}</span>
            <span class="ui-badge ui-neutral">{agentKind(agent.kind)}</span>
            <span class="ui-muted small">{since(agent.started)}</span>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="ui-muted">{t("home.agents.none")}</p>
      <button class="ui-btn" onclick={() => onNavigate("Sitzungen")}>{t("home.agents.build")}</button>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-prs">
    <div class="card-head">
      <h2 id="h-prs">{t("home.prs.title", { pr: prWord })}</h2>
      {#if remote?.repo}<span class="ui-muted small">{remote.repo}</span>{/if}
    </div>
    {#if !remote}
      <p class="ui-muted">{t("common.loading")}</p>
    {:else if !remote.kind}
      <p class="ui-muted">
        <Pointed text={git && !git.has_remote ? t("home.prs.noRemote") : remote.problem ? said(remote.problem) : t("home.prs.noForge")} />
      </p>
      {#if git?.has_remote}<button class="ui-btn" onclick={() => onNavigate("Dienste")}>{t("home.prs.connect")}</button>{/if}
    {:else if remote.pull_requests.length}
      <ul class="list">
        {#each remote.pull_requests.slice(0, 6) as pr (pr.number)}
          <li>
            <span class="id">#{pr.number}</span>
            <span class="grow" title="{pr.head} → {pr.base}">{pr.title}</span>
            {#if pr.draft}<span class="ui-badge ui-neutral">{t("common.draft")}</span>{/if}
            <span class="ui-muted small">{pr.author}</span>
            {#if pr.html_url}
              <button class="link small" onclick={() => copy(pr.html_url)}>{copied === pr.html_url ? t("common.copied") : t("common.link")}</button>
            {/if}
          </li>
        {/each}
      </ul>
      {#if remote.pull_requests.length > 6}
        <p class="ui-muted small">{t("home.prs.more", { n: remote.pull_requests.length - 6 })}</p>
      {/if}
    {:else}
      <p class="ui-muted">{t("home.prs.none", { pr: prWord })}</p>
    {/if}
    {#if remote?.kind && remote.problem}<p class="warn-text small"><Pointed text={said(remote.problem)} /></p>{/if}
  </section>

  <CiGuard path={project.path} />

  <section class="ui-card" aria-labelledby="h-care">
    <div class="card-head">
      <h2 id="h-care">{t("home.care.title")}</h2>
      <button class="link" onclick={() => onNavigate("Repo-Pflege")}>{t("nav.care")}</button>
    </div>
    {#if local?.hints.length}
      <ul class="list hints">
        {#each local.hints as hint}
          <li>
            <span class="ui-badge {severityClass(hint.severity)}">{severityLabel(hint.severity)}</span>
            <span class="grow"><Pointed text={said(hint.text)} /></span>
            <button class="link small" onclick={() => onNavigate(areaTarget[hint.area])}>{t("common.view")}</button>
          </li>
        {/each}
      </ul>
    {:else if local}
      <p class="ui-muted">{t("home.care.allGood")}</p>
    {:else}
      <p class="ui-muted">{t("common.loading")}</p>
    {/if}
    {#if watchStatus}
      {@const last = watchStatus.history[0] ?? null}
      {@const count = totalFindings(last)}
      <p class="watch-line small">
        <span class="ui-muted">{t("secwatch.homeLabel")}:</span>
        {#if !watchStatus.settings.enabled}
          <span class="ui-badge ui-neutral">{t("secwatch.homeOff")}</span>
        {:else if watchStatus.paused}
          <span class="ui-badge ui-warn">{t("secwatch.homePaused")}</span>
        {:else if !watchStatus.watched}
          <span class="ui-badge ui-neutral">{t("secwatch.homeExcluded")}</span>
        {:else if !last}
          <span class="ui-badge ui-neutral">{t("secwatch.homePending")}</span>
        {:else if checkState(last) === "partial"}
          <span class="ui-badge ui-warn">{t("secwatch.homePartial", { when: formatWatchTime(last.started) })}</span>
        {:else if checkState(last) === "issues"}
          <span class="ui-badge ui-err">{t("secwatch.homeIssues", { when: formatWatchTime(last.started), count })}</span>
        {:else}
          <span class="ui-badge ui-ok">{t("secwatch.homeClean", { when: formatWatchTime(last.started) })}</span>
        {/if}
      </p>
    {/if}
    {#if saving && saved}
      {@const state = health(saved, saving.enabled)}
      <p class="watch-line small">
        <span class="ui-muted">{t("backup.home")}:</span>
        <span class="ui-badge {badge[state]}">{t(`backup.health.${state}`)}</span>
        {#if saved.last_ok}<span class="ui-muted">{relativeTime(saved.last_ok)}</span>{/if}
        <button class="link small" onclick={() => onNavigate("Sicherung")}>{t("common.view")}</button>
      </p>
    {/if}
  </section>

  <section class="ui-card" aria-labelledby="h-git">
    <div class="card-head">
      <h2 id="h-git">{t("nav.git")}</h2>
      <div class="card-links">
        {#if git?.changes}<button class="link" onclick={() => onNavigate("Prüfen")}>{t("nav.review")}</button>{/if}
        <button class="link" onclick={() => onNavigate("Terminal")}>{t("nav.terminal")}</button>
        <button class="link" onclick={() => onNavigate("Git")}>{t("common.open")}</button>
      </div>
    </div>
    {#if git}
      <dl class="git">
        <dt>{t("home.git.branch")}</dt>
        <dd>{git.branch ?? t("home.git.detached")}{git.ahead || git.behind ? ` (↑${git.ahead} ↓${git.behind})` : ""}</dd>
        <dt>{t("home.git.changes")}</dt>
        <dd>{git.changes ? t("home.git.changed", { count: git.changes }) : t("home.git.clean")}</dd>
        <dt>{t("home.git.lastCommit")}</dt>
        <dd>{git.last_commit ? `${git.last_commit.summary} · ${relativeTime(git.last_commit.time)}` : t("home.git.noCommit")}</dd>
      </dl>
    {:else if local}
      <p class="ui-muted">{t("home.git.noRepo")}</p>
    {:else}
      <p class="ui-muted">{t("common.loading")}</p>
    {/if}
  </section>
</div>

<style>
  .head { margin-bottom: 0; }
  .title { display: flex; align-items: center; gap: 8px; }
  .title h1 { margin: 0; }
  .rename { font-size: 20px; font-weight: 600; width: 360px; }
  .icon { all: unset; cursor: pointer; color: var(--text-subtle); padding: 2px 6px; border-radius: 6px; }
  .icon:hover { background: #f4f4f5; color: inherit; }
  .path { margin: 4px 0 20px; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tiles { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; margin-bottom: 16px; }
  .tile { all: unset; box-sizing: border-box; display: flex; flex-direction: column; gap: 2px; padding: 14px 16px; background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; cursor: pointer; }
  .tile.static { cursor: default; }
  .tile:not(.static):hover { border-color: #d4d4d8; }
  .tile:focus-visible, .link:focus-visible, .icon:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .tile-label { font-size: 12px; color: var(--text-muted); }
  .tile-value { font-size: 22px; font-weight: 600; font-variant-numeric: tabular-nums; min-height: 30px; display: flex; align-items: center; }
  .tile-value .ui-badge { font-size: 13px; }
  .tile-sub { font-size: 12px; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px; align-items: start; }
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; margin-bottom: 12px; }
  .card-head h2 { margin: 0; }
  .card-links { display: flex; gap: 12px; align-items: center; }
  h3 { font-size: 12px; font-weight: 600; color: var(--text-muted); text-transform: uppercase; letter-spacing: .03em; margin: 16px 0 6px; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; font-size: 13px; }
  .small { font-size: 12px; }
  .bar { height: 8px; border-radius: 999px; background: #f4f4f5; overflow: hidden; }
  .bar span { display: block; height: 100%; background: #16a34a; border-radius: 999px; transition: width .3s; }
  .facts { display: flex; flex-wrap: wrap; gap: 6px 16px; margin: 10px 0 0; font-size: 13px; }
  .goal { display: flex; align-items: baseline; gap: 8px; margin: 10px 0 0; flex-wrap: wrap; }
  .warn-text { color: var(--warn-fg); }
  .watch-line { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin: 10px 0 0; }
  .list { list-style: none; margin: 0 0 12px; padding: 0; }
  .list li { display: flex; align-items: center; gap: 10px; padding: 7px 0; border-bottom: 1px solid #f4f4f5; }
  .list li:last-child { border-bottom: 0; }
  .grow { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .id { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--text-muted); }
  .hints .grow { white-space: normal; }
  .pulse { width: 8px; height: 8px; border-radius: 50%; background: #16a34a; flex: none; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { box-shadow: 0 0 0 5px rgba(22, 163, 74, 0.15); } }
  dl.git { margin: 0; grid-template-columns: 120px 1fr; }
  dl.git dd { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  @media (max-width: 980px) {
    .tiles { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .grid { grid-template-columns: 1fr; }
  }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .tile { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .bar { background: #27272a; }
    :global(:root:not([data-theme="light"])) .list li { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .icon:hover { background: #27272a; }
  }
  :global(:root[data-theme="dark"]) .tile { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .bar { background: #27272a; }
  :global(:root[data-theme="dark"]) .list li { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .icon:hover { background: #27272a; }
</style>
