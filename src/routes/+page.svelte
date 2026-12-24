<script lang="ts">
  import LazyView from "#lib/components/LazyView.svelte";
  import ProjectHome from "#lib/components/ProjectHome.svelte";
  import ProjectSwitcher from "#lib/components/ProjectSwitcher.svelte";
  import { editors } from "#lib/files.svelte";
  import UpdateNotice from "#lib/components/UpdateNotice.svelte";
  import { belongsTo, projectApi, workspace, type RunningAgent } from "#lib/projects.svelte";
  import BudgetDialog from "#lib/components/BudgetDialog.svelte";
  import TrustDialog from "#lib/components/TrustDialog.svelte";
  import DamagedNotice from "#lib/components/DamagedNotice.svelte";
  import WebLinks from "#lib/components/WebLinks.svelte";
  import CrashReportDialog from "#lib/components/CrashReportDialog.svelte";
  import { crashReport } from "#lib/crashReport.svelte";
  import { watchUiErrors } from "#lib/diagnostics";
  import CommandPalette from "#lib/components/CommandPalette.svelte";
  import AllProjectsModal from "#lib/components/AllProjectsModal.svelte";
  import Onboarding from "#lib/components/Onboarding.svelte";
  import { onboarding } from "#lib/onboarding.svelte";
  import { pendingIssue } from "#lib/flowIssue.svelte";
  import type { TriageItem } from "#lib/care";
  import type { Command } from "#lib/commands";
  import { LOCALES, i18n, t, tIn, type MessageKey } from "#lib/i18n/index.svelte";
  import { inbox, inboxApi, sectionOf, type InboxItem } from "#lib/inbox.svelte";
  import { ensureTrusted } from "#lib/trust.svelte";
  import { prefs } from "#lib/prefs.svelte";
  import { theme, type ThemeMode } from "#lib/theme.svelte";

  // Bereiche, die auf dem gewählten Projekt arbeiten, und solche für alle Projekte.
  const projectSections = ["Mein Produkt", "Übersicht", "Projektleitung", "Sitzungen", "Verlauf", "Prüfen", "Dateien", "Roadmap", "Ideen", "Design", "Git", "Terminal", "Automationen", "Repo-Pflege", "Gelernt"] as const;
  // Steht über allem: was in irgendeinem Projekt auf den Menschen wartet (ADR-0062).
  const INBOX = "Wartet auf dich";
  const globalSections = ["Neues Projekt", "Skills", "MCP-Server", "Dienste", "Modelle", "Sicherung", "Handy", "Einrichtung", "Handbuch"] as const;
  type Section = (typeof projectSections)[number] | (typeof globalSections)[number] | typeof INBOX;
  // Einsteiger sehen nur, was sie brauchen (ADR-0039). Alles andere bleibt einen
  // Klick und die Befehlspalette entfernt.
  const simpleSections: readonly Section[] = ["Mein Produkt", "Übersicht", "Design", "Sicherung", "Einrichtung", "Handbuch"];
  const visible = (s: Section) => !prefs.simple || simpleSections.includes(s) || s === active;
  // „Mein Produkt“ beginnt mit der Idee, ein Projekt entsteht erst daraus.
  const needsProject = (s: Section) => s !== "Mein Produkt" && (projectSections as readonly string[]).includes(s);
  const sectionLabel: Record<Section, MessageKey> = {
    [INBOX]: "nav.inbox",
    "Mein Produkt": "nav.product",
    Übersicht: "nav.overview",
    Projektleitung: "nav.lead",
    Sitzungen: "nav.sessions",
    Verlauf: "nav.history",
    Dateien: "nav.files",
    "Prüfen": "nav.review",
    Roadmap: "nav.roadmap",
    Ideen: "nav.ideas",
    Design: "nav.design",
    Git: "nav.git",
    Terminal: "nav.terminal",
    Automationen: "nav.automations",
    "Repo-Pflege": "nav.care",
    Gelernt: "nav.learned",
    "Neues Projekt": "nav.newProject",
    Skills: "nav.skills",
    "MCP-Server": "nav.mcp",
    Dienste: "nav.forges",
    Modelle: "nav.models",
    Sicherung: "nav.backup",
    Handy: "nav.companion",
    Einrichtung: "nav.setup",
    Handbuch: "nav.handbook",
  };

  const allSections: readonly Section[] = [INBOX, ...projectSections, ...globalSections];
  function sectionFromHash(): Section | null {
    const raw = globalThis.location?.hash?.replace(/^#/, "");
    if (!raw) return null;
    try {
      const decoded = decodeURIComponent(raw);
      return (allSections as readonly string[]).includes(decoded) ? (decoded as Section) : null;
    } catch {
      return null;
    }
  }

  let active = $state<Section>(sectionFromHash() ?? (prefs.simple ? "Mein Produkt" : "Übersicht"));
  let agents = $state<RunningAgent[]>([]);
  let backendFailures = 0;
  let backendOffline = $state(false);
  // Rückmeldung aus der Prüfung, die als nächste Aufgabe in der Sitzung landet.
  let sessionDraft = $state<string | null>(null);
  let showAllProjects = $state(false);
  const project = $derived(workspace.active);
  const projectAgents = $derived(project ? agents.filter((a) => belongsTo(project.path, a.workdir)) : []);

  $effect(() => {
    const target = `#${encodeURIComponent(active)}`;
    if (globalThis.location && globalThis.location.hash !== target) {
      globalThis.history?.replaceState?.(null, "", target);
    }
  });

  $effect(() => {
    const onHash = () => {
      const next = sectionFromHash();
      if (next && next !== active) active = next;
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  });

  workspace.load().then(() => onboarding.check(workspace.projects.length));

  $effect(() => inbox.start());
  // Mitteilungen erscheinen in der Sprache der Oberfläche.
  $effect(() => {
    inboxApi.language(i18n.locale).catch(() => {});
  });
  // „Mein Produkt“ zeigt sein Ergebnis selbst, dann ist es gesehen.
  $effect(() => {
    if (active !== "Mein Produkt" || !project) return;
    inbox.show({ place: "product", project: project.path, record: null });
    return () => inbox.show(null);
  });

  /** Vom Posteingang dorthin, wo es weitergeht. */
  async function openWaiting(item: InboxItem) {
    if (item.project) {
      const found = workspace.projects.find((p) => p.path === item.project);
      if (!found) throw new Error(t("inbox.gone"));
      // Die Freigabe braucht keinen Umweg über eine andere Ansicht.
      if (item.place === "trust") return ensureTrusted(item.project);
      await workspace.activate(found.id);
      inbox.target = { place: item.place, project: item.project, record: item.record };
    }
    active = sectionOf(item.place);
    if (item.kind === "done") await inbox.dismiss([item.id]).catch(() => {});
  }

  crashReport.check();
  $effect(() => watchUiErrors(window));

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
        if (!stopped) {
          agents = list;
          backendFailures = 0;
          backendOffline = false;
        }
      } catch {
        if (!stopped) {
          backendFailures += 1;
          if (backendFailures >= 2 && "__TAURI_INTERNALS__" in globalThis) {
            backendOffline = true;
          }
        }
      }
    };
    poll();
    const timer = setInterval(poll, 4_000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  });

  let palette = $state<ReturnType<typeof CommandPalette> | null>(null);
  const isMac = globalThis.navigator?.platform?.startsWith("Mac") ?? false;

  // Befehle der Palette, frisch bei jedem Öffnen und jeder Eingabe.
  function paletteCommands(): Command[] {
    const other = i18n.locale === "de" ? "en" : "de";
    const goto = t("palette.group.goto");
    const sections: Section[] = [INBOX, ...(project ? projectSections : (["Mein Produkt", "Übersicht"] as const)), ...globalSections];
    const commands: Command[] = sections.map((s) => ({
      id: `goto:${s}`,
      title: t(sectionLabel[s]),
      group: goto,
      keywords: [tIn(other, sectionLabel[s])],
      run: () => (active = s),
    }));
    const projects = t("palette.group.projects");
    for (const p of workspace.projects.filter((p) => p.id !== workspace.activeId && !p.missing)) {
      commands.push({
        id: `project:${p.id}`,
        title: t("palette.switchTo", { name: p.name }),
        group: projects,
        keywords: [p.name, p.path],
        hint: p.path,
        run: () => workspace.activate(p.id).catch((err) => (workspace.error = String(err))),
      });
    }
    commands.push(
      {
        id: "project:all",
        title: t("palette.allProjects"),
        group: projects,
        keywords: [tIn(other, "palette.allProjects")],
        run: () => (showAllProjects = true),
      },
      { id: "project:add", title: t("palette.addFolder"), group: projects, keywords: [tIn(other, "palette.addFolder")], run: addFolder },
      {
        id: "project:new",
        title: t("palette.newProject"),
        group: projects,
        keywords: [tIn(other, "palette.newProject")],
        run: () => (active = "Neues Projekt"),
      },
    );
    commands.push({
      id: "simple",
      title: t(prefs.simple ? "nav.allTools" : "nav.simple"),
      group: t("palette.group.settings"),
      keywords: [tIn(other, prefs.simple ? "nav.allTools" : "nav.simple")],
      run: () => prefs.setSimple(!prefs.simple),
    });
    commands.push({
      id: "onboarding",
      title: t("onboarding.restart"),
      group: t("palette.group.settings"),
      keywords: [tIn(other, "onboarding.restart")],
      run: () => onboarding.start(),
    });
    for (const mode of (["system", "light", "dark"] as ThemeMode[]).filter((m) => m !== theme.mode)) {
      commands.push({
        id: `theme:${mode}`,
        title: t("palette.theme", { theme: t(`setup.theme.${mode}`) }),
        group: t("palette.group.settings"),
        keywords: [tIn(other, "palette.theme", { theme: tIn(other, `setup.theme.${mode}`) }), mode],
        run: () => theme.set(mode),
      });
    }
    for (const l of LOCALES.filter((l) => l !== i18n.locale)) {
      commands.push({
        id: `language:${l}`,
        title: t("palette.language", { language: t(`language.${l}`) }),
        group: t("palette.group.settings"),
        keywords: [tIn(other, "palette.language", { language: t(`language.${l}`) })],
        run: () => i18n.set(l),
      });
    }
    return commands;
  }

  // Neue Projekte werden aufgenommen, gewählt und in der gewünschten Ansicht geöffnet.
  async function startSession(path: string) {
    await workspace.add(path);
    active = "Sitzungen";
  }

  async function openCreatedSection(path: string, section: "Dateien" | "Roadmap") {
    await workspace.add(path);
    active = section;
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

<div class="shell" inert={onboarding.open}>
  <nav aria-label={t("nav.label")}>
    <div class="brand"><img src="/favicon.svg" alt="" width="22" height="22" />DEVwerft</div>
    <ProjectSwitcher agents={agents} onNewProject={() => (active = "Neues Projekt")} onShowAll={() => (showAllProjects = true)} />
    <button class="inbox" class:active={active === INBOX} onclick={() => (active = INBOX)}>
      {t("nav.inbox")}
      {#if inbox.open.length}<span class="count waiting">{inbox.open.length}</span>{/if}
    </button>
    {#each projectSections.filter(visible) as section (section)}
      <button class:active={active === section} onclick={() => (active = section)} disabled={!project && section !== "Übersicht" && section !== "Mein Produkt"}>
        {t(sectionLabel[section])}
        {#if section === "Dateien" && project && editors.dirtyCount(project.path)}<span class="count unsaved" title={t("nav.unsavedFiles")}>{editors.dirtyCount(project.path)}</span>{/if}
        {#if section === "Sitzungen" && projectAgents.length}<span class="count" title={t("nav.agentsRunning")}>{projectAgents.length}</span>{/if}
      </button>
    {/each}
    <div class="nav-group">{t("nav.general")}</div>
    {#each globalSections.filter(visible) as section (section)}
      <button class:active={active === section} onclick={() => (active = section)}>{t(sectionLabel[section])}</button>
    {/each}
    <button class="view-btn" onclick={() => prefs.setSimple(!prefs.simple)}>{t(prefs.simple ? "nav.allTools" : "nav.simple")}</button>
    <button class="palette-btn" onclick={() => palette?.show()}>
      {t("palette.open")}<kbd>{isMac ? "⌘K" : `${t("palette.ctrl")} K`}</kbd>
    </button>
    <UpdateNotice />
  </nav>

  <main class:wide={active === "Dateien" && !!project}>
    {#if backendOffline}<div class="notice error" role="alert">{t("companion.unreachable", { name: "DEVwerft" })}</div>{/if}
    <DamagedNotice />
    <WebLinks />
    {#if workspace.error}<div class="notice error" role="alert">{workspace.error}</div>{/if}
    {#if needsProject(active) && !project}
      {#if workspace.loaded}
        <section class="card empty welcome">
          <img src="/favicon.svg" alt="" width="40" height="40" />
          <h1>{t("welcome.title")}</h1>
          <p class="muted">{t("welcome.text")}</p>
          <div class="welcome-actions">
            <button class="primary" onclick={() => (active = "Mein Produkt")}>{t("welcome.idea")}</button>
            <button class="secondary" onclick={addFolder}>{t("welcome.addFolder")}</button>
            <button class="secondary" onclick={() => (active = "Neues Projekt")}>{t("welcome.newProject")}</button>
          </div>
        </section>
      {/if}
    {:else if project && needsProject(active)}
      <!-- Beim Projektwechsel startet jeder Bereich frisch mit dem neuen Ordner. -->
      {#key project.id}
        {#if active === "Übersicht"}
          <ProjectHome {project} agents={projectAgents} onNavigate={(s) => (active = s)} />
        {:else if active === "Projektleitung"}
          <LazyView name="LeadView" load={() => import("#lib/components/LeadView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp project={project.path} onNavigate={(s) => (active = s)} />{/snippet}
          </LazyView>
        {:else if active === "Sitzungen"}
          <LazyView name="Sessions" load={() => import("#lib/Sessions.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp {project} draft={sessionDraft} onDraftTaken={() => (sessionDraft = null)} onReview={() => (active = "Prüfen")} onHistory={() => (active = "Verlauf")} />{/snippet}
          </LazyView>
        {:else if active === "Verlauf"}
          <LazyView name="HistoryView" load={() => import("#lib/components/HistoryView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp {project} onNavigate={(s) => (active = s)} />{/snippet}
          </LazyView>
        {:else if active === "Dateien"}
          <LazyView name="FilesView" load={() => import("#lib/components/FilesView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp root={project.path} />{/snippet}
          </LazyView>
        {:else if active === "Prüfen"}
          <LazyView name="ReviewView" load={() => import("#lib/components/ReviewView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}
              <Comp
                repo={project.path}
                onSendToAgent={(prompt) => {
                  sessionDraft = prompt;
                  active = "Sitzungen";
                }}
                onCommit={() => (active = "Git")}
              />
            {/snippet}
          </LazyView>
        {:else if active === "Roadmap"}
          <LazyView name="RoadmapView" load={() => import("#lib/components/RoadmapView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp repo={project.path} />{/snippet}
          </LazyView>
        {:else if active === "Ideen"}
          <LazyView name="IdeasView" load={() => import("#lib/components/IdeasView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp repo={project.path} onNavigate={(s) => (active = s)} />{/snippet}
          </LazyView>
        {:else if active === "Design"}
          <LazyView name="DesignView" load={() => import("#lib/components/DesignView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp repo={project.path} onNavigate={(s) => (active = s)} />{/snippet}
          </LazyView>
        {:else if active === "Git"}
          <LazyView name="GitView" load={() => import("#lib/components/GitView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp repo={project.path} onNavigate={(s) => (active = s)} />{/snippet}
          </LazyView>
        {:else if active === "Terminal"}
          <LazyView name="TerminalView" load={() => import("#lib/components/TerminalView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp repo={project.path} />{/snippet}
          </LazyView>
        {:else if active === "Automationen"}
          <LazyView name="AutomationsView" load={() => import("#lib/components/AutomationsView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp project={project.path} onNavigate={(s) => (active = s)} />{/snippet}
          </LazyView>
        {:else if active === "Repo-Pflege"}
          <LazyView name="CareView" load={() => import("#lib/components/CareView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}
              <Comp
                repo={project.path}
                onBuildIssue={(item: TriageItem) => {
                  pendingIssue.set(project.path, {
                    number: item.issue.number,
                    title: item.issue.title,
                    url: item.issue.html_url,
                    labels: item.issue.labels,
                    body: item.issue.body,
                  });
                  active = "Sitzungen";
                }}
              />
            {/snippet}
          </LazyView>
        {:else if active === "Gelernt"}
          <LazyView name="LearnView" load={() => import("#lib/components/LearnView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp repo={project.path} />{/snippet}
          </LazyView>
        {/if}
      {/key}
    {:else if active === "Mein Produkt"}
      {#if workspace.loaded}
        {#key project?.id}
          <LazyView name="JourneyView" load={() => import("#lib/components/JourneyView.svelte").then((m) => m.default)}>
            {#snippet children(Comp)}<Comp {project} onNavigate={(s) => (active = s)} />{/snippet}
          </LazyView>
        {/key}
      {/if}
    {:else if active === INBOX}
      <LazyView name="InboxView" load={() => import("#lib/components/InboxView.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp onOpen={openWaiting} />{/snippet}
      </LazyView>
    {:else if active === "Neues Projekt"}
      <LazyView name="NewProject" load={() => import("#lib/components/NewProject.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp onStartSession={startSession} onCreated={addCreated} onOpenSection={openCreatedSection} />{/snippet}
      </LazyView>
    {:else if active === "Einrichtung"}
      <LazyView name="Setup" load={() => import("#lib/Setup.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp onModels={() => (active = "Modelle")} />{/snippet}
      </LazyView>
    {:else if active === "Handbuch"}
      <LazyView name="HandbookView" load={() => import("#lib/components/HandbookView.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp />{/snippet}
      </LazyView>
    {:else if active === "Skills"}
      <LazyView name="SkillBrowser" load={() => import("#lib/SkillBrowser.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp {project} />{/snippet}
      </LazyView>
    {:else if active === "MCP-Server"}
      {#key project?.id}
        <LazyView name="McpView" load={() => import("#lib/components/McpView.svelte").then((m) => m.default)}>
          {#snippet children(Comp)}<Comp {project} />{/snippet}
        </LazyView>
      {/key}
    {:else if active === "Dienste"}
      <LazyView name="ForgeView" load={() => import("#lib/components/ForgeView.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp />{/snippet}
      </LazyView>
    {:else if active === "Modelle"}
      <LazyView name="ModelsView" load={() => import("#lib/components/ModelsView.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp />{/snippet}
      </LazyView>
    {:else if active === "Sicherung"}
      <LazyView name="BackupView" load={() => import("#lib/components/BackupView.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp onNavigate={(s) => (active = s)} />{/snippet}
      </LazyView>
    {:else if active === "Handy"}
      <LazyView name="CompanionView" load={() => import("#lib/components/CompanionView.svelte").then((m) => m.default)}>
        {#snippet children(Comp)}<Comp />{/snippet}
      </LazyView>
    {/if}
  </main>
</div>

<BudgetDialog />
<TrustDialog />
{#if !onboarding.open}<CrashReportDialog />{/if}
<CommandPalette bind:this={palette} commands={paletteCommands} />
<AllProjectsModal open={showAllProjects} onClose={() => (showAllProjects = false)} />
{#if onboarding.open}
  <Onboarding onNavigate={(s) => (active = s)} />
{/if}

<style>
  nav { position: sticky; top: 0; height: 100vh; box-sizing: border-box; z-index: 10; display: flex; flex-direction: column; overflow-y: auto; }
  .nav-group { font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: var(--text-subtle); padding: 18px 10px 6px; }
  nav button { display: flex; align-items: center; justify-content: space-between; }
  nav button:disabled { opacity: 0.45; cursor: default; }
  nav button:disabled:hover { background: transparent; }
  .count { font-size: 11px; font-weight: 600; min-width: 18px; height: 18px; padding: 0 5px; box-sizing: border-box; border-radius: 999px; background: #16a34a; color: #fff; display: grid; place-items: center; }
  .count.unsaved { background: #2563eb; }
  .count.waiting { background: var(--warn-bg); color: var(--warn-fg); }
  nav .inbox { margin-bottom: 8px; }
  main.wide { padding: 0; max-width: none; }
  .view-btn { margin-top: 14px; color: var(--text-muted); }
  .palette-btn { margin-top: 14px; color: var(--text-muted); }
  kbd { font: inherit; font-size: 11px; padding: 1px 6px; border: 1px solid var(--border); border-radius: 5px; color: var(--text-muted); }
  .welcome { max-width: 560px; margin: 40px auto; }
  .welcome h1 { margin: 16px 0 8px; }
  .welcome-actions { display: flex; flex-wrap: wrap; gap: 10px; justify-content: center; margin-top: 20px; }
</style>
