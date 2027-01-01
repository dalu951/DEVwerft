<script lang="ts">
  import { untrack } from "svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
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
  import { newHistoryId } from "#lib/history";
  import {
    applyResearchEvent,
    emptyResearch,
    type KnowledgeHit,
    type Planned,
    type ResearchEvent,
    type ResearchReport,
    type ResearchRequest,
    type Route,
  } from "#lib/research";
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import { resumeApi } from "#lib/resume.svelte";
  import type { Alarm, ProofState } from "#lib/proof.svelte";
  import FeatureFlowHistory from "./FeatureFlowHistory.svelte";
  import FeatureFlowResult from "./FeatureFlowResult.svelte";
  import FeatureFlowStart from "./FeatureFlowStart.svelte";
  import FeatureFlowSteps from "./FeatureFlowSteps.svelte";
  import ResearchResult from "./ResearchResult.svelte";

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
    !running &&
      attached.pending === 0 &&
      harness !== null &&
      workdir.trim() !== "" &&
      (selected !== null || selectedIssue !== null || goal.trim() !== ""),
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
      flowId = await withBudget(workdir.trim(), (overBudget) =>
        resumeApi.flow(summary.id, channel, overBudget),
      );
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
  const wanted = untrack(() => inbox.take(workdir, ["flow"]));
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
    const request: ResearchRequest = {
      harness,
      workdir: workdir.trim(),
      goal: ownGoal(currentGoal, currentIssue),
      issue: $state.snapshot(currentIssue),
      attachments: attached.selection(),
    };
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
        invoke<number>("flow_start", {
          request,
          hooks: hooksConsent(),
          onEvent: channel,
          historyId,
          title,
          overBudget,
        }),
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

  loadHarnesses();
  // Läuft in diesem Projekt noch ein Ablauf, wird er gleich wieder angezeigt.
  loadFlows().then(() => {
    const next = wanted?.record
      ? flows?.find((f) => f.id === wanted.record)
      : flows?.find((f) => f.status === "running");
    if (next && !started) openFlow(next);
  });
</script>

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
  <FeatureFlowStart
    {workdir}
    {attached}
    {installed}
    {tasks}
    {openIssues}
    {canStart}
    bind:goal
    bind:selected
    bind:selectedIssue
    bind:harness
    bind:autonomy
    bind:researchFirst
    bind:probing
    bind:publish
    onStart={start}
  />

  {#if flows && flows.length > 0}
    <FeatureFlowHistory
      {flows}
      {harnesses}
      {confirmDelete}
      {onHistory}
      onOpen={openFlow}
      onResume={resume}
      onRetry={retry}
      onRemove={removeFlow}
    />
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

  <FeatureFlowSteps {stage} {research} {researchActivity} {view} {plan} {alarms} {proof}>
    {#snippet middle()}
      {#if report}
        <ResearchResult {report} {route} {hits} planned={planned?.tasks ?? null} />
      {/if}
    {/snippet}
  </FeatureFlowSteps>

  <FeatureFlowResult
    {result}
    {viewing}
    {shown}
    {resumable}
    queueLength={queue.length}
    {harnesses}
    {workdir}
    {stopping}
    {flowId}
    onRetry={retry}
    onResume={resume}
    onOverview={overview}
    onReset={reset}
    onStop={stop}
  />
{/if}

<style>
  h2 { font-size: 15px; margin: 0 0 6px; }
  p { margin: 0; }
  .goal { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; padding: 14px 18px; }
  .goal .label { font-size: 12px; }
  .goal p { margin-top: 2px; font-weight: 500; white-space: pre-wrap; }
</style>
