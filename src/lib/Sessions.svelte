<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import { i18n, t, said } from "#lib/i18n/index.svelte";
  import { onDestroy, tick } from "svelte";
  import { Channel, invoke } from "#lib/tauri";
  import { listen as listenApp } from "@tauri-apps/api/event";
  import { AttachmentDraft } from "#lib/attachments.svelte";
  import { withBudget } from "#lib/budget.svelte";
  import {
    agentNames,
    AUTONOMY_LEVELS,
    askHint,
    autonomyHint,
    fitAutonomy,
    hooksConsent,
    toolLabel,
    type Answer,
    type Autonomy,
    type HarnessInfo,
    type HarnessKind,
    type SessionRequest,
  } from "#lib/harness";
  import { quota, quotaText } from "#lib/quota.svelte";
  import FeatureFlow from "#lib/components/flow/FeatureFlow.svelte";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import ProtectionBadge from "#lib/components/ProtectionBadge.svelte";
  import ParallelAgents from "#lib/components/ParallelAgents.svelte";
  import Attachments from "#lib/components/Attachments.svelte";
  import AgentRequest from "#lib/components/AgentRequest.svelte";
  import RewindDialog from "#lib/components/RewindDialog.svelte";
  import MessageQueue from "#lib/components/MessageQueue.svelte";
  import LostTests from "#lib/components/proof/LostTests.svelte";
  import ResumeCard from "#lib/components/ResumeCard.svelte";
  import { resumeApi, type Limit } from "#lib/resume.svelte";
  import type { ProjectView } from "#lib/projects.svelte";
  import { prefs } from "#lib/prefs.svelte";
  import { pendingTask } from "#lib/pendingTask.svelte";
  import { archiveApi } from "#lib/archive";
  import { resetText, type RewindTarget } from "#lib/checkpoint";
  import { handover } from "#lib/handover.svelte";
  import { pendingIssue } from "#lib/flowIssue.svelte";
  import { inbox } from "#lib/inbox.svelte";
  import { joinDrafts, queueApi, Turns, type Queued, type SessionUpdate } from "#lib/queue.svelte";
  import {
    historyApi,
    newHistoryId,
    periodStart,
    spentLine,
    statusClass,
    statusLabel,
    when,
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

  type Mode = "flow" | "free" | "parallel";
  const storedMode = globalThis.localStorage?.getItem(MODE_KEY);
  let mode = $state<Mode>(storedMode === "free" || storedMode === "parallel" ? storedMode : "flow");
  $effect(() => {
    if (pendingIssue.current && pendingIssue.current.repo === workdir) mode = "flow";
  });
  $effect(() => {
    globalThis.localStorage?.setItem(MODE_KEY, mode);
  });

  // Aus dem Posteingang: genau diese Sitzung öffnen (ADR-0062).
  const wanted = inbox.take(project.path, ["session", "parallel"]);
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
  let input = $state<HTMLTextAreaElement | null>(null);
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
  /** Der Auftrag, bei dem der Agent gerade ist. */
  const taskBefore = (entry: Entry) =>
    entries.slice(0, entries.indexOf(entry)).findLast((e) => e.type === "task")?.text ?? "";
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
  let feed = $state<HTMLElement | null>(null);

  // Verlauf (ADR-0018): jede freie Sitzung bleibt erhalten, auch wenn die
  // Ansicht gewechselt wird. Eine laufende Sitzung wird wieder angehängt.
  let historyId = $state<string | null>(null);
  let history = $state<SessionSummary[] | null>(null);
  let model = $state<string | null>(null);
  let monthUsage = $state<UsageTotals | null>(null);
  let confirmDelete = $state<string | null>(null);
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
  const monthLine = $derived.by(() => {
    if (!monthUsage) return "";
    const u = monthUsage;
    const runs = t("history.runs", { count: u.runs });
    const rest = spentLine(u.priced_runs ? u.cost_usd : null, { input: u.input_tokens, output: u.output_tokens });
    return rest ? `${runs} · ${rest}` : runs;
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
        const attached = await historyApi.attach(summary.id, listen());
        if (attached) {
          show(attached.record);
          turns.start(attached.process_id);
          turns.between = attached.record.status !== "running";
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
    const draft = task;
    await openSession(summary);
    task = draft;
  }
  const phone = listenApp<{ project: string; id: string }>("session-from-phone", ({ payload }) => {
    if (payload.project === workdir) followPhone(payload.id);
  }).catch(() => null);
  onDestroy(() => phone.then((stop) => stop?.()));

  async function removeSession(id: string) {
    if (confirmDelete !== id) {
      confirmDelete = id;
      return;
    }
    confirmDelete = null;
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
    tick().then(() => {
      input?.focus();
      input?.setSelectionRange(brief.length, brief.length);
      input?.scrollTo({ top: input.scrollHeight });
    });
  }

  function scrollDown() {
    queueMicrotask(() => feed?.scrollTo({ top: feed.scrollHeight, behavior: "smooth" }));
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
      const { autonomy, ask } = requestFor(harness, "", null);
      await withBudget(workdir, (overBudget) => resumeApi.session(id, { autonomy, ask }, channel, overBudget));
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
    const listening = resumeApi.onResumed(async ({ id }) => {
      if (mode !== "free" || running) return;
      if (entries.length === 0) return loadHistory();
      if (id !== historyId) return;
      const draft = task;
      const now = await historyApi.attach(id, listen()).catch(() => null);
      // Ein kurzer Lauf kann schon zu Ende sein.
      show(now?.record ?? (await historyApi.get(id)));
      if (now) {
        turns.start(now.process_id);
        turns.between = now.record.status !== "running";
      }
      task = draft;
      scrollDown();
    });
    return () => void listening.then((stop) => stop()).catch(() => {});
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

<header>
  <div>
    <h1>{t("sessions.title")}</h1>
    <p class="ui-muted">
      {mode === "flow" ? t("sessions.flowIntro") : mode === "parallel" ? t("sessions.parallelIntro") : t("sessions.freeIntro")}
    </p>
  </div>
  <div class="head-actions">
    <ProtectionBadge project={workdir} />
    {#if mode === "free" && entries.length > 0}
      <button class="ui-btn" onclick={newSession} title={running ? t("sessions.keepsRunning") : undefined}>
        {running ? t("sessions.all") : t("sessions.new")}
      </button>
    {/if}
    <div class="segments" role="tablist" aria-label={t("sessions.mode")}>
      <button role="tab" aria-selected={mode === "flow"} class:active={mode === "flow"} onclick={() => (mode = "flow")} disabled={running}>{t("sessions.modeFlow")}</button>
      <button role="tab" aria-selected={mode === "free"} class:active={mode === "free"} onclick={() => (mode = "free")}>{t("sessions.modeFree")}</button>
      <button role="tab" aria-selected={mode === "parallel"} class:active={mode === "parallel"} onclick={() => (mode = "parallel")} disabled={running}>{t("sessions.modeParallel")}</button>
    </div>
  </div>
</header>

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
  <section class="ui-card setup" aria-label={t("sessions.setup")}>
    <label class="field">
      <span>{t("sessions.agent")}</span>
      <select class="ui-input" bind:value={harness} disabled={running || entries.length > 0}>
        {#each installed as h}
          <option value={h.kind}>{h.label}</option>
        {/each}
      </select>
      {#if remaining}<span class="hint-small">{remaining}</span>{/if}
    </label>
    <label class="field">
      <span>{t("sessions.autonomy")}</span>
      <select class="ui-input" bind:value={autonomy} disabled={running}>
        {#each AUTONOMY_LEVELS as level}
          <option value={level.value} disabled={current ? !current.autonomy.includes(level.value) : false}>
            {level.label}
          </option>
        {/each}
      </select>
      {#if autonomyHint(current)}<span class="hint-small">{autonomyHint(current)}</span>{/if}
    </label>
    {#if current?.live_questions}
      <label class="ask">
        <input type="checkbox" bind:checked={ask} disabled={running} />
        <span>
          <strong>{t("req.askMe")}</strong>
          <span class="hint-small">{askHint(current)}</span>
        </span>
      </label>
    {/if}
    <CommandNote {harness} project={workdir} {autonomy} asks={ask && (current?.live_questions ?? false)} />
  </section>

  {#if entries.length > 0 && (model || spent)}
    <p class="session-meta ui-muted">
      {[harness ? agentLabel(harness) : null, model, spent].filter(Boolean).join(" · ")}
    </p>
  {/if}

  {#if entries.length > 0}
    <section class="feed" bind:this={feed} aria-live="polite">
      {#each entries as entry}
        {#if entry.type === "task"}
          <div class="task">
            {entry.text}
            {#if entry.files?.length}<small>{t("attach.entry", { names: entry.files.join(", ") })}</small>{/if}
          </div>
          {#if entry.checkpoint && !running && !starting}
            {@const checkpoint = entry.checkpoint}
            <button
              class="ui-btn small-btn rewind"
              title={t("rewind.openHint")}
              aria-label={t("rewind.openFor", { task: entry.text.split("\n")[0] })}
              onclick={() => (rewind = { checkpoint, task: entry.text })}
            >
              {t("rewind.open")}
            </button>
          {/if}
        {:else if entry.type === "text"}
          <p class="text">{entry.text}</p>
        {:else if entry.type === "tool"}
          <div class="tool" class:failed={entry.failed}>
            <span class="verb">{toolLabel(entry.name)}</span>
            <code>{entry.detail}</code>
            {#if entry.failed}<span class="ui-badge ui-err">{t("sessions.failed")}</span>{/if}
          </div>
        {:else if entry.type === "notice"}
          <p class="notice ui-muted">{said(entry.text)}</p>
        {:else if entry.type === "reset"}
          <div class="reset" role="status">
            <span>{resetText(entry.task)}</span>
            {#if !running && !starting}
              <button class="ui-btn small-btn" onclick={() => (rewind = { checkpoint: entry.checkpoint, task: null })}>{t("rewind.undo")}</button>
            {/if}
          </div>
        {:else if entry.type === "request"}
          {@const request = entry.event}
          {#if request.kind === "approval" || request.kind === "question"}
            <AgentRequest
              {request}
              answered={entry.answered ?? (running ? null : t("req.obsolete"))}
              asker={{ project: workdir, harness, topic: taskBefore(entry) }}
              onanswer={(a) => answer(request.request_id, a)}
            />
          {/if}
        {:else}
          <div class="result ui-card" class:bad={!entry.success}>
            <span class="ui-badge {entry.success ? 'ui-ok' : 'ui-err'}">
              {entry.success ? t("sessions.done") : t("sessions.aborted")}
            </span>
            <p>{(entry.success ? entry.summary : said(entry.summary)) || t("sessions.noSummary")}</p>
            {#if spentLine(entry.cost, entry.tokens)}
              <span class="ui-muted cost">{entry.cost !== null ? t("sessions.approx") : ""}{spentLine(entry.cost, entry.tokens)}</span>
            {/if}
            {#if entry.success && !running && entry === entries.at(-1)}
              <LostTests project={workdir} />
            {/if}
            {#if entry.success && onReview && !running}
              <button class="ui-btn" onclick={onReview}>{t("sessions.reviewChanges")}</button>
            {/if}
          </div>
        {/if}
      {/each}
      {#if running}
        <p class="ui-muted working">{waiting ? t("sessions.waiting") : t("sessions.working")}</p>
      {/if}
    </section>
  {/if}

  {#if historyId && entries.length > 0 && !running && !starting && (limit || interrupted)}
    <ResumeCard work="session" id={historyId} agent={current} project={workdir} {limit} {interrupted} setup={{ autonomy, ask: ask && (current?.live_questions ?? false) }} onnow={resume} />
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

  {#if briefFrom}
    <div class="brief" role="status">
      <strong>{t("archive.briefTitle", { agent: agentLabel(briefFrom) })}</strong>
      <p>{t("archive.briefHint")}</p>
    </div>
  {/if}
  {#if branched}
    <div class="brief" role="status">
      <strong>{t("rewind.branchTitle")}</strong>
      <p>{t("rewind.branchHint")}</p>
    </div>
  {/if}
  <section class="composer">
    <Attachments draft={attached} {harness} disabled={starting}>
    <Dictate bind:value={task} disabled={starting}>
    <textarea
      class="ui-input"
      bind:this={input}
      rows={briefFrom || branched ? 16 : 3}
      placeholder={running
        ? t("queue.placeholder")
        : entries.length > 0
          ? t("sessions.followUp")
          : t("sessions.prompt")}
      bind:value={task}
      onkeydown={(e) => {
        if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey)) return;
        if (running) enqueue(false);
        else if (canStart) start(entries.length > 0);
      }}
    ></textarea>
    </Dictate>
    </Attachments>
    <div class="actions">
      <span class="ui-muted hint">
        {running
          ? t(listening ? "queue.hintSay" : "queue.hint")
          : t("sessions.shortcut", { ctrl: isMac ? "⌘" : t("palette.ctrl") })}
      </span>
      {#if running}
        <button class="ui-btn danger" onclick={stop}>{t("sessions.stop")}</button>
        {#if listening}
          <button class="ui-btn" disabled={!canQueue || attached.files.length > 0} onclick={() => enqueue(true)}>{t("queue.say")}</button>
        {/if}
        <button class="ui-btn primary" disabled={!canQueue} onclick={() => enqueue(false)}>{t("queue.add")}</button>
      {:else}
        {#if entries.length > 0 && historyId && installed.some((h) => h.kind !== harness)}
          <button class="ui-btn" onclick={handOver}>{t("archive.handoff")}</button>
        {/if}
        <button class="ui-btn primary" disabled={!canStart} onclick={() => start(entries.length > 0 && sessionId !== null)}>
          {starting ? t("sessions.starting") : entries.length > 0 ? t("sessions.continue") : t("sessions.start")}
        </button>
      {/if}
    </div>
  </section>

  {#if entries.length === 0 && history}
    <section class="history" aria-labelledby="h-history">
      <div class="history-head">
        <h2 id="h-history">{t("history.title")}</h2>
        {#if monthUsage && monthUsage.runs > 0}
          <span class="ui-muted small">
            {t("history.month", { line: monthLine })}
          </span>
        {/if}
        {#if onHistory}<button class="ui-btn small-btn" onclick={onHistory}>{t("archive.all")}</button>{/if}
      </div>
      {#if history.length === 0}
        <p class="ui-muted small empty-history">
          {t("history.empty")}
        </p>
      {:else}
        <ul class="history-list">
          {#each history as item (item.id)}
            <li>
              <button class="history-open" onclick={() => openSession(item)}>
                <span class="history-title">{item.title || t("history.untitled")}</span>
                <span class="history-sub ui-muted">
                  {[
                    when(item.updated_at),
                    agentLabel(item.harness),
                    item.model,
                    item.turns > 1 ? t("history.turns", { n: item.turns }) : null,
                    spentLine(item.cost_usd, item.tokens),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </button>
              {#if item.status !== "done"}
                <span class="ui-badge {statusClass[item.status]}">{statusLabel[item.status]}</span>
              {/if}
              {#if item.status !== "running"}
                <button
                  class="ui-btn small-btn"
                  class:confirm={confirmDelete === item.id}
                  onclick={() => removeSession(item.id)}
                  onblur={() => confirmDelete === item.id && (confirmDelete = null)}
                  aria-label={t("history.remove", { title: item.title })}
                >
                  {confirmDelete === item.id ? t("history.confirm") : t("common.remove")}
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}
{/if}

{/if}

<style>
  header { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; margin-bottom: 16px; }
  h1 { font-size: 22px; margin: 0 0 4px; }
  h2 { font-size: 15px; margin: 0 0 6px; }
  .head-actions { display: flex; align-items: center; gap: 10px; }
  .segments { display: flex; background: #f4f4f5; border-radius: 8px; padding: 3px; gap: 2px; font-size: 13px; }
  .segments button { all: unset; padding: 4px 10px; border-radius: 6px; cursor: pointer; white-space: nowrap; }
  .segments button.active { background: #fff; box-shadow: 0 1px 2px rgb(0 0 0 / 0.08); font-weight: 500; }
  p { margin: 0; }
  .setup { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; padding: 16px; }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--text-muted); }
  .ask { grid-column: 1 / -1; display: flex; gap: 10px; align-items: flex-start; font-size: 13px; cursor: pointer; }
  .ask span { display: grid; gap: 2px; }
  .ask input { margin-top: 3px; }
  .hint-small { font-size: 11px; color: var(--text-subtle); }
  .feed { display: flex; flex-direction: column; gap: 8px; margin: 16px 0; max-height: 45vh; overflow-y: auto; padding-right: 4px; }
  .task { align-self: flex-end; max-width: 80%; background: #18181b; color: #fff; padding: 10px 14px; border-radius: 14px 14px 4px 14px; white-space: pre-wrap; }
  .task small { display: block; margin-top: 6px; opacity: 0.75; font-size: 12px; }
  .text { line-height: 1.55; white-space: pre-wrap; }
  .tool { display: flex; align-items: center; gap: 8px; font-size: 12px; padding: 4px 10px; border-left: 2px solid #e4e4e7; }
  .tool.failed { border-color: #fca5a5; }
  .verb { color: var(--text-soft); font-weight: 500; white-space: nowrap; }
  .tool code { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .notice { font-size: 12px; }
  .rewind { align-self: flex-end; margin-top: -4px; }
  .reset { display: flex; align-items: center; justify-content: space-between; gap: 12px; background: var(--accent-soft); border-radius: 10px; padding: 8px 14px; font-size: 13px; }
  .result { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; padding: 14px 16px; }
  .result.bad { border-color: #fecaca; }
  .result p { white-space: pre-wrap; line-height: 1.5; }
  .cost { font-size: 12px; }
  .working { font-size: 12px; }
  /* Der Punkt pulsiert, nicht der Text: Der bleibt lesbar. */
  .working::before { content: ""; display: inline-block; width: 6px; height: 6px; margin-right: 7px; border-radius: 50%; background: currentColor; vertical-align: middle; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.4; } }
  .composer { margin-top: 16px; display: flex; flex-direction: column; gap: 8px; }
  .brief { margin-top: 16px; background: var(--accent-soft); border-radius: 10px; padding: 12px 16px; line-height: 1.55; }
  .composer textarea { width: 100%; resize: vertical; min-height: 72px; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; }
  .hint { font-size: 12px; }
  .small { font-size: 12px; }
  .session-meta { font-size: 12px; margin-top: 14px; }
  .history { margin-top: 28px; }
  .history-head { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; margin-bottom: 8px; }
  .history-head h2 { margin: 0; }
  .empty-history { padding: 14px 0; }
  .history-list { list-style: none; margin: 0; padding: 0; border: 1px solid #e4e4e7; border-radius: 12px; overflow: hidden; }
  .history-list li { display: flex; align-items: center; gap: 10px; padding: 0 12px 0 0; border-top: 1px solid #f4f4f5; }
  .history-list li:first-child { border-top: none; }
  .history-open { all: unset; flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; padding: 11px 16px; cursor: pointer; }
  .history-open:hover .history-title { text-decoration: underline; }
  .history-open:focus-visible { outline: 2px solid #2563eb; outline-offset: -2px; }
  .history-title { font-size: 14px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .history-sub { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .small-btn { font-size: 12px; padding: 4px 8px; white-space: nowrap; border-color: transparent; background: transparent; color: var(--text-muted); }
  .small-btn:hover { color: inherit; }
  .small-btn.confirm { color: var(--err-fg); }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .segments { background: #27272a; }
    :global(:root:not([data-theme="light"])) .segments button.active { background: #09090b; }
    :global(:root:not([data-theme="light"])) .task { background: #fafafa; color: #09090b; }
    :global(:root:not([data-theme="light"])) .tool { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .verb { color: var(--text-muted); }
    :global(:root:not([data-theme="light"])) .history-list { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .history-list li { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .segments { background: #27272a; }
  :global(:root[data-theme="dark"]) .segments button.active { background: #09090b; }
  :global(:root[data-theme="dark"]) .task { background: #fafafa; color: #09090b; }
  :global(:root[data-theme="dark"]) .tool { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .verb { color: var(--text-muted); }
  :global(:root[data-theme="dark"]) .history-list { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .history-list li { border-color: #27272a; }
</style>
