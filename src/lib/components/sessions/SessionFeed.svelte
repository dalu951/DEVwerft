<script lang="ts">
  import AgentRequest from "#lib/components/AgentRequest.svelte";
  import LostTests from "#lib/components/proof/LostTests.svelte";
  import { resetText, type RewindTarget } from "#lib/checkpoint";
  import { toolLabel, type Answer, type HarnessKind } from "#lib/harness";
  import { spentLine, type Entry } from "#lib/history";
  import { said, t } from "#lib/i18n/index.svelte";

  // Unterhaltungs-Verlauf einer freien Sitzung inkl. Rückfragen, Werkzeugaufrufen und Ergebnis-Karten.
  let {
    entries,
    workdir,
    harness,
    agentLabel,
    model,
    spent,
    running,
    starting,
    waiting,
    onRewind,
    onAnswer,
    onReview,
  }: {
    entries: Entry[];
    workdir: string;
    harness: HarnessKind | null;
    agentLabel: (kind: HarnessKind) => string;
    model: string | null;
    spent: string;
    running: boolean;
    starting: boolean;
    waiting: boolean;
    onRewind: (target: RewindTarget) => void;
    onAnswer: (requestId: string, value: Answer) => Promise<void>;
    onReview?: () => void;
  } = $props();

  let feed = $state<HTMLElement | null>(null);

  /** Der Auftrag, bei dem der Agent gerade ist. */
  const taskBefore = (entry: Entry) =>
    entries.slice(0, entries.indexOf(entry)).findLast((e) => e.type === "task")?.text ?? "";

  export function scrollDown() {
    queueMicrotask(() => feed?.scrollTo({ top: feed.scrollHeight, behavior: "smooth" }));
  }
</script>

{#if entries.length > 0 && (model || spent)}
  <p class="session-meta ui-muted">
    {[harness ? agentLabel(harness) : null, model, spent].filter(Boolean).join(" · ")}
  </p>
{/if}

{#if entries.length > 0}
  <section class="feed" bind:this={feed} aria-live="polite">
    {#each entries as entry (entry)}
      {#if entry.type === "task"}
        <div class="task">
          {entry.text}
          {#if entry.files?.length}<small>{t("attach.entry", { names: entry.files.join(", ") })}</small>{/if}
        </div>
        {#if entry.checkpoint && !running && !starting}
          {const checkpoint = $derived(entry.checkpoint)}
          <button
            class="ui-btn small-btn rewind"
            title={t("rewind.openHint")}
            aria-label={t("rewind.openFor", { task: entry.text.split("\n")[0] })}
            onclick={() => onRewind({ checkpoint, task: entry.text })}
          >
            {t("rewind.open")}
          </button>
        {/if}
      {:else if entry.type === "text"}
        <p class="text">{entry.text}</p>
      {:else if entry.type === "tool"}
        <div class={["tool", entry.failed && "failed"]}>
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
            <button class="ui-btn small-btn" onclick={() => onRewind({ checkpoint: entry.checkpoint, task: null })}>
              {t("rewind.undo")}
            </button>
          {/if}
        </div>
      {:else if entry.type === "request"}
        {const request = $derived(entry.event)}
        {#if request.kind === "approval" || request.kind === "question"}
          <AgentRequest
            {request}
            answered={entry.answered ?? (running ? null : t("req.obsolete"))}
            asker={{ project: workdir, harness, topic: taskBefore(entry) }}
            onanswer={(a) => onAnswer(request.request_id, a)}
          />
        {/if}
      {:else}
        <div class={["result ui-card", !entry.success && "bad"]}>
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

<style>
  p { margin: 0; }
  .session-meta { font-size: 12px; margin-top: 14px; }
  .feed { display: flex; flex-direction: column; gap: 8px; margin: 16px 0; max-height: 45vh; overflow-y: auto; padding-right: 4px; }
  .task { align-self: flex-end; max-width: 80%; background: var(--primary-bg); color: var(--primary-fg); padding: 10px 14px; border-radius: 14px 14px 4px 14px; white-space: pre-wrap; }
  .task small { display: block; margin-top: 6px; opacity: 0.75; font-size: 12px; }
  .text { line-height: 1.55; white-space: pre-wrap; }
  .tool { display: flex; align-items: center; gap: 8px; font-size: 12px; padding: 4px 10px; border-left: 2px solid var(--border); }
  .tool.failed { border-color: var(--err-fg); }
  .verb { color: var(--text-soft); font-weight: 500; white-space: nowrap; }
  .tool code { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .notice { font-size: 12px; }
  .rewind { align-self: flex-end; margin-top: -4px; }
  .reset { display: flex; align-items: center; justify-content: space-between; gap: 12px; background: var(--accent-soft); border-radius: 10px; padding: 8px 14px; font-size: 13px; }
  .result { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; padding: 14px 16px; }
  .result.bad { border-color: var(--err-fg); }
  .result p { white-space: pre-wrap; line-height: 1.5; }
  .cost { font-size: 12px; }
  .working { font-size: 12px; }
  /* Der Punkt pulsiert, nicht der Text: Der bleibt lesbar. */
  .working::before { content: ""; display: inline-block; width: 6px; height: 6px; margin-right: 7px; border-radius: 50%; background: currentColor; vertical-align: middle; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.4; } }
  .small-btn { font-size: 12px; padding: 4px 8px; white-space: nowrap; border-color: transparent; background: transparent; color: var(--text-muted); }
  .small-btn:hover { color: inherit; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .verb { color: var(--text-muted); }
  }
  :global(:root[data-theme="dark"]) .verb { color: var(--text-muted); }
</style>
