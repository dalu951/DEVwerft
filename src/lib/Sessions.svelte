<script lang="ts">
  import { Channel, invoke } from "@tauri-apps/api/core";
  import {
    AGENT_NAMES,
    AUTONOMY_LEVELS,
    autonomyHint,
    fitAutonomy,
    hooksConsent,
    toolLabel,
    type Answer,
    type Autonomy,
    type HarnessInfo,
    type HarnessKind,
    type SessionEvent,
    type SessionRequest,
  } from "$lib/harness";
  import FeatureFlow from "$lib/components/flow/FeatureFlow.svelte";
  import ParallelAgents from "$lib/components/ParallelAgents.svelte";
  import AgentRequest from "$lib/components/AgentRequest.svelte";
  import type { ProjectView } from "$lib/projects.svelte";

  // Agenten arbeiten immer im gewählten Projekt (ADR-0016).
  let { project }: { project: ProjectView } = $props();
  const workdir = $derived(project.path);

  type Entry =
    | { type: "task"; text: string }
    | { type: "text"; text: string }
    | { type: "tool"; name: string; detail: string; failed: boolean }
    | { type: "notice"; text: string }
    | { type: "request"; event: Extract<SessionEvent, { kind: "approval" } | { kind: "question" }>; answered: string | null }
    | { type: "result"; success: boolean; summary: string; cost: number | null };

  const MODE_KEY = "devwerft.sessions.mode";
  const ASK_KEY = "devwerft.sessions.ask";

  type Mode = "flow" | "free" | "parallel";
  const storedMode = globalThis.localStorage?.getItem(MODE_KEY);
  let mode = $state<Mode>(storedMode === "free" || storedMode === "parallel" ? storedMode : "flow");
  $effect(() => {
    globalThis.localStorage?.setItem(MODE_KEY, mode);
  });

  let harnesses = $state<HarnessInfo[] | null>(null);
  let harness = $state<HarnessKind | null>(null);
  let autonomy = $state<Autonomy>("careful");
  let task = $state("");
  // Rückfragen live (ADR-0026): standardmäßig an, abschaltbar.
  let ask = $state(globalThis.localStorage?.getItem(ASK_KEY) !== "false");
  $effect(() => {
    globalThis.localStorage?.setItem(ASK_KEY, String(ask));
  });

  let entries = $state<Entry[]>([]);
  let running = $state(false);
  let starting = $state(false);
  let sessionId = $state<string | null>(null);
  let processId = $state<number | null>(null);
  let error = $state<string | null>(null);
  let feed = $state<HTMLElement | null>(null);

  const installed = $derived(harnesses?.filter((h) => h.installed) ?? []);
  const current = $derived(installed.find((h) => h.kind === harness));
  // Kann der gewählte Agent die Stufe nicht, gilt die nächste, die er kann.
  $effect(() => {
    const fitted = fitAutonomy(current, autonomy);
    if (fitted !== autonomy) autonomy = fitted;
  });
  const waiting = $derived(entries.some((e) => e.type === "request" && e.answered === null));
  const canStart = $derived(
    !running && !starting && harness !== null && workdir.trim() !== "" && task.trim() !== "",
  );

  async function loadHarnesses() {
    try {
      harnesses = await invoke<HarnessInfo[]>("harnesses");
      harness ??= harnesses.find((h) => h.installed)?.kind ?? null;
    } catch (err) {
      error = String(err);
    }
  }

  function onEvent(event: SessionEvent) {
    switch (event.kind) {
      case "started":
        sessionId = event.session_id || sessionId;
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
      case "approval":
      case "question":
        entries.push({ type: "request", event, answered: null });
        break;
      case "answered": {
        const open = entries.find((e) => e.type === "request" && e.event.request_id === event.request_id);
        if (open && open.type === "request") open.answered = event.summary;
        break;
      }
      case "finished":
        // Was beim Ende noch offen war, hat sich erledigt.
        for (const e of entries) if (e.type === "request" && e.answered === null) e.answered = "Nicht mehr nötig";
        sessionId = event.session_id ?? sessionId;
        entries.push({
          type: "result",
          success: event.success,
          summary: event.summary,
          cost: event.cost_usd,
        });
        running = false;
        processId = null;
        break;
    }
    queueMicrotask(() => feed?.scrollTo({ top: feed.scrollHeight, behavior: "smooth" }));
  }

  async function start(followUp: boolean) {
    if (!harness) return;
    error = null;
    starting = true;
    const text = task.trim();
    if (!followUp) {
      entries = [];
      sessionId = null;
    }
    entries.push({ type: "task", text });
    task = "";
    const channel = new Channel<SessionEvent>();
    channel.onmessage = onEvent;
    const request: SessionRequest = {
      harness,
      workdir: workdir.trim(),
      task: text,
      autonomy,
      resume: followUp ? sessionId : null,
      ask: ask && (current?.live_questions ?? false),
    };
    try {
      running = true;
      processId = await invoke<number>("session_start", {
        request,
        hooks: hooksConsent(),
        onEvent: channel,
      });
    } catch (err) {
      running = false;
      task = text;
      entries.push({ type: "result", success: false, summary: String(err), cost: null });
    } finally {
      starting = false;
    }
  }

  async function answer(requestId: string, value: Answer) {
    if (processId === null) throw new Error("Die Sitzung läuft nicht mehr.");
    await invoke("session_answer", { id: processId, request: requestId, answer: value });
  }

  async function stop() {
    if (processId === null) return;
    await invoke("session_stop", { id: processId });
  }

  function newSession() {
    entries = [];
    sessionId = null;
    task = "";
  }

  loadHarnesses();
</script>

<header>
  <div>
    <h1>Sitzungen</h1>
    <p class="ui-muted">
      {mode === "flow"
        ? "Beschreibe ein Feature. Devwerft plant, testet, setzt um, prüft und übergibt es."
        : mode === "parallel"
          ? "Mehrere Agenten gleichzeitig, jeder auf seinem eigenen Branch. Fertiges übernimmst du mit einem Klick."
          : "Arbeite frei mit dem Agenten. Er plant, testet, prüft und fasst zusammen."}
    </p>
  </div>
  <div class="head-actions">
    {#if mode === "free" && entries.length > 0 && !running}
      <button class="ui-btn" onclick={newSession}>Neue Sitzung</button>
    {/if}
    <div class="segments" role="tablist" aria-label="Arbeitsweise">
      <button role="tab" aria-selected={mode === "flow"} class:active={mode === "flow"} onclick={() => (mode = "flow")} disabled={running}>Feature bauen</button>
      <button role="tab" aria-selected={mode === "free"} class:active={mode === "free"} onclick={() => (mode = "free")}>Freie Sitzung</button>
      <button role="tab" aria-selected={mode === "parallel"} class:active={mode === "parallel"} onclick={() => (mode = "parallel")} disabled={running}>Parallel</button>
    </div>
  </div>
</header>

{#if mode === "flow"}
  <FeatureFlow {workdir} />
{:else if mode === "parallel"}
  <ParallelAgents repo={workdir} />
{:else}
{#if error}
  <p class="ui-badge ui-err" role="alert">{error}</p>
{/if}

{#if harnesses && installed.length === 0}
  <section class="ui-card">
    <h2>Kein Agent gefunden</h2>
    <p class="ui-muted">
      Installiere {AGENT_NAMES} und starte Devwerft neu. Alles Weitere richtet Devwerft selbst ein.
    </p>
  </section>
{:else}
  <section class="ui-card setup" aria-label="Sitzung einrichten">
    <label class="field">
      <span>Agent</span>
      <select class="ui-input" bind:value={harness} disabled={running || entries.length > 0}>
        {#each installed as h}
          <option value={h.kind}>{h.label}</option>
        {/each}
      </select>
    </label>
    <label class="field">
      <span>Freiheit</span>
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
          <strong>Rückfragen an mich</strong>
          <span class="hint-small">Statt still abzulehnen, fragt der Agent nach. Antworten geht auch auf dem gekoppelten Handy.</span>
        </span>
      </label>
    {/if}
  </section>

  {#if entries.length > 0}
    <section class="feed" bind:this={feed} aria-live="polite">
      {#each entries as entry}
        {#if entry.type === "task"}
          <div class="task">{entry.text}</div>
        {:else if entry.type === "text"}
          <p class="text">{entry.text}</p>
        {:else if entry.type === "tool"}
          <div class="tool" class:failed={entry.failed}>
            <span class="verb">{toolLabel(entry.name)}</span>
            <code>{entry.detail}</code>
            {#if entry.failed}<span class="ui-badge ui-err">fehlgeschlagen</span>{/if}
          </div>
        {:else if entry.type === "notice"}
          <p class="notice ui-muted">{entry.text}</p>
        {:else if entry.type === "request"}
          <AgentRequest request={entry.event} answered={entry.answered} onanswer={(a) => answer(entry.event.request_id, a)} />
        {:else}
          <div class="result ui-card" class:bad={!entry.success}>
            <span class="ui-badge {entry.success ? 'ui-ok' : 'ui-err'}">
              {entry.success ? "Fertig" : "Abgebrochen"}
            </span>
            <p>{entry.summary || "Keine Zusammenfassung."}</p>
            {#if entry.cost !== null}
              <span class="ui-muted cost">ca. {entry.cost.toFixed(2)} USD</span>
            {/if}
          </div>
        {/if}
      {/each}
      {#if running && waiting}
        <p class="ui-muted working">Wartet auf deine Antwort …</p>
      {:else if running}
        <p class="ui-muted working">Der Agent arbeitet …</p>
      {/if}
    </section>
  {/if}

  <section class="composer">
    <textarea
      class="ui-input"
      rows="3"
      placeholder={entries.length > 0
        ? "Nachfrage oder nächster Auftrag in derselben Sitzung"
        : "Was soll gebaut oder behoben werden? Zum Beispiel: Füge eine Suche über alle Repos hinzu."}
      bind:value={task}
      disabled={running}
      onkeydown={(e) => {
        if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && canStart) start(entries.length > 0);
      }}
    ></textarea>
    <div class="actions">
      <span class="ui-muted hint">Strg + Enter zum Starten</span>
      {#if running}
        <button class="ui-btn danger" onclick={stop}>Anhalten</button>
      {:else}
        <button class="ui-btn primary" disabled={!canStart} onclick={() => start(entries.length > 0 && sessionId !== null)}>
          {starting ? "Starte …" : entries.length > 0 ? "Weiter" : "Starten"}
        </button>
      {/if}
    </div>
  </section>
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
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: #71717a; }
  .hint-small { font-size: 11px; color: #a1a1aa; }
  .ask { grid-column: 1 / -1; display: flex; gap: 10px; align-items: flex-start; font-size: 13px; cursor: pointer; }
  .ask span { display: grid; gap: 2px; }
  .ask input { margin-top: 3px; }
  .feed { display: flex; flex-direction: column; gap: 8px; margin: 16px 0; max-height: 45vh; overflow-y: auto; padding-right: 4px; }
  .task { align-self: flex-end; max-width: 80%; background: #18181b; color: #fff; padding: 10px 14px; border-radius: 14px 14px 4px 14px; white-space: pre-wrap; }
  .text { line-height: 1.55; white-space: pre-wrap; }
  .tool { display: flex; align-items: center; gap: 8px; font-size: 12px; padding: 4px 10px; border-left: 2px solid #e4e4e7; }
  .tool.failed { border-color: #fca5a5; }
  .verb { color: #52525b; font-weight: 500; white-space: nowrap; }
  .tool code { color: #71717a; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .notice { font-size: 12px; }
  .result { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; padding: 14px 16px; }
  .result.bad { border-color: #fecaca; }
  .result p { white-space: pre-wrap; line-height: 1.5; }
  .cost { font-size: 12px; }
  .working { font-size: 12px; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.4; } }
  .composer { margin-top: 16px; display: flex; flex-direction: column; gap: 8px; }
  .composer textarea { width: 100%; resize: vertical; min-height: 72px; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; }
  .hint { font-size: 12px; }
  @media (prefers-color-scheme: dark) {
    .segments { background: #27272a; }
    .segments button.active { background: #09090b; }
    .task { background: #fafafa; color: #09090b; }
    .tool { border-color: #27272a; }
    .verb { color: #a1a1aa; }
  }
</style>
