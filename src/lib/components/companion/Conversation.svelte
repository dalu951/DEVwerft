<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import AgentRequest from "#lib/components/AgentRequest.svelte";
  import { resetText } from "#lib/checkpoint";
  import type { Asker } from "#lib/explain.svelte";
  import { toolLabel, type Answer } from "#lib/harness";
  import { statusLabel } from "#lib/history";
  import { t, said } from "#lib/i18n/index.svelte";
  import { MAX_MESSAGE, type Talk } from "#lib/talk.svelte";

  // Eine ganze Unterhaltung am Handy, mit Feld zum Weiterschreiben (ADR-0078).
  let {
    talk,
    online,
    canWrite,
    onAnswer,
    explainer,
    children,
  }: {
    talk: Talk;
    online: boolean;
    /** Am Rechner freigegeben. `undefined`: Er ist zu alt dafür. */
    canWrite: boolean | undefined;
    onAnswer: (session: number, request: string, answer: Answer) => Promise<void>;
    /** Wer die Fragen dieser Anfrage einfach erklären kann. */
    explainer: (session: number, request: string) => Asker | null;
    /** Steht zwischen Verlauf und Eingabe. */
    children?: Snippet;
  } = $props();

  const view = $derived(talk.view);
  const running = $derived(view?.session != null);
  const waitsForYou = $derived(view?.entries.some((e) => e.type === "request" && e.answered === null) ?? false);

  let end = $state<HTMLElement | null>(null);
  let shown: string | null = null;
  // Beim Öffnen ans Ende, danach nur, wenn man dort schon liest.
  $effect.pre(() => {
    if (!view) return;
    const fresh = shown !== view.id;
    const near = (end?.getBoundingClientRect().top ?? 0) < globalThis.innerHeight + 80;
    shown = view.id;
    if (fresh || near) tick().then(() => end?.scrollIntoView({ block: "end" }));
  });

  /** Oft ist das Ergebnis Wort für Wort die letzte Nachricht des Agenten. */
  function saidBefore(at: number): boolean {
    const [before, entry] = [view?.entries[at - 1], view?.entries[at]];
    return before?.type === "text" && entry?.type === "result" && before.text.trim() === entry.summary.trim();
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    talk.send();
  }
</script>

{#if talk.error}<div class="notice error" role="alert">{talk.error}</div>{/if}

{#if !view}
  {#if !talk.error}<p class="muted small">{t("common.loading")}</p>{/if}
{:else}
  <h1>{view.title}</h1>
  <p class="muted small">
    {[view.project, view.agent, running && waitsForYou ? t("mobile.waitsForYou") : statusLabel[view.status]].join(" · ")}
  </p>

  {#if view.first > 0}
    <button class="secondary earlier" onclick={() => talk.earlier()} disabled={!online}>{t("mobile.earlier")}</button>
  {/if}

  <ol class="feed" aria-live="polite">
    {#each view.entries as entry, i (view.first + i)}
      {#if entry.type === "task"}
        <li class="mine">
          {entry.text}
          {#if entry.files?.length}<small>{t("attach.entry", { names: entry.files.join(", ") })}</small>{/if}
        </li>
      {:else if entry.type === "text"}
        <li class="text">{entry.text}</li>
      {:else if entry.type === "tool"}
        <li class={["step", entry.failed && "failed"]}>
          <span class="icon" aria-hidden="true">{entry.failed ? "✕" : "✓"}</span>
          <span><strong>{toolLabel(entry.name)}</strong> <span class="muted">{entry.detail}</span></span>
        </li>
      {:else if entry.type === "notice"}
        <li class="muted small">{said(entry.text)}</li>
      {:else if entry.type === "reset"}
        <li class="reset small">{resetText(entry.task)}</li>
      {:else if entry.type === "request"}
        {const request = $derived(entry.event)}
        {#if request.kind === "approval" || request.kind === "question"}
          <li>
            <AgentRequest
              compact
              {request}
              asker={view.session === null ? null : explainer(view.session, request.request_id)}
              answered={entry.answered ?? (running ? null : t("req.obsolete"))}
              onanswer={(a) => onAnswer(view.session!, request.request_id, a)}
            />
          </li>
        {/if}
      {:else}
        <li class={["result", !entry.success && "failed"]}>
          <strong>{entry.success ? t("mobile.done") : t("mobile.failed")}</strong>
          {#if !saidBefore(i)}<span>{entry.success ? entry.summary : said(entry.summary)}</span>{/if}
        </li>
      {/if}
    {/each}
    {#if running && !waitsForYou}
      <li class="step"><span class="icon spin"></span><span class="muted">{t("mobile.working")}</span></li>
    {/if}
  </ol>

  {@render children?.()}

  {#if view.waiting.length > 0}
    <section class="waiting" aria-labelledby="h-waiting">
      <h2 id="h-waiting">{t("mobile.waitingTitle")}</h2>
      <ul>
        {#each view.waiting as item (item.id)}
          <li>
            <span>{item.text}</span>
            {#if canWrite}
              <button
                class="secondary"
                aria-label={t("mobile.withdraw", { text: item.text })}
                onclick={() => talk.withdraw(item.id)}
                disabled={!online || talk.busy}>✕</button
              >
            {/if}
          </li>
        {/each}
      </ul>
      {#if canWrite && view.can_follow && !running}
        <button class="secondary" onclick={() => talk.sendWaiting()} disabled={!online || talk.busy}>
          {t("mobile.sendWaiting")}
        </button>
      {/if}
    </section>
  {/if}

  {#if canWrite && view.can_follow}
    <form class="composer" onsubmit={submit}>
      <textarea
        rows="2"
        maxlength={MAX_MESSAGE}
        bind:value={talk.draft}
        placeholder={t("mobile.reply")}
        aria-label={t("mobile.reply")}
      ></textarea>
      <div>
        <span class="muted small">{running ? t("mobile.replyWaits") : ""}</span>
        <button class="send" type="submit" disabled={!online || talk.busy || !talk.draft.trim()}>{t("mobile.send")}</button>
      </div>
    </form>
  {:else if canWrite}
    <p class="muted small">{t("mobile.cannotFollow")}</p>
  {:else if canWrite === false}
    <p class="muted small">{t("mobile.followOff")}</p>
  {/if}
  <div bind:this={end}></div>
{/if}

<style>
  h1 { font-size: 19px; line-height: 1.35; margin: 0 0 6px; overflow-wrap: anywhere; }
  h2 { font-size: 13px; color: var(--text-muted); margin: 0; }
  .small { font-size: 12.5px; }
  .earlier { display: block; margin: 14px auto 0; min-height: 40px; }
  .feed { list-style: none; padding: 0; margin: 16px 0 0; display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; }
  .mine { justify-self: end; max-width: 85%; padding: 10px 14px; border-radius: 16px 16px 4px 16px; background: var(--primary-bg); color: var(--primary-fg); white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.45; }
  .mine small { display: block; margin-top: 6px; opacity: 0.8; }
  .text { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.5; }
  .step { display: flex; gap: 10px; align-items: baseline; font-size: 14px; }
  .step .muted { overflow-wrap: anywhere; }
  .icon { width: 18px; height: 18px; flex: none; display: grid; place-items: center; border-radius: 50%; box-sizing: border-box; background: var(--ok-bg); color: var(--ok-fg); font-size: 11px; }
  .failed .icon { background: var(--err-bg); color: var(--err-fg); }
  .spin { border: 2px solid var(--border); border-top-color: var(--text); background: transparent; animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
  .reset { padding: 8px 12px; border-radius: 10px; background: var(--accent-soft); }
  .result { display: grid; gap: 4px; padding: 12px 14px; border-radius: 12px; background: var(--ok-bg); color: var(--ok-fg); overflow-wrap: anywhere; white-space: pre-wrap; }
  .result.failed { background: var(--err-bg); color: var(--err-fg); }
  .waiting { display: grid; gap: 8px; margin-top: 18px; padding: 12px 14px; border: 1px dashed var(--border); border-radius: 12px; }
  .waiting ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
  .waiting li { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .waiting li span { overflow-wrap: anywhere; }
  .waiting button { min-height: 40px; min-width: 40px; }
  .composer { position: sticky; bottom: 0; display: grid; gap: 8px; margin-top: 18px; padding: 10px 0 calc(env(safe-area-inset-bottom) + 10px); background: var(--bg); }
  /* Unter 16px zoomt iOS beim Tippen hinein. */
  .composer textarea { font: inherit; font-size: 16px; min-height: 52px; }
  .composer div { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .send { flex: none; min-height: 44px; padding: 0 20px; border: 0; border-radius: 999px; background: var(--primary-bg); color: var(--primary-fg); font: inherit; font-weight: 600; cursor: pointer; }
  .send:disabled { opacity: 0.5; cursor: default; }
</style>
