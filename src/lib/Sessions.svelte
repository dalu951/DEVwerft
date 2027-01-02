<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { onDestroy, tick, untrack } from "svelte";
  import { Channel, invoke } from "#lib/tauri";
  import { listen as listenApp } from "@tauri-apps/api/event";
  import { AttachmentDraft } from "#lib/attachments.svelte";
  import { withBudget } from "#lib/budget.svelte";
  import {
    agentNames,
    fitAutonomy,
    hooksConsent,
    type Answer,
    type Autonomy,
    type HarnessInfo,
    type HarnessKind,
    type SessionRequest,
  } from "#lib/harness";
  import { quota, quotaText } from "#lib/quota.svelte";
  import FeatureFlow from "#lib/components/flow/FeatureFlow.svelte";
  import ParallelAgents from "#lib/components/ParallelAgents.svelte";
  import RewindDialog from "#lib/components/RewindDialog.svelte";
  import MessageQueue from "#lib/components/MessageQueue.svelte";
  import ResumeCard from "#lib/components/ResumeCard.svelte";
  import SessionHeader, { type SessionMode } from "#lib/components/sessions/SessionHeader.svelte";
  import SessionSetup from "#lib/components/sessions/SessionSetup.svelte";
  import SessionFeed from "#lib/components/sessions/SessionFeed.svelte";
  import SessionComposer from "#lib/components/sessions/SessionComposer.svelte";
  import SessionHistory from "#lib/components/sessions/SessionHistory.svelte";
  import { resumeApi, type Limit } from "#lib/resume.svelte";
  import type { ProjectView } from "#lib/projects.svelte";
  import { prefs } from "#lib/prefs.svelte";
  import { pendingTask } from "#lib/pendingTask.svelte";
  import { archiveApi } from "#lib/archive";
  import type { RewindTarget } from "#lib/checkpoint";
  import { handover } from "#lib/handover.svelte";
  import { pendingIssue } from "#lib/flowIssue.svelte";
  import { inbox } from "#lib/inbox.svelte";
  import { joinDrafts, queueApi, Turns, type Queued, type SessionUpdate } from "#lib/queue.svelte";
  import {
    historyApi,
    newHistoryId,
    periodStart,
    spentLine,
    type Entry,
    type SessionRecord,
    type SessionSummary,
    type Tokens,
    type UsageTotals,
  } from "#lib/history";

  // Agenten arbeiten immer im gewählten Projekt (ADR-0016).
  // `draft` ist eine vorbereitete Aufgabe, z. B. die Rückmeldung aus „Prüfen“.
  let {
    project,
    draft = null,
    onDraftTaken,
    onReview,
    onHistory,
  }: {
    project: ProjectView;
    draft?: string | null;
    onDraftTaken?: () => void;
    /** Führt nach einer Sitzung zu „Prüfen“, um die Änderungen abschnittsweise anzusehen. */
    onReview?: () => void;
    /** Führt zum ganzen Verlauf. */
    onHistory?: () => void;
  } = $props();
  const workdir = $derived(project.path);

  const MODE_KEY = "devwerft.sessions.mode";
  const ASK_KEY = "devwerft.sessions.ask";
  const isMac = globalThis.navigator?.platform?.startsWith("Mac") ?? false;

  const storedMode = globalThis.localStorage?.getItem(MODE_KEY);
  let mode = $state<SessionMode>(storedMode === "free" || storedMode === "parallel" ? storedMode : "flow");
  $effect(() => {
    if (pendingIssue.current && pendingIssue.current.repo === workdir) mode = "flow";
  });
  $effect(() => {
    globalThis.localStorage?.setItem(MODE_KEY, mode);
  });

  // Aus dem Posteingang: genau diese Sitzung öffnen (ADR-0062).
  // `project.path` wird bewusst nur beim Mounten geprüft (+page.svelte schlüsselt per Projekt-ID).
  const wanted = inbox.take(
    untrack(() => project.path),
    ["session", "parallel"],
  );
  if (wanted) mode = wanted.place === "parallel" ? "parallel" : "free";
  else if (inbox.target?.place === "flow") mode = "flow";

  let harnesses = $state<HarnessInfo[] | null>(null);
  let harness = $state<HarnessKind | null>(null);
  let autonomy = $state<Autonomy>(prefs.defaultAutonomy);
  let task = $state("");
  const attached = new AttachmentDraft();
  $effect(() => {
    const handedOff = pendingTask.take(workdir);
    if (handedOff) {
      mode = "free";
      entries = [];
      sessionId = null;
      historyId = null;
      queued = [];
      attached.reset();
      task = handedOff;
    }
  });
  // Übergabe an einen anderen Agenten (ADR-0066): Der Mensch prüft die
  // Kurzfassung, erst dann startet eine neue Sitzung.
  let briefFrom = $state<HarnessKind | null>(null);
  let handedOver = false;
  // Zurückgehen und abzweigen (ADR-0075).
  let rewind = $state<RewindTarget | null>(null);
  let branched = $state(false);
  let feedView = $state<SessionFeed | undefined>();
  let composerView = $state<SessionComposer | undefined>();
  $effect(() => {
    const what = handover.take(workdir);
    if (!what) return;
    handedOver = true;
    mode = "free";
    if (what.kind === "open") openSession(what.summary);
    else showBrief(what.brief, what.from);
  });
  // Die Agenten sind beim Eintreffen der Kurzfassung vielleicht noch nicht geladen.
  $effect(() => {
    if (briefFrom && harness === briefFrom) harness = installed.find((h) => h.kind !== briefFrom)?.kind ?? harness;
  });
  // Rückfragen live (ADR-0026): standardmäßig an, abschaltbar.
  let ask = $state(globalThis.localStorage?.getItem(ASK_KEY) !== "false");
  $effect(() => {
    globalThis.localStorage?.setItem(ASK_KEY, String(ask));
  });
  $effect(() => {
    if (!draft) return;
    task = draft;
    mode = "free";
    onDraftTaken?.();
  });

  let entries = $state<Entry[]>([]);
  const waiting = $derived(entries.some((e) => e.type === "request" && e.answered === null));
  const turns = new Turns();
  const running = $derived(turns.running);
  let starting = $state(false);
  let sessionId = $state<string | null>(null);
  // Nachrichten, die der Agent noch nicht hat (ADR-0070).
  let queued = $state<Queued[]>([]);
  let steering = $state(false);
  // Fortsetzen (ADR-0079): an einer Nutzungsgrenze oder nach dem Ende der App.
  let limit = $state<Limit | null>(null);
  let interrupted = $state(false);
  let error = $state<string | null>(null);

  // Verlauf (ADR-0018): jede freie Sitzung bleibt erhalten, auch wenn die
  // Ansicht gewechselt wird. Eine laufende Sitzung wird wieder angehängt.
  let historyId = $state<string | null>(null);
  let history = $state<SessionSummary[] | null>(null);
  let model = $state<string | null>(null);
  let monthUsage = $state<UsageTotals | null>(null);
  // Nur Ereignisse des aktuell angezeigten Kanals zählen.
  let activeChannel: Channel<SessionUpdate> | null = null;

  // Was hier zu sehen ist, wartet nicht mehr.
  $effect(() => {
    if (mode === "flow") return;
    inbox.show({
      place: mode === "parallel" ? "parallel" : "session",
      project: workdir,
      record: mode === "parallel" ? null : historyId,
    });
    return () => inbox.show(null);
  });

  const spent = $derived.by(() => {
    let cost: number | null = null;
    const tokens: Tokens = { input: 0, output: 0 };
    for (const e of entries) {
      if (e.type !== "result") continue;
      if (e.cost !== null) cost = (cost ?? 0) + e.cost;
      tokens.input += e.tokens?.input ?? 0;
      tokens.output += e.tokens?.output ?? 0;
    }
    return spentLine(cost, tokens);
  });

  const installed = $derived(harnesses?.filter((h) => h.installed) ?? []);
  const current = $derived(installed.find((h) => h.kind === harness));
  const remaining = $derived(quotaText(quota.of(harness)));
  // Kann der gewählte Agent die Stufe nicht, gilt die nächste, die er kann.
  $effect(() => {
    const fitted = fitAutonomy(current, autonomy);
    if (fitted !== autonomy) autonomy = fitted;
  });
  const written = $derived(task.trim() !== "" && attached.pending === 0);
  const canStart = $derived(!running && !starting && harness !== null && workdir.trim() !== "" && written);
  const canQueue = $derived(running && !starting && !steering && written);
  // Zwischen zwei Aufträgen hört niemand zu.
  const listening = $derived(running && !turns.between && (current?.steerable ?? false));

  async function loadHarnesses() {
    try {
      harnesses = await invoke<HarnessInfo[]>("harnesses");
      const preferred =
        prefs.defaultAgent && harnesses.some((h) => h.installed && h.kind === prefs.defaultAgent)
          ? prefs.defaultAgent
          : null;
      harness ??= preferred ?? harnesses.find((h) => h.installed)?.kind ?? null;
    } catch (err) {
      error = String(err);
    }
  }

  function agentLabel(kind: HarnessKind): string {
    return harnesses?.find((h) => h.kind === kind)?.label ?? kind;
  }

  async function loadHistory() {
    try {
      const [list, usage] = await Promise.all([
        historyApi.list(workdir),
        historyApi.usage(periodStart("month"), workdir),
      ]);
      history = list;
      monthUsage = usage.total;
    } catch {
      // Ohne Backend (z. B. im Browser) bleibt der Verlauf leer.
      history ??= [];
    }
  }

  function listen(): Channel<SessionUpdate> {
    const channel = new Channel<SessionUpdate>();
    channel.onmessage = (event) => {
      if (channel === activeChannel) onEvent(event);
    };
    activeChannel = channel;
    return channel;
  }

  function scrollDown() {
    feedView?.scrollDown();
  }

  function show(record: SessionRecord) {
    entries = record.entries;
    harness = record.harness;
    model = record.model;
    sessionId = record.resume_id;
    historyId = record.id;
    queued = record.queue ?? [];
    limit = record.limit ?? null;
    // Hängt sich die Ansicht an, läuft die Sitzung.
    interrupted = record.status === "interrupted" || record.status === "running";
    attached.reset(record.attachments);
    task = "";
    briefFrom = null;
    branched = false;
    error = null;
  }

  /** Öffnet eine Sitzung aus dem Verlauf. Läuft sie noch, hängt sich die Ansicht an. */
  async function openSession(summary: SessionSummary) {
    error = null;
    try {
      if (summary.status === "running") {
        const attachedSession = await historyApi.attach(summary.id, listen());
        if (attachedSession) {
          show(attachedSession.record);
          turns.start(attachedSession.process_id);
          turns.between = attachedSession.record.status !== "running";
          scrollDown();
          return;
        }
      }
      show(await historyApi.get(summary.id));
      turns.stop();
      activeChannel = null;
      scrollDown();
    } catch (err) {
      error = String(err);
    }
  }

  /** Am Handy ging es weiter (ADR-0078). Wer diese Sitzung offen hat, sieht mit. */
  async function followPhone(id: string) {
    await loadHistory();
    const summary = history?.find((h) => h.id === id);
    if (historyId !== id || running || starting || !summary) return;
    const savedDraft = task;
    await openSession(summary);
    task = savedDraft;
  }
  const phone = listenApp<{ project: string; id: string }>("session-from-phone", ({ payload }) => {
    if (payload.project === workdir) followPhone(payload.id);
  }).catch(() => null);
  onDestroy(() => phone.then((stopListening) => stopListening?.()).catch(() => {}));

  async function removeSession(id: string) {
    try {
      await historyApi.remove(id);
      history = history?.filter((h) => h.id !== id) ?? null;
    } catch (err) {
      error = String(err);
    }
  }

  function showBrief(brief: string, from: HarnessKind) {
    newSession();
    task = brief;
    briefFrom = from;
    harness = installed.find((h) => h.kind !== from)?.kind ?? harness;
  }

  async function handOver() {
    if (!historyId) return;
    error = null;
    try {
      const { brief, from } = await archiveApi.handoff({ kind: "session", id: historyId }, i18n.locale);
      showBrief(brief, from);
    } catch (err) {
      error = String(err);
    }
  }

  /** Eine neue Sitzung, die nur kennt, was vor der gewählten Stelle war. */
  function branchOff(brief: string, agent: HarnessKind) {
    rewind = null;
    newSession();
    task = brief;
    branched = true;
    if (installed.some((h) => h.kind === agent)) harness = agent;
    // Der Auftrag, um den es jetzt geht, steht ganz unten.
    tick().then(() => composerView?.focusEnd(brief.length));
  }

  function onEvent(event: SessionUpdate) {
    switch (event.kind) {
      case "queue":
        queued = event.items;
        if (turns.queue(event.goes_on)) loadHistory();
        return;
      case "task":
        entries.push({ type: "task", text: event.text, files: event.files });
        limit = null;
        interrupted = false;
        if (event.process_id !== null) turns.start(event.process_id);
        break;
      case "returned": {
        const at = entries.findLastIndex((e) => e.type === "task");
        if (at >= 0) entries.splice(at, 1);
        return;
      }
      case "checkpoint": {
        const last = entries.findLast((e) => e.type === "task");
        if (last && last.type === "task") last.checkpoint = event.id;
        return;
      }
      case "started":
        sessionId = event.session_id || sessionId;
        if (event.model) model = event.model;
        break;
      case "text":
        entries.push({ type: "text", text: event.text });
        break;
      case "tool":
        entries.push({ type: "tool", name: event.name, detail: event.detail, failed: false });
        break;
      case "tool-failed": {
        const last = entries.findLast((e) => e.type === "tool");
        if (last && last.type === "tool") last.failed = true;
        break;
      }
      case "notice":
        entries.push({ type: "notice", text: event.message });
        break;
      case "quota":
        if (harness) quota.set(harness, event.windows);
        return;
      case "limit":
        limit = { until: event.until };
        break;
      case "approval":
      case "question":
        entries.push({ type: "request", event, answered: null });
        break;
      case "answered": {
        const open = entries.find(
          (e) =>
            e.type === "request" &&
            e.answered === null &&
            (e.event.kind === "approval" || e.event.kind === "question") &&
            e.event.request_id === event.request_id,
        );
        if (open && open.type === "request") open.answered = event.summary;
        break;
      }
      case "finished":
        interrupted = false;
        // Was beim Ende noch offen war, hat sich erledigt.
        for (const e of entries) if (e.type === "request" && e.answered === null) e.answered = t("req.obsolete");
        sessionId = event.session_id ?? sessionId;
        entries.push({
          type: "result",
          success: event.success,
          summary: event.summary,
          cost: event.cost_usd,
          tokens: event.tokens,
        });
        if (turns.finished()) loadHistory();
        break;
    }
    scrollDown();
  }

  async function start(followUp: boolean) {
    if (!harness) return;
    error = null;
    starting = true;
    const text = task.trim();
    if (!followUp) {
      entries = [];
      sessionId = null;
      model = null;
      queued = [];
      historyId = newHistoryId();
    }
    limit = null;
    interrupted = false;
    const attachments = attached.selection();
    entries.push({ type: "task", text, files: attachments?.files });
    task = "";
    briefFrom = null;
    branched = false;
    const channel = listen();
    const request = requestFor(harness, text, followUp ? sessionId : null);
    try {
      turns.running = true;
      const processId = await withBudget(request.workdir, (overBudget) =>
        invoke<number>("session_start", {
          request,
          hooks: hooksConsent(),
          onEvent: channel,
          historyId,
          overBudget,
          attachments,
        }),
      );
      // Ein sehr kurzer Lauf kann schon zu Ende sein.
      if (turns.running && turns.processId === null) turns.processId = processId;
      // Spätere Dateien dieser Unterhaltung kommen in denselben Ordner.
      attached.reset(attached.set);
    } catch (err) {
      turns.stop();
      task = joinDrafts(text, task);
      entries.push({ type: "result", success: false, summary: String(err), cost: null, tokens: null });
    } finally {
      starting = false;
    }
  }

  function requestFor(kind: HarnessKind, text: string, resume: string | null): SessionRequest {
    return {
      harness: kind,
      workdir: workdir.trim(),
      task: text,
      autonomy,
      resume,
      ask: ask && (current?.live_questions ?? false),
    };
  }

  /** Reiht das Geschriebene ein. Mit `now` hört der Agent es sofort. */
  async function enqueue(now: boolean) {
    const id = historyId;
    if (!id || !canQueue) return;
    const text = task.trim();
    task = "";
    await steer(async () => {
      let added: string | null = null;
      try {
        added = await queueApi.add(id, text, attached.selection());
      } finally {
        // Nicht angenommen, etwa weil der Agent eben fertig wurde.
        if (added === null) task = joinDrafts(text, task);
      }
      if (added === null) return;
      attached.reset(attached.set);
      if (now) await queueApi.say(id, added);
    });
  }

  async function steer(change: () => Promise<void>) {
    error = null;
    steering = true;
    try {
      await change();
    } catch (err) {
      error = String(err);
    } finally {
      steering = false;
    }
  }

  /** Eine laufende Sitzung meldet die Warteschlange selbst, sonst zählt die Antwort. */
  function settled(items: Queued[]) {
    if (!running) queued = items;
  }

  const withdraw = (item: Queued) =>
    steer(async () => settled(await queueApi.remove(historyId!, item.id)));

  const reorder = (item: Queued, to: number) =>
    steer(async () => settled(await queueApi.move(historyId!, item.id, to)));

  /** Holt eine Nachricht zurück ins Textfeld. */
  const edit = (item: Queued) =>
    steer(async () => {
      settled(await queueApi.remove(historyId!, item.id));
      task = joinDrafts(item.text, task);
      if (item.files?.length) {
        await attached.restore({ set: attached.set, files: [...attached.files.map((f) => f.name), ...item.files] });
      }
    });

  /** Macht nach einer Pause mit den wartenden Nachrichten weiter. */
  async function sendQueued() {
    const id = historyId;
    if (!harness || !id) return;
    error = null;
    starting = true;
    const channel = listen();
    const request = requestFor(harness, "", null);
    try {
      turns.expect();
      await withBudget(request.workdir, (overBudget) =>
        queueApi.send(id, request, hooksConsent(), channel, overBudget),
      );
    } catch (err) {
      turns.stop();
      error = String(err);
    } finally {
      starting = false;
    }
  }

  /** Setzt den unterbrochenen Auftrag fort. */
  async function resume() {
    const id = historyId;
    if (!harness || !id) return;
    error = null;
    starting = true;
    const before = { limit, interrupted };
    const channel = listen();
    try {
      turns.expect();
      const { autonomy: fittedAutonomy, ask: fittedAsk } = requestFor(harness, "", null);
      await withBudget(workdir, (overBudget) =>
        resumeApi.session(id, { autonomy: fittedAutonomy, ask: fittedAsk }, channel, overBudget),
      );
    } catch (err) {
      turns.stop();
      ({ limit, interrupted } = before);
      error = String(err);
    } finally {
      starting = false;
    }
  }

  // Ging die gezeigte Sitzung gerade von selbst weiter, hängt sich die Ansicht an.
  $effect(() => {
    const listeningResume = resumeApi.onResumed(async ({ id }) => {
      if (mode !== "free" || running) return;
      if (entries.length === 0) return loadHistory();
      if (id !== historyId) return;
      const savedDraft = task;
      const now = await historyApi.attach(id, listen()).catch(() => null);
      // Ein kurzer Lauf kann schon zu Ende sein.
      show(now?.record ?? (await historyApi.get(id)));
      if (now) {
        turns.start(now.process_id);
        turns.between = now.record.status !== "running";
      }
      task = savedDraft;
      scrollDown();
    });
    return () => void listeningResume.then((stopListening) => stopListening()).catch(() => {});
  });

  async function answer(requestId: string, value: Answer) {
    if (turns.processId === null) throw new Error(t("req.notRunning"));
    await invoke("session_answer", { id: turns.processId, request: requestId, answer: value });
  }

  async function stop() {
    if (turns.processId === null) return;
    await invoke("session_stop", { id: turns.processId });
  }

  /** Zurück zur Übersicht. Eine laufende Sitzung arbeitet weiter und bleibt im Verlauf. */
  function newSession() {
    activeChannel = null;
    entries = [];
    sessionId = null;
    historyId = null;
    model = null;
    queued = [];
    limit = null;
    interrupted = false;
    turns.stop();
    task = "";
    briefFrom = null;
    branched = false;
    attached.reset();
    loadHistory();
  }

  // Solange im Hintergrund eine Sitzung läuft, bleibt die Liste aktuell.
  const backgroundRunning = $derived(entries.length === 0 && (history?.some((h) => h.status === "running") ?? false));
  $effect(() => {
    if (!backgroundRunning) return;
    const timer = setInterval(loadHistory, 3_000);
    return () => clearInterval(timer);
  });

  loadHarnesses();
  // Läuft in diesem Projekt noch eine Sitzung, wird sie gleich wieder angezeigt.
  loadHistory().then(() => {
    const next = wanted?.record
      ? history?.find((h) => h.id === wanted.record)
      : history?.find((h) => h.status === "running");
    if (next && mode === "free" && entries.length === 0 && !handedOver && !task.trim()) openSession(next);
  });
</script>

<SessionHeader
  {mode}
  {workdir}
  hasEntries={entries.length > 0}
  {running}
  onModeChange={(next) => (mode = next)}
  onNewSession={newSession}
/>

<RewindDialog
  {historyId}
  target={rewind}
  onReset={(entry) => {
    entries.push(entry);
    scrollDown();
  }}
  onBranch={branchOff}
  onClose={() => (rewind = null)}
/>

{#if mode === "flow"}
  <FeatureFlow {workdir} {onHistory} />
{:else if mode === "parallel"}
  <ParallelAgents repo={workdir} />
{:else}
  {#if error}
    <p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>
  {/if}

  {#if harnesses && installed.length === 0}
    <section class="ui-card">
      <h2>{t("sessions.noAgent")}</h2>
      <p class="ui-muted">
        {t("sessions.noAgentText", { agents: agentNames() })}
      </p>
    </section>
  {:else}
    <SessionSetup
      {installed}
      bind:harness
      bind:autonomy
      bind:ask
      {current}
      {remaining}
      {workdir}
      {running}
      locked={running || entries.length > 0}
    />

    <SessionFeed
      bind:this={feedView}
      {entries}
      {workdir}
      {harness}
      {agentLabel}
      {model}
      {spent}
      {running}
      {starting}
      {waiting}
      onRewind={(target) => (rewind = target)}
      onAnswer={answer}
      {onReview}
    />

    {#if historyId && entries.length > 0 && !running && !starting && (limit || interrupted)}
      <ResumeCard
        work="session"
        id={historyId}
        agent={current}
        project={workdir}
        {limit}
        {interrupted}
        setup={{ autonomy, ask: ask && (current?.live_questions ?? false) }}
        onnow={resume}
      />
    {/if}

    {#if queued.length > 0}
      <MessageQueue
        items={queued}
        {running}
        steerable={listening}
        disabled={starting || steering}
        onmove={reorder}
        onsay={(item) => steer(() => queueApi.say(historyId!, item.id))}
        onedit={edit}
        onremove={withdraw}
        onsend={sendQueued}
      />
    {/if}

    <SessionComposer
      bind:this={composerView}
      {attached}
      {harness}
      bind:task
      hasEntries={entries.length > 0}
      hasSessionId={sessionId !== null}
      canHandOver={entries.length > 0 && historyId !== null && installed.some((h) => h.kind !== harness)}
      {running}
      {starting}
      {listening}
      {canStart}
      {canQueue}
      {briefFrom}
      {branched}
      {agentLabel}
      {isMac}
      onStart={start}
      onEnqueue={enqueue}
      onStop={stop}
      onHandOver={handOver}
    />

    {#if entries.length === 0 && history}
      <SessionHistory
        {history}
        {monthUsage}
        {agentLabel}
        onOpen={openSession}
        onRemove={removeSession}
        {onHistory}
      />
    {/if}
  {/if}
{/if}

<style>
  h2 { font-size: 15px; margin: 0 0 6px; }
  p { margin: 0; }
</style>
