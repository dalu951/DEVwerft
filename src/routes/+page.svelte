<script lang="ts">
  import CareView from "$lib/components/CareView.svelte";
  import CompanionView from "$lib/components/CompanionView.svelte";
  import FilesView from "$lib/components/FilesView.svelte";
  import ForgeView from "$lib/components/ForgeView.svelte";
  import GitView from "$lib/components/GitView.svelte";
  import NewProject from "$lib/components/NewProject.svelte";
  import ModelsView from "$lib/components/ModelsView.svelte";
  import ProjectHome from "$lib/components/ProjectHome.svelte";
  import ProjectSwitcher from "$lib/components/ProjectSwitcher.svelte";
  import RoadmapView from "$lib/components/RoadmapView.svelte";
  import Sessions from "$lib/Sessions.svelte";
  import Setup from "$lib/Setup.svelte";
  import SkillBrowser from "$lib/SkillBrowser.svelte";
  import { editors } from "$lib/files.svelte";
  import { belongsTo, projectApi, workspace, type RunningAgent } from "$lib/projects.svelte";

  // Bereiche, die auf dem gewählten Projekt arbeiten, und solche für alle Projekte.
  const projectSections = ["Übersicht", "Sitzungen", "Dateien", "Roadmap", "Git", "Repo-Pflege"] as const;
  const globalSections = ["Neues Projekt", "Skills", "Dienste", "Modelle", "Handy", "Einrichtung"] as const;
  type Section = (typeof projectSections)[number] | (typeof globalSections)[number];
  const needsProject = (s: Section) => (projectSections as readonly string[]).includes(s);

  let active = $state<Section>("Übersicht");
  let agents = $state<RunningAgent[]>([]);
  const project = $derived(workspace.active);
  const projectAgents = $derived(project ? agents.filter((a) => belongsTo(project.path, a.workdir)) : []);

  workspace.load();

  // „Im Editor öffnen“ aus Git, Prüfen oder Reviews wechselt in die Dateiansicht.
  $effect(() => {
    if (editors.jump && project && editors.jump.root === project.path) active = "Dateien";
  });

  // Laufende Agenten für Seitenleiste und Startseite.
  $effect(() => {
    let stopped = false;
    const poll = async () => {
      try {
        const list = await projectApi.agents();
        if (!stopped) agents = list;
      } catch {
        // Ohne Backend (z. B. im Browser) bleibt die Liste leer.
      }
    };
    poll();
    const timer = setInterval(poll, 4_000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  });

  // Neue Projekte werden aufgenommen, gewählt und in der Sitzungsansicht geöffnet.
  async function startSession(path: string) {
    await workspace.add(path);
    active = "Sitzungen";
  }

  function addCreated(path: string) {
    workspace.add(path).catch((err) => (workspace.error = String(err)));
  }

  async function addFolder() {
    try {
      await workspace.addFromDialog();
    } catch (err) {
      workspace.error = String(err);
    }
  }
</script>

<div class="shell">
  <nav aria-label="Hauptbereiche">
    <div class="brand"><img src="/favicon.svg" alt="" width="22" height="22" />DEVwerft</div>
    <ProjectSwitcher agents={agents} onNewProject={() => (active = "Neues Projekt")} />
    {#each projectSections as section}
      <button class:active={active === section} onclick={() => (active = section)} disabled={!project && section !== "Übersicht"}>
        {section}
        {#if section === "Dateien" && project && editors.dirtyCount(project.path)}<span class="count unsaved" title="Ungespeicherte Dateien">{editors.dirtyCount(project.path)}</span>{/if}
        {#if section === "Sitzungen" && projectAgents.length}<span class="count" title="Agenten arbeiten gerade">{projectAgents.length}</span>{/if}
      </button>
    {/each}
    <div class="nav-group">Allgemein</div>
    {#each globalSections as section}
      <button class:active={active === section} onclick={() => (active = section)}>{section}</button>
    {/each}
  </nav>

  <main class:wide={active === "Dateien" && !!project}>
    {#if workspace.error}<div class="notice error" role="alert">{workspace.error}</div>{/if}
    {#if needsProject(active) && !project}
      {#if workspace.loaded}
        <section class="card empty welcome">
          <img src="/favicon.svg" alt="" width="40" height="40" />
          <h1>Willkommen in der DEVwerft</h1>
          <p class="muted">
            Wähle ein Projekt, an dem du arbeiten willst. Roadmap, Agenten, Git und Pflege beziehen sich dann
            alle auf dieses Projekt. Du kannst jederzeit oben links wechseln.
          </p>
          <div class="welcome-actions">
            <button class="primary" onclick={addFolder}>Vorhandenen Ordner hinzufügen …</button>
            <button class="secondary" onclick={() => (active = "Neues Projekt")}>Neues Projekt anlegen</button>
          </div>
        </section>
      {/if}
    {:else if project && needsProject(active)}
      <!-- Beim Projektwechsel startet jeder Bereich frisch mit dem neuen Ordner. -->
      {#key project.id}
        {#if active === "Übersicht"}
          <ProjectHome {project} agents={projectAgents} onNavigate={(s) => (active = s)} />
        {:else if active === "Sitzungen"}
          <Sessions {project} />
        {:else if active === "Dateien"}
          <FilesView root={project.path} />
        {:else if active === "Roadmap"}
          <RoadmapView repo={project.path} />
        {:else if active === "Git"}
          <GitView repo={project.path} />
        {:else if active === "Repo-Pflege"}
          <CareView repo={project.path} />
        {/if}
      {/key}
    {:else if active === "Neues Projekt"}
      <NewProject onStartSession={startSession} onCreated={addCreated} />
    {:else if active === "Einrichtung"}
      <Setup />
    {:else if active === "Skills"}
      <SkillBrowser />
    {:else if active === "Dienste"}
      <ForgeView />
    {:else if active === "Modelle"}
      <ModelsView />
    {:else if active === "Handy"}
      <CompanionView />
    {/if}
  </main>
</div>

<style>
  nav { position: sticky; top: 0; height: 100vh; box-sizing: border-box; z-index: 10; }
  .nav-group { font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: #a1a1aa; padding: 18px 10px 6px; }
  nav button { display: flex; align-items: center; justify-content: space-between; }
  nav button:disabled { opacity: 0.45; cursor: default; }
  nav button:disabled:hover { background: transparent; }
  .count { font-size: 11px; font-weight: 600; min-width: 18px; height: 18px; padding: 0 5px; box-sizing: border-box; border-radius: 999px; background: #16a34a; color: #fff; display: grid; place-items: center; }
  .count.unsaved { background: #2563eb; }
  main.wide { padding: 0; max-width: none; }
  .welcome { max-width: 560px; margin: 40px auto; }
  .welcome h1 { margin: 16px 0 8px; }
  .welcome-actions { display: flex; gap: 10px; justify-content: center; margin-top: 20px; }
</style>
