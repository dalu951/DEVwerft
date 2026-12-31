<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import { Channel, invoke } from "#lib/tauri";
  import { AttachmentDraft } from "#lib/attachments.svelte";
  import { withBudget } from "#lib/budget.svelte";
  import {
    agentNames,
    hooksConsent,
    toolLabel,
    type Autonomy,
    type HarnessInfo,
    type HarnessKind,
  } from "#lib/harness";
  import {
    PHASES,
    applyEvent,
    emptyView,
    flowApi,
    issueLabel,
    ownGoal,
    replay,
    type FlowEvent,
    type FlowRecord,
    type FlowRequest,
    type FlowResult,
    type FlowSummary,
    type LinkedIssue,
    type NextTask,
  } from "#lib/flow";
  import { mergeHidden, type Hidden } from "#lib/foreign";
  import { pendingIssue } from "#lib/flowIssue.svelte";
  import { inbox, inboxApi } from "#lib/inbox.svelte";
  import { newHistoryId, spentLine, statusClass, statusLabel, when } from "#lib/history";
  import {
    RESEARCH_STEPS,
    stepHint,
    stepTitle,
    applyResearchEvent,
    emptyResearch,
    type KnowledgeHit,
    type Planned,
    type ResearchEvent,
    type ResearchReport,
    type ResearchRequest,
    type Route,
  } from "#lib/research";
  import Attachments from "#lib/components/Attachments.svelte";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import ResumeCard from "#lib/components/ResumeCard.svelte";
  import { resumeApi } from "#lib/resume.svelte";
  import LudmanagerConnect from "./LudmanagerConnect.svelte";
  import ResearchResult from "./ResearchResult.svelte";

  import AlarmList from "#lib/components/proof/AlarmList.svelte";
  import ProofResult from "#lib/components/proof/ProofResult.svelte";
  import type { Alarm, ProofState } from "#lib/proof.svelte";

  type Result = FlowResult;

  const PUBLISH_KEY = "devwerft.flow.publish";
  const RESEARCH_KEY = "devwerft.flow.research";
  const PROVE_KEY = "devwerft.flow.prove";

  let harnesses = $state<HarnessInfo[] | null>(null);
  let harness = $state<HarnessKind | null>(null);
  // Der Ablauf arbeitet im gewählten Projekt (ADR-0016).
  let { workdir, onHistory }: { workdir: string; onHistory?: () => void } = $props();
  let autonomy = $state<Autonomy>("careful");
  let publish = $state(globalThis.localStorage?.getItem(PUBLISH_KEY) !== "false");
  // Kostet Rechenzeit, deshalb nur auf Wunsch (ADR-0083).
  let probing = $state(globalThis.localStorage?.getItem(PROVE_KEY) === "true");
  let goal = $state("");
  const attached = new AttachmentDraft();
  let tasks = $state<NextTask[]>([]);
  let selected = $state<NextTask | null>(null);
  let openIssues = $state<LinkedIssue[]>([]);
  let selectedIssue = $state<LinkedIssue | null>(null);
  let currentIssue = $state<LinkedIssue | null>(null);

  let view = $state(emptyView());
  let started = $state(false);
  let running = $state(false);
  let overBudget = false;
  let stopping = $state(false);
  let flowId = $state<number | null>(null);
  let plan = $state<string | null>(null);
  let result = $state<Result | null>(null);
  let currentGoal = $state("");
  let error = $state<string | null>(null);
  let copied = $state(false);

  // Forschung vor dem Ablauf (ADR-0030): Devwerft entscheidet selbst, was nötig ist.
  let researchFirst = $state(globalThis.localStorage?.getItem(RESEARCH_KEY) !== "false");
  let stage = $state<"research" | "flow">("flow");
  let research = $state(emptyResearch());
  let researchActivity = $state<string | null>(null);
  let researchId = $state<number | null>(null);
  let report = $state<ResearchReport | null>(null);
  let route = $state<Route>("direct");
  let context = $state<string | null>(null);
  let hits = $state<KnowledgeHit[]>([]);
  /** Was im Issue oder im Wissen versteckt war (ADR-0046). */
  let hidden = $state<Hidden[]>([]);
  /** Tests, die fehlen oder nicht mehr laufen, und was die Probe ergab (ADR-0083). */
  let alarms = $state<Alarm[]>([]);
  let proof = $state<ProofState | null>(null);
  let planned = $state<Planned | null>(null);
  /** Roadmap-Aufgaben aus der Forschung, die noch gebaut werden. */
  let queue = $state<string[]>([]);
  let taskIndex = $state(0);

  // Verlauf (ADR-0024): jeder Ablauf bleibt erhalten. Ein laufender Ablauf
  // arbeitet beim Ansichtswechsel weiter und wird wieder angehängt.
  let historyId = $state<string | null>(null);
  let flows = $state<FlowSummary[] | null>(null);
  let confirmDelete = $state<string | null>(null);
  // Ein abgeschlossener Ablauf aus dem Verlauf, nur zum Ansehen.
  let viewing = $state<FlowSummary | null>(null);
  // Nur Meldungen des aktuell angezeigten Kanals zählen.
  let activeChannel: Channel<FlowEvent> | null = null;

  // Der Ablauf plant nur lesend; Agenten ohne diese Stufe bleiben der freien
  // Sitzung vorbehalten.
  const installed = $derived(
    harnesses?.filter((h) => h.installed && h.autonomy.includes("read-only")) ?? [],
  );
  const freeOnly = $derived(
    harnesses?.filter((h) => h.installed && !h.autonomy.includes("read-only")) ?? [],
  );
  const canStart = $derived(
    !running && attached.pending === 0 && harness !== null && workdir.trim() !== "" && (selected !== null || selectedIssue !== null || goal.trim() !== ""),
  );

  // Aufgaben aus der Roadmap und offene Issues des Projekts, falls vorhanden.
  $effect(() => {
    const repo = workdir.trim();
    if (!repo || started) return;
    const handedOff = pendingIssue.take(repo);
    if (handedOff) {
      selected = null;
      selectedIssue = handedOff;
    }
    const timer = setTimeout(async () => {
      try {
        tasks = await invoke<NextTask[]>("roadmap_next_tasks", { repo, limit: 4 });
      } catch {
        tasks = [];
      }
      if (selected && !tasks.some((task) => task.id === selected!.id)) selected = null;
      try {
        openIssues = await flowApi.openIssues(repo);
      } catch {
        openIssues = [];
      }
    }, 300);
    return () => clearTimeout(timer);
  });
  const doneCount = $derived(PHASES.filter((p) => view[p.id].state === "done").length);

  async function loadHarnesses() {
    try {
      harnesses = await invoke<HarnessInfo[]>("harnesses");
      harness ??=
        harnesses.find((h) => h.installed && h.autonomy.includes("read-only"))?.kind ?? null;
    } catch (err) {
      error = String(err);
    }
  }

  function agentLabel(kind: HarnessKind): string {
    return harnesses?.find((h) => h.kind === kind)?.label ?? kind;
  }

  async function loadFlows() {
    try {
      flows = await flowApi.list(workdir.trim());
    } catch {
      // Ohne Backend (z. B. im Browser) bleibt der Verlauf leer.
      flows ??= [];
    }
  }

  function listen(): Channel<FlowEvent> {
    const channel = new Channel<FlowEvent>();
    channel.onmessage = (event) => {
      if (channel === activeChannel) onEvent(event);
    };
    activeChannel = channel;
    return channel;
  }

  /** `goesOn`: Es ist der Ablauf, der schon zu sehen ist, samt seinen nächsten Aufgaben. */
  function show(record: FlowRecord, interrupted: boolean, goesOn = false) {
    const r = replay(record.events, toolLabel, interrupted);
    stage = "flow";
    if (!goesOn) {
      report = null;
      planned = null;
      queue = [];
    }
    view = r.view;
    plan = r.plan;
    result = r.result;
    hidden = r.hidden;
    alarms = r.alarms;
    proof = r.proof;
    currentGoal = record.title;
    currentIssue = record.issue ?? null;
    historyId = record.id;
    started = true;
    error = null;
  }

  /** Öffnet einen Ablauf aus dem Verlauf. Läuft er noch, hängt sich die Ansicht an. */
  async function openFlow(summary: FlowSummary) {
    error = null;
    confirmDelete = null;
    try {
      if (summary.status === "running") {
        const attached = await flowApi.attach(summary.id, listen());
        if (attached) {
          show(attached.record, false);
          viewing = null;
          running = true;
          flowId = attached.flow_id;
          return;
        }
      }
      const record = await flowApi.get(summary.id);
      activeChannel = null;
      running = false;
      flowId = null;
      show(record, summary.status === "interrupted");
      viewing = summary;
    } catch (err) {
      error = String(err);
    }
  }

  /** Der gezeigte Ablauf, wie ihn der Verlauf kennt. */
  const shown = $derived(viewing ?? flows?.find((f) => f.id === historyId) ?? null);
  /** Dann ist „Jetzt fortsetzen“ der wichtigste Knopf. */
  const resumable = $derived(!!shown?.resume && shown.status !== "running" && stage === "flow");

  /** Macht am letzten geprüften Stand weiter (ADR-0079). */
  async function resume(summary: FlowSummary) {
    if (summary.id !== historyId) await openFlow(summary);
    if (error || running) return;
    const before = { result, viewing };
    result = null;
    viewing = null;
    stopping = false;
    running = true;
    if (installed.some((h) => h.kind === summary.harness)) harness = summary.harness;
    autonomy = summary.autonomy;
    publish = summary.publish;
    probing = summary.prove ?? false;
    const channel = listen();
    try {
      flowId = await withBudget(workdir.trim(), (overBudget) => resumeApi.flow(summary.id, channel, overBudget));
    } catch (err) {
      running = false;
      ({ result, viewing } = before);
      error = String(err);
    }
  }

  // Ging der gezeigte Ablauf von selbst weiter, hängt sich die Ansicht an.
  $effect(() => {
    const listening = resumeApi.onResumed(async ({ work, id }) => {
      if (work !== "flow" || running) return;
      await loadFlows();
      if (id !== historyId) return;
      const now = await flowApi.attach(id, listen()).catch(() => null);
      // Ein kurzer Lauf kann schon zu Ende sein.
      show(now?.record ?? (await flowApi.get(id)), false, true);
      viewing = null;
      running = now !== null;
      flowId = now?.flow_id ?? null;
    });
    return () => void listening.then((stop) => stop()).catch(() => {});
  });

  async function removeFlow(id: string) {
    if (confirmDelete !== id) {
      confirmDelete = id;
      return;
    }
    confirmDelete = null;
    try {
      await flowApi.remove(id);
      flows = flows?.filter((f) => f.id !== id) ?? null;
    } catch (err) {
      error = String(err);
    }
  }

  // Aus dem Posteingang: genau diesen Ablauf öffnen (ADR-0062).
  const wanted = inbox.take(workdir, ["flow"]);
  // Was hier zu sehen ist, wartet nicht mehr.
  $effect(() => {
    // Die Forschung davor hat noch keinen Verlauf.
    if (!historyId && stage !== "research") return;
    inbox.show({ place: "flow", project: workdir, record: stage === "research" ? null : historyId });
    return () => inbox.show(null);
  });

  /** Zurück zur Übersicht. Ein laufender Ablauf arbeitet im Hintergrund weiter. */
  function overview() {
    activeChannel = null;
    stage = "flow";
    report = null;
    planned = null;
    queue = [];
    taskIndex = 0;
    started = false;
    running = false;
    stopping = false;
    flowId = null;
    historyId = null;
    viewing = null;
    currentIssue = null;
    result = null;
    plan = null;
    hidden = [];
    alarms = [];
    proof = null;
    view = emptyView();
    loadFlows();
  }

  /** Startet einen abgebrochenen Ablauf mit denselben Angaben neu. */
  function retry(summary: FlowSummary) {
    const known = installed.find((h) => h.kind === summary.harness);
    if (known) harness = known.kind;
    autonomy = summary.autonomy;
    publish = summary.publish;
    probing = summary.prove ?? false;
    const task = summary.task ? tasks.find((t) => t.id === summary.task) : undefined;
    selected = task ?? null;
    selectedIssue = task ? null : (summary.issue ?? null);
    goal = task || summary.issue ? summary.goal : summary.goal || summary.title;
    attached.restore(summary.attachments);
    overview();
  }

  // Solange im Hintergrund ein Ablauf läuft, bleibt die Liste aktuell.
  const backgroundRunning = $derived(!started && (flows?.some((f) => f.status === "running") ?? false));
  $effect(() => {
    if (!backgroundRunning) return;
    const timer = setInterval(loadFlows, 3_000);
    return () => clearInterval(timer);
  });

  function onEvent(event: FlowEvent) {
    if (event.kind === "plan") {
      plan = event.text;
    } else if (event.kind === "hidden") {
      hidden = mergeHidden(hidden, event.items);
    } else if (event.kind === "alarms") {
      alarms = event.items;
    } else if (event.kind === "proof") {
      proof = event.state;
    } else if (event.kind === "finished") {
      flowId = null;
      // Große Features: nächste eingeplante Aufgabe automatisch bauen.
      if (event.success && !stopping && planned && taskIndex + 1 < queue.length) {
        taskIndex += 1;
        // Ein Zwischenschritt, gemeldet wird erst das Ende.
        if (historyId) inboxApi.dismiss([`done:${historyId}`]).catch(() => {});
        loadFlows();
        startFlow(queue[taskIndex]);
        return;
      }
      const { kind: _, ...rest } = event;
      result = rest;
      running = false;
      stopping = false;
      loadFlows();
    } else {
      applyEvent(view, event, toolLabel);
    }
  }

  async function start() {
    if (!harness) return;
    error = null;
    overBudget = false;
    view = emptyView();
    plan = null;
    result = null;
    report = null;
    context = null;
    hits = [];
    hidden = [];
    planned = null;
    queue = [];
    taskIndex = 0;
    currentIssue = selected ? null : selectedIssue;
    currentGoal = selected
      ? `${selected.id}: ${selected.title}`
      : selectedIssue
        ? issueLabel(selectedIssue)
        : goal.trim();
    globalThis.localStorage?.setItem(PUBLISH_KEY, String(publish));
    globalThis.localStorage?.setItem(PROVE_KEY, String(probing));
    globalThis.localStorage?.setItem(RESEARCH_KEY, String(researchFirst));
    viewing = null;

    running = true;
    started = true;
    if (researchFirst && !selected) {
      await startResearch();
    } else {
      await startFlow(selected?.id ?? null);
    }
  }

  /** Eine Zustimmung gilt für den ganzen Auftrag: Forschung und alle Aufgaben daraus. */
  function launch(begin: (overBudget: boolean) => Promise<number>): Promise<number> {
    if (overBudget) return begin(true);
    return withBudget(workdir.trim(), (approved) => {
      overBudget = approved;
      return begin(approved);
    });
  }

  async function startResearch() {
    if (!harness) return;
    stage = "research";
    research = emptyResearch();
    research.inventory.state = "running";
    researchActivity = null;
    const channel = new Channel<ResearchEvent>();
    channel.onmessage = onResearchEvent;
    const request: ResearchRequest = { harness, workdir: workdir.trim(), goal: ownGoal(currentGoal, currentIssue), issue: $state.snapshot(currentIssue), attachments: attached.selection() };
    try {
      researchId = await launch((overBudget) =>
        invoke<number>("research_start", { request, hooks: hooksConsent(), onEvent: channel, overBudget }),
      );
    } catch (err) {
      running = false;
      started = false;
      error = String(err);
    }
  }

  function onResearchEvent(event: ResearchEvent) {
    switch (event.kind) {
      case "activity":
        researchActivity = event.detail ? `${toolLabel(event.tool)} ${event.detail}` : toolLabel(event.tool);
        break;
      case "knowledge":
        hits = event.hits;
        break;
      case "hidden":
        hidden = mergeHidden(hidden, event.items);
        break;
      case "report":
        report = event.report;
        route = event.route;
        context = event.context;
        break;
      case "finished":
        researchId = null;
        researchActivity = null;
        if (event.success && report && !stopping) {
          continueAfterResearch();
        } else {
          result = { success: false, summary: event.summary, branch: null, commit: null, pr_url: null };
          running = false;
          stopping = false;
        }
        break;
      default:
        applyResearchEvent(research, event);
    }
  }

  /** Devwerft entscheidet: klein direkt bauen, groß erst in die Roadmap. */
  async function continueAfterResearch() {
    if (!report) return;
    if (route === "roadmap") {
      try {
        planned = await invoke<Planned>("research_plan", { repo: workdir.trim(), report, goal: currentGoal });
        queue = planned.tasks;
        taskIndex = 0;
        await startFlow(queue[0]);
      } catch (err) {
        result = { success: false, summary: String(err), branch: null, commit: null, pr_url: null };
        running = false;
      }
    } else {
      await startFlow(null);
    }
  }

  async function startFlow(task: string | null) {
    if (!harness) return;
    stage = "flow";
    view = emptyView();
    plan = null;
    alarms = [];
    proof = null;
    historyId = newHistoryId();
    const channel = listen();
    const request: FlowRequest = {
      harness,
      workdir: workdir.trim(),
      goal: ownGoal(currentGoal, currentIssue, task),
      autonomy,
      publish,
      task,
      research: context,
      issue: task ? null : currentIssue,
      attachments: attached.selection(),
      prove: probing,
    };
    view.prepare.state = "running";
    try {
      const title = task && report ? `${currentGoal} · ${task}` : currentGoal;
      flowId = await launch((overBudget) =>
        invoke<number>("flow_start", { request, hooks: hooksConsent(), onEvent: channel, historyId, title, overBudget }),
      );
      attached.sent();
    } catch (err) {
      running = false;
      if (!report) started = false;
      error = String(err);
    }
  }

  async function stop() {
    stopping = true;
    if (researchId !== null) await invoke("research_stop", { id: researchId });
    if (flowId !== null) await invoke("flow_stop", { id: flowId });
  }

  function reset() {
    // Nach einem Abbruch bleibt das Ziel stehen, damit es sich direkt neu starten lässt.
    if (result?.success) {
      goal = "";
      selected = null;
      selectedIssue = null;
      attached.reset();
    } else if (!selected && !selectedIssue) {
      goal = currentGoal;
    }
    overview();
  }

  async function copy(text: string) {
    await navigator.clipboard?.writeText(text);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  loadHarnesses();
  // Läuft in diesem Projekt noch ein Ablauf, wird er gleich wieder angezeigt.
  loadFlows().then(() => {
    const next = wanted?.record
      ? flows?.find((f) => f.id === wanted.record)
      : flows?.find((f) => f.status === "running");
    if (next && !started) openFlow(next);
  });
</script>

{#snippet carryOn()}
  {#if shown && resumable}
    {@const flow = shown}
    <ResumeCard
      work="flow"
      id={flow.id}
      agent={harnesses?.find((h) => h.kind === flow.harness)}
      project={workdir}
      limit={flow.limit}
      phase={PHASES.find((p) => p.id === flow.resume)?.title}
      setup={{ autonomy: flow.autonomy, ask: false }}
      onnow={() => resume(flow)}
    />
  {/if}
{/snippet}

{#if error}
  <p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>
{/if}

{#if harnesses && installed.length === 0}
  <section class="ui-card">
    <h2>{t("sessions.noAgent")}</h2>
    <p class="ui-muted">
      {#if freeOnly.length > 0}
        {t("flow.freeOnly", { names: freeOnly.map((h) => h.label).join(", "), agents: agentNames() })}
      {:else}
        {t("sessions.noAgentText", { agents: agentNames() })}
      {/if}
    </p>
  </section>
{:else if !started}
  <section class="ui-card start" aria-label={t("flow.describe")}>
    {#if selected}
      <div class="field">
        <span>{t("flow.roadmapTask")}</span>
        <div class="chosen">
          <div>
            <strong>{selected.id} · {selected.title}</strong>
            <p class="ui-muted">{selected.phase_name}{selected.stage ? ` · ${selected.stage}` : ""} · {t("home.git.branch")} {selected.branch}</p>
          </div>
          <button class="ui-btn small" onclick={() => (selected = null)}>{t("flow.otherTask")}</button>
        </div>
      </div>
    {:else if selectedIssue}
      <div class="field">
        <span>{t("flow.issueTask")}</span>
        <div class="chosen">
          <div>
            <strong>#{selectedIssue.number} · {selectedIssue.title}</strong>
            <p class="ui-muted">
              {t("flow.closesHint", { n: selectedIssue.number })}
              {#if selectedIssue.labels.length} · {selectedIssue.labels.join(", ")}{/if}
            </p>
          </div>
          <button class="ui-btn small" onclick={() => (selectedIssue = null)}>{t("flow.otherTask")}</button>
        </div>
      </div>
    {:else}
      <Attachments draft={attached} {harness}>
        <Dictate bind:value={goal}>
        <label class="field">
          <span>{t("flow.what")}</span>
          <textarea
            class="ui-input"
            rows="3"
            placeholder={t("flow.placeholder")}
            bind:value={goal}
            onkeydown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && canStart) start();
            }}
          ></textarea>
        </label>
        </Dictate>
      </Attachments>
      {#if tasks.length > 0}
        <div class="field">
          <span>{t("flow.orNext")}</span>
          <div class="tasks">
            {#each tasks as task}
              <button class="task" onclick={() => (selected = task)}>
                <span class="task-head">
                  <strong>{task.title}</strong>
                  {#if task.resume}<span class="ui-badge ui-warn">{t("home.roadmap.started")}</span>{/if}
                </span>
                <span class="ui-muted">{task.id} · {task.phase_name} · {t("flow.estimate", { hours: task.estimate_hours })}</span>
              </button>
            {/each}
          </div>
        </div>
      {/if}
      {#if openIssues.length > 0}
        <div class="field">
          <span>{t("flow.orIssue")}</span>
          <div class="tasks">
            {#each openIssues.slice(0, 4) as issue (issue.number)}
              <button class="task" onclick={() => (selectedIssue = issue)}>
                <span class="task-head">
                  <strong>{issue.title}</strong>
                  <span class="ui-badge ui-neutral">#{issue.number}</span>
                </span>
                {#if issue.labels.length}<span class="ui-muted">{issue.labels.join(", ")}</span>{/if}
              </button>
            {/each}
          </div>
        </div>
      {/if}
    {/if}
    {#if selected || selectedIssue}<Attachments draft={attached} {harness} />{/if}
    <div class="grid">
      <label class="field">
        <span>{t("sessions.agent")}</span>
        <select class="ui-input" bind:value={harness}>
          {#each installed as h}
            <option value={h.kind}>{h.label}</option>
          {/each}
        </select>
      </label>
      <label class="field">
        <span>{t("sessions.autonomy")}</span>
        <select class="ui-input" bind:value={autonomy}>
          <option value="careful">{t("autonomy.careful")}</option>
          <option value="autonomous">{t("autonomy.autonomous")}</option>
        </select>
      </label>
      <CommandNote {harness} project={workdir} {autonomy} />
    </div>
    {#if !selected}
      <label class="toggle research-toggle">
        <input type="checkbox" bind:checked={researchFirst} />
        {t("research.toggle")}
      </label>
      {#if researchFirst}<LudmanagerConnect />{/if}
    {/if}
    <label class="toggle research-toggle" title={t("proof.flowToggleHint")}>
      <input type="checkbox" bind:checked={probing} />
      {t("proof.flowToggle")}
    </label>
    <div class="actions">
      <label class="toggle">
        <input type="checkbox" bind:checked={publish} />
        {t("flow.publish")}
      </label>
      <button class="ui-btn primary" disabled={!canStart} onclick={start}>{t("sessions.modeFlow")}</button>
    </div>
    <ol class="preview ui-muted" aria-label={t("flow.steps")}>
      {#if researchFirst && !selected}<li><span class="num">0</span>{t("research.previewStep")}</li>{/if}
      {#each PHASES as p, i}
        <li><span class="num">{i + 1}</span>{p.title}</li>
      {/each}
    </ol>
  </section>

  {#if flows && flows.length > 0}
    <section class="history" aria-label={t("flow.recent")}>
      <div class="history-head">
        <h2>{t("flow.recent")}</h2>
        {#if onHistory}<button class="ui-btn small" onclick={onHistory}>{t("archive.all")}</button>{/if}
      </div>
      <ul>
        {#each flows as f (f.id)}
          {@const spent = spentLine(f.cost_usd, f.tokens)}
          <li>
            <button class="open" onclick={() => openFlow(f)}>
              <span class="row-head">
                {#if f.issue}<span class="ui-badge ui-neutral">#{f.issue.number}</span>{/if}
                <strong>{f.title}</strong>
                <span class="ui-badge {statusClass[f.status]}">{statusLabel[f.status]}</span>
              </span>
              <span class="ui-muted meta">
                {when(f.started_at)} · {agentLabel(f.harness)}{f.model ? ` · ${f.model}` : ""}{spent ? ` · ${spent}` : ""}{f.result?.pr_url ? " · Pull Request" : f.result?.branch ? ` · ${f.result.branch}` : ""}
              </span>
            </button>
            <div class="row-actions">
              {#if f.resume && f.status !== "running"}
                <button class="ui-btn small" onclick={() => resume(f)}>{t("resume.now")}</button>
              {:else if f.status === "failed" || f.status === "interrupted"}
                <button class="ui-btn small" onclick={() => retry(f)}>{t("flow.retry")}</button>
              {/if}
              {#if f.status !== "running"}
                <button class="ui-btn small" class:danger={confirmDelete === f.id} onclick={() => removeFlow(f.id)}>
                  {confirmDelete === f.id ? t("flow.confirmRemove") : t("flow.remove")}
                </button>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{:else}
  <section class="goal ui-card">
    <div>
      <span class="ui-muted label">{t("flow.feature")}</span>
      <p>
        {#if currentIssue}<span class="ui-badge ui-neutral">#{currentIssue.number}</span> {/if}{currentGoal}
      </p>
    </div>
    <span class="ui-badge {result ? (result.success ? 'ui-ok' : 'ui-err') : 'ui-neutral'}">
      {result
        ? result.success ? t("sessions.done") : t("flow.stopped")
        : stage === "research" ? t("research.badge")
        : queue.length > 1 ? `${t("research.taskOf", { n: taskIndex + 1, total: queue.length })} · ${t("flow.progress", { done: doneCount, total: PHASES.length })}`
        : t("flow.progress", { done: doneCount, total: PHASES.length })}
    </span>
  </section>

  <HiddenNotes items={hidden} />

  {#if stage === "research"}
    <ol class="steps" aria-live="polite" aria-label={t("research.badge")}>
      {#each RESEARCH_STEPS as s}
        {@const r = research[s]}
        <li class="step {r.state}">
          <span class="dot" aria-hidden="true">
            {#if r.state === "done"}✓{:else if r.state === "failed"}✕{:else if r.state === "skipped"}–{:else if r.state === "running"}<span class="spin"></span>{/if}
          </span>
          <div class="body">
            <div class="title"><strong>{stepTitle(s)}</strong></div>
            {#if r.detail}
              <p class="detail" class:err={r.state === "failed"}><Pointed text={said(r.detail)} /></p>
            {:else if r.state === "waiting"}
              <p class="detail ui-muted">{stepHint(s)}</p>
            {/if}
            {#if r.state === "running" && s === "explore" && researchActivity}
              <p class="activity ui-muted">{researchActivity}</p>
            {/if}
          </div>
        </li>
      {/each}
    </ol>
  {/if}

  {#if report}
    <ResearchResult {report} {route} {hits} planned={planned?.tasks ?? null} />
  {/if}

  {#if stage === "flow"}
  <ol class="steps" aria-live="polite">
    {#each PHASES as p}
      {@const s = view[p.id]}
      <li class="step {s.state}">
        <span class="dot" aria-hidden="true">
          {#if s.state === "done"}✓{:else if s.state === "failed"}✕{:else if s.state === "running"}<span class="spin"></span>{/if}
        </span>
        <div class="body">
          <div class="title">
            <strong>{p.title}</strong>
            {#if s.round > 1}<span class="ui-badge ui-warn">{t("flow.round", { n: s.round })}</span>{/if}
          </div>
          {#if s.detail}
            <p class="detail" class:err={s.state === "failed"}><Pointed text={said(s.detail)} /></p>
          {:else if s.state === "waiting"}
            <p class="detail ui-muted">{p.hint}</p>
          {/if}
          {#if s.state === "running" && s.activity}
            <p class="activity ui-muted">{s.activity}</p>
          {/if}
          {#if s.checks.length > 0}
            <div class="checks">
              {#each s.checks as c}
                <span class="ui-badge {c.outcome === 'passed' ? 'ui-ok' : c.outcome === 'failed' || c.outcome === 'timed-out' ? (p.id === 'tests' ? 'ui-warn' : 'ui-err') : 'ui-neutral'}">
                  {c.name}{c.outcome === "unavailable"
                    ? ` · ${t("flow.unavailable")}`
                    : c.outcome === "timed-out" ? ` · ${t("flow.timedOut")}` : ""}
                </span>
              {/each}
            </div>
          {/if}
          {#if p.id === "plan" && plan}
            <details>
              <summary>{t("flow.showPlan")}</summary>
              <pre>{plan}</pre>
            </details>
          {/if}
        </div>
      </li>
    {/each}
  </ol>
  <AlarmList items={alarms} />
  {#if proof}
    <section class="ui-card probe" aria-label={t("proof.title")}><ProofResult state={proof} /></section>
  {/if}
  {/if}

  {#if result}
    <section class="result ui-card" class:bad={!result.success}>
      <h2>
        {result.success
          ? queue.length > 1 ? t("research.allDone", { count: queue.length }) : t("flow.success")
          : t("flow.halted")}
      </h2>
      <p class="summary">{(result.success ? result.summary : said(result.summary)) || t("sessions.noSummary")}</p>
      <dl>
        {#if result.branch}<dt>Branch</dt><dd><code>{result.branch}</code></dd>{/if}
        {#if result.commit}<dt>Commit</dt><dd><code>{result.commit.slice(0, 7)}</code></dd>{/if}
        {#if result.pr_url}
          <dt>Pull Request</dt>
          <dd>
            <code>{result.pr_url}</code>
            <button class="ui-btn small" onclick={() => copy(result!.pr_url!)}>{copied ? t("common.copied") : t("flow.copy")}</button>
          </dd>
        {/if}
      </dl>
      <div class="actions">
        {#if viewing}
          {#if !result.success}
            <button class="ui-btn" onclick={() => retry(viewing!)}>{t("flow.retry")}</button>
          {/if}
          <button class="ui-btn" class:primary={!resumable} onclick={overview}>{t("flow.toOverview")}</button>
        {:else}
          <button class="ui-btn" class:primary={!resumable} onclick={reset}>{result.success ? t("flow.next") : t("flow.backToInput")}</button>
        {/if}
      </div>
    </section>
    {@render carryOn()}
  {:else if viewing}
    <section class="result ui-card bad">
      <h2>{t("flow.interrupted")}</h2>
      <p class="ui-muted">{t("flow.interruptedHint")}</p>
      <div class="actions">
        <button class="ui-btn" onclick={() => retry(viewing!)}>{t("flow.retry")}</button>
        <button class="ui-btn" class:primary={!resumable} onclick={overview}>{t("flow.toOverview")}</button>
      </div>
    </section>
    {@render carryOn()}
  {:else}
    <div class="actions">
      <button class="ui-btn" onclick={overview} title={t("flow.allRunsHint")}>{t("flow.allRuns")}</button>
      <button class="ui-btn danger" onclick={stop} disabled={stopping || flowId === null}>{stopping ? t("flow.stopping") : t("sessions.stop")}</button>
    </div>
  {/if}
{/if}

<style>
  h2 { font-size: 15px; margin: 0 0 6px; }
  p { margin: 0; }
  .start { display: flex; flex-direction: column; gap: 14px; padding: 18px; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--text-muted); }
  .field textarea { font-size: 14px; color: inherit; resize: vertical; min-height: 76px; }
  .field.wide { grid-column: 1 / -1; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 4px; }
  .research-toggle { margin: 0; font-size: 13px; line-height: 1.4; align-items: flex-start; }
  .research-toggle input { margin-top: 3px; }
  .step.skipped { opacity: 0.7; }
  .toggle { margin-right: auto; display: flex; gap: 8px; align-items: center; font-size: 13px; }
  .preview { display: flex; flex-wrap: wrap; gap: 6px 14px; list-style: none; padding: 12px 0 0; margin: 0; border-top: 1px solid #f4f4f5; font-size: 12px; }
  .preview li { display: flex; align-items: center; gap: 6px; }
  .num { display: inline-grid; place-items: center; width: 18px; height: 18px; border-radius: 50%; background: #f4f4f5; font-size: 11px; }
  .goal { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; padding: 14px 18px; }
  .goal .label { font-size: 12px; }
  .goal p { margin-top: 2px; font-weight: 500; white-space: pre-wrap; }
  .steps { list-style: none; padding: 0; margin: 18px 0; display: flex; flex-direction: column; }
  .step { display: flex; gap: 14px; position: relative; padding-bottom: 18px; }
  .step:not(:last-child)::before { content: ""; position: absolute; left: 11px; top: 26px; bottom: 2px; width: 2px; background: #e4e4e7; }
  .step.done:not(:last-child)::before { background: #86efac; }
  .dot { flex: none; width: 24px; height: 24px; border-radius: 50%; display: grid; place-items: center; font-size: 12px; border: 2px solid #e4e4e7; background: #fff; box-sizing: border-box; }
  .step.done .dot { background: #15803d; border-color: #15803d; color: #fff; }
  .step.failed .dot { background: #dc2626; border-color: #dc2626; color: #fff; }
  .step.running .dot { border-color: #18181b; }
  .step.waiting { opacity: 0.55; }
  .spin { width: 10px; height: 10px; border-radius: 50%; border: 2px solid #18181b; border-right-color: transparent; animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .body { min-width: 0; flex: 1; padding-top: 2px; }
  .title { display: flex; align-items: center; gap: 8px; }
  .detail { font-size: 13px; margin-top: 2px; color: var(--text-soft); }
  .detail.err { color: var(--err-fg); }
  .activity { font-size: 12px; margin-top: 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .activity::before { content: ""; display: inline-block; width: 6px; height: 6px; margin-right: 7px; border-radius: 50%; background: currentColor; vertical-align: middle; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.45; } }
  .checks { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 6px; }
  details { margin-top: 6px; font-size: 13px; }
  summary { cursor: pointer; color: var(--text-soft); }
  pre { white-space: pre-wrap; font: inherit; line-height: 1.5; background: #fafafa; border: 1px solid #f4f4f5; border-radius: 8px; padding: 10px 12px; margin: 6px 0 0; max-height: 260px; overflow: auto; }
  .probe { margin-bottom: 12px; }
  .result { display: flex; flex-direction: column; gap: 10px; }
  .result.bad { border-color: #fecaca; }
  .summary { white-space: pre-wrap; line-height: 1.5; max-height: 220px; overflow: auto; }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: 6px 14px; margin: 0; font-size: 13px; }
  dt { color: var(--text-muted); }
  dd { margin: 0; display: flex; gap: 8px; align-items: center; min-width: 0; }
  dd code { overflow: hidden; text-overflow: ellipsis; }
  .ui-btn.small { padding: 2px 8px; font-size: 12px; }
  .tasks { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 8px; }
  .task { all: unset; box-sizing: border-box; cursor: pointer; display: flex; flex-direction: column; gap: 4px; padding: 10px 12px; border: 1px solid #e4e4e7; border-radius: 10px; font-size: 12px; color: inherit; }
  .task:hover, .task:focus-visible { border-color: #18181b; }
  .task strong { font-size: 13px; }
  .task-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .chosen { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 12px 14px; border: 1px solid #18181b; border-radius: 10px; color: inherit; font-size: 13px; }
  .chosen p { margin-top: 2px; font-size: 12px; }
  .history { margin-top: 22px; }
  .history-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .history ul { list-style: none; padding: 0; margin: 8px 0 0; display: flex; flex-direction: column; gap: 6px; }
  .history li { display: flex; align-items: center; gap: 10px; padding: 10px 12px; border: 1px solid #e4e4e7; border-radius: 10px; }
  .open { all: unset; cursor: pointer; flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .open:focus-visible { outline: 2px solid #18181b; outline-offset: 4px; border-radius: 6px; }
  .row-head { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .row-head strong { font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .row-actions { display: flex; gap: 6px; flex: none; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .history li { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .preview { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .task { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .task:hover, :global(:root:not([data-theme="light"])) .chosen { border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .num { background: #27272a; }
    :global(:root:not([data-theme="light"])) .step:not(:last-child)::before { background: #27272a; }
    :global(:root:not([data-theme="light"])) .dot { background: #18181b; border-color: #3f3f46; }
    :global(:root:not([data-theme="light"])) .step.running .dot, :global(:root:not([data-theme="light"])) .spin { border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .spin { border-right-color: transparent; }
    :global(:root:not([data-theme="light"])) .detail { color: #d4d4d8; }
    :global(:root:not([data-theme="light"])) pre { background: #09090b; border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .history li { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .preview { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .task { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .task:hover, :global(:root[data-theme="dark"]) .chosen { border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .num { background: #27272a; }
  :global(:root[data-theme="dark"]) .step:not(:last-child)::before { background: #27272a; }
  :global(:root[data-theme="dark"]) .dot { background: #18181b; border-color: #3f3f46; }
  :global(:root[data-theme="dark"]) .step.running .dot, :global(:root[data-theme="dark"]) .spin { border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .spin { border-right-color: transparent; }
  :global(:root[data-theme="dark"]) .detail { color: #d4d4d8; }
  :global(:root[data-theme="dark"]) pre { background: #09090b; border-color: #27272a; }
</style>
