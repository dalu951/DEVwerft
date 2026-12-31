<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { tick } from "svelte";
  import { flowLines, marks, searchWords, sessionLines, type ArchiveItem, type Line } from "#lib/archive";
  import Marked from "#lib/components/history/Marked.svelte";
  import { flowApi } from "#lib/flow";
  import { toolLabel, type HarnessKind } from "#lib/harness";
  import { historyApi, spentLine, statusClass, statusLabel, when } from "#lib/history";
  import { t } from "#lib/i18n/index.svelte";

  // Eine Sitzung oder ein Ablauf zum Nachlesen, mit der Fundstelle im Blick.
  let {
    item,
    query = "",
    agent,
    blocked = null,
    canHandOver,
    busy = false,
    onback,
    onresume,
    onhandover,
    onremove,
  }: {
    item: ArchiveItem;
    query?: string;
    agent: (kind: HarnessKind) => string;
    /** Warum es hier nicht weitergehen kann. */
    blocked?: string | null;
    canHandOver: boolean;
    busy?: boolean;
    onback: () => void;
    onresume: () => void;
    onhandover: () => void;
    onremove: () => void;
  } = $props();

  let lines = $state<Line[] | null>(null);
  let error = $state<string | null>(null);
  let body = $state<HTMLElement | null>(null);

  const words = $derived(searchWords(query));
  const s = $derived(item.summary);
  const running = $derived(s.status === "running");
  const resumable = $derived(item.kind === "session" && (running || item.summary.can_resume));
  const found = $derived(words.length > 0 && (lines?.some((l) => marks(l.text, words).some((p) => p.hit)) ?? false));

  $effect(() => {
    const { kind, summary } = item;
    let current = true;
    lines = null;
    error = null;
    const load = kind === "session" ? historyApi.get(summary.id).then(sessionLines) : flowApi.get(summary.id).then(flowLines);
    load.then(
      async (list) => {
        if (!current) return;
        lines = list.filter((l) => l.text.trim() || l.type === "tool" || l.type === "result");
        await tick();
        if (current) toFirst();
      },
      (err) => current && (error = String(err)),
    );
    return () => (current = false);
  });

  /** Springt zur Zeile, in der die meisten Suchwörter stehen. */
  function toFirst() {
    let best: Element | null = null;
    let top = 0;
    for (const line of body?.children ?? []) {
      const hits = new Set([...line.querySelectorAll("mark")].map((m) => m.textContent?.toLowerCase()));
      if (hits.size > top) {
        top = hits.size;
        best = line;
      }
    }
    best?.querySelector("mark")?.scrollIntoView({ block: "center" });
  }
</script>

<div class="bar">
  <button class="ui-btn" onclick={onback}>← {t("archive.back")}</button>
  <div class="actions">
    {#if found}<button class="ui-btn" onclick={toFirst}>{t("archive.toFirst")}</button>{/if}
    {#if !running}<button class="ui-btn" onclick={onremove} disabled={busy}>{t("common.remove")}</button>{/if}
    {#if canHandOver && !running}<button class="ui-btn" onclick={onhandover} disabled={busy || !!blocked}>{t("archive.handoff")}</button>{/if}
    {#if resumable}
      <button class="ui-btn primary" onclick={onresume} disabled={busy || !!blocked}>{t(running ? "archive.showLive" : "archive.resume")}</button>
    {/if}
  </div>
</div>

<header>
  <h2>{s.title || t("history.untitled")}</h2>
  <p class="ui-muted">
    {[when(s.updated_at), agent(s.harness), s.model, spentLine(s.cost_usd, s.tokens)].filter(Boolean).join(" · ")}
    {#if s.status !== "done"}<span class="ui-badge {statusClass[s.status]}">{statusLabel[s.status]}</span>{/if}
  </p>
</header>

{#if blocked}<p class="hint">{blocked}</p>{/if}
{#if error}
  <p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>
{:else if lines === null}
  <p class="ui-muted">{t("common.loading")}</p>
{:else if lines.length === 0}
  <p class="ui-muted">{t("archive.nothingInside")}</p>
{:else}
  <div class="feed" bind:this={body}>
    {#each lines as line, i (i)}
      {#if line.type === "tool"}
        <div class="tool" class:failed={line.failed}>
          <span>{toolLabel(line.name)}</span> <code><Marked text={line.text} {words} /></code>
          {#if line.failed}<span class="ui-badge ui-err">{t("sessions.failed")}</span>{/if}
        </div>
      {:else if line.type === "result"}
        <div class="ui-card result">
          <span class="ui-badge {line.success ? 'ui-ok' : 'ui-err'}">{t(line.success ? "sessions.done" : "sessions.aborted")}</span>
          <p><Marked text={line.text || t("sessions.noSummary")} {words} /></p>
        </div>
      {:else if line.type === "plan"}
        <div class="ui-card result"><strong>{t("archive.plan")}</strong><p><Marked text={line.text} {words} /></p></div>
      {:else}
        <p class={line.type}><Marked text={line.text} {words} />{#if line.files}<br /><small>{t("attach.entry", { names: line.files.join(", ") })}</small>{/if}</p>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .bar { position: sticky; top: 0; z-index: 2; display: flex; justify-content: space-between; gap: 10px; flex-wrap: wrap; padding: 10px 0; background: var(--bg); }
  .actions { display: flex; gap: 8px; flex-wrap: wrap; }
  header { margin: 6px 0 14px; }
  h2 { font-size: 17px; margin: 0 0 4px; overflow-wrap: anywhere; }
  p { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.55; }
  header p { font-size: 12px; white-space: normal; }
  .hint { background: var(--warn-bg); color: var(--warn-fg); border-radius: 8px; padding: 10px 14px; margin-bottom: 12px; font-size: 13px; }
  .feed { display: flex; flex-direction: column; gap: 10px; }
  .task { align-self: flex-end; max-width: 80%; background: var(--primary-bg); color: var(--primary-fg); padding: 10px 14px; border-radius: 14px 14px 4px 14px; }
  .note { font-size: 12px; color: var(--text-muted); }
  .tool { font-size: 12px; padding: 4px 10px; border-left: 2px solid var(--border); color: var(--text-muted); overflow-wrap: anywhere; }
  .tool.failed { border-color: var(--err-fg); }
  .tool span:first-child { font-weight: 500; color: var(--text-soft); }
  .result { padding: 14px 16px; display: flex; flex-direction: column; align-items: flex-start; gap: 8px; }
</style>
