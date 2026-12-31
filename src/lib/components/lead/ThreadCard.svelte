<script lang="ts">
  // Ein Thread der Projektleitung (ADR-0110). Texte des Agenten erscheinen nur als Text.
  import CheckList from "#lib/components/CheckList.svelte";
  import { formatCost } from "#lib/history";
  import { t, type MessageKey } from "#lib/i18n/index.svelte";
  import { over, rests, shown, status, tone, type Board, type Thread } from "#lib/lead";

  let {
    thread,
    board,
    open = false,
    busy,
    stopping,
    onStop,
    onGoOn,
    onSecure,
    onLook,
    onDrop,
    onNote,
  }: {
    thread: Thread;
    board: Board;
    open?: boolean;
    busy: boolean;
    stopping: boolean;
    onStop: () => void;
    onGoOn: () => void;
    onSecure: () => void;
    onLook: () => void;
    onDrop: () => void;
    onNote: (text: string) => Promise<boolean>;
  } = $props();

  let note = $state("");
  const label = (key: MessageKey) => t("lead.actionFor", { action: t(key), title: thread.title });
  const working = $derived(thread.state === "running" || thread.state === "waiting");
  const goOn: MessageKey = $derived(thread.state === "ready" ? "lead.takeOver" : thread.state === "stuck" ? "lead.retry" : "lead.goOn");

  async function send(event: SubmitEvent) {
    event.preventDefault();
    if (note.trim() && (await onNote(note))) note = "";
  }
</script>

<article class="thread" id="thread-{thread.id}" aria-label={thread.title} tabindex="-1">
  {#if working}
    <button class="secondary stop" onclick={onStop} disabled={stopping} aria-label={label("lead.stop")}>{t(stopping ? "lead.stopping" : "lead.stop")}</button>
  {/if}
  <details {open}>
    <summary>
      <span class="ui-badge {tone(shown(thread))}">{t(`lead.state.${shown(thread)}`)}</span>
      <span class="title"><span class="muted">#{thread.id}</span> {thread.title}</span>
      {#if thread.cost_usd}<span class="muted cost">{formatCost(thread.cost_usd)}</span>{/if}
      <span class="status muted">{status(thread, board)}</span>
    </summary>
    <div class="body">
      <h4>{t("lead.task")}</h4>
      <div class="text">{thread.task}</div>
      <h4>{t("lead.area")}</h4>
      {#if thread.area.length}
        <ul class="names">{#each thread.area as path (path)}<li>{path}</li>{/each}</ul>
      {:else}<p class="muted">{t("lead.wholeProject")}</p>{/if}
      {#if thread.files.length}
        <h4>{t("lead.changed", { count: thread.files.length })}</h4>
        <ul class="names">{#each thread.files as file (file)}<li>{file}</li>{/each}</ul>
      {/if}
      {#if thread.report}
        <h4>{t("lead.report")}</h4>
        <div class="text">{thread.report}</div>
      {/if}
      {#if thread.checks.length}
        <h4>{t("lead.checks")}</h4>
        <CheckList checks={thread.checks} />
      {/if}
      {#if !over(thread)}
        <form onsubmit={send}>
          <input class="ui-input" type="text" bind:value={note} aria-label={label("lead.note")} placeholder={t("lead.note")} />
          <button class="secondary" disabled={busy || !note.trim()}>{t("lead.noteSend")}</button>
        </form>
        {#if thread.notes.length}<p class="muted">{t("lead.unread", { count: thread.notes.length })}</p>{/if}
      {/if}
    </div>
  </details>
  {#if thread.unsaved.length}<p class="unsaved">{t("lead.secureText", { files: thread.unsaved.join(", ") })}</p>{/if}
  {#if !over(thread) && !working}
    <div class="actions">
      {#if thread.unsaved.length}
        <button class="primary" onclick={onSecure} disabled={busy} aria-label={label("lead.secure")}>{t("lead.secure")}</button>
      {:else}
        <button class="primary" onclick={onGoOn} disabled={busy} aria-label={label(goOn)}>{t(goOn)}</button>
      {/if}
      {#if rests(thread)}<button class="secondary" onclick={onStop} disabled={busy} aria-label={label("resume.cancel")}>{t("resume.cancel")}</button>{/if}
      {#if thread.place}<button class="secondary" onclick={onLook} aria-label={label("lead.look")}>{t("lead.look")}</button>{/if}
      <button class="secondary" onclick={onDrop} disabled={busy} aria-label={label("lead.drop")}>{t("lead.drop")}</button>
    </div>
  {/if}
</article>

<style>
  .thread { border: 1px solid var(--border); border-radius: 10px; background: var(--surface); padding: 9px 12px; }
  .stop { float: right; margin-left: 10px; padding: 3px 10px; font-size: 13px; }
  .thread:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  summary { cursor: pointer; display: flex; flex-wrap: wrap; gap: 4px 8px; align-items: center; list-style: none; }
  .title { flex: 1; min-width: 160px; font-weight: 500; overflow-wrap: anywhere; }
  .cost { font-size: 12px; }
  .status { flex-basis: 100%; font-size: 13px; line-height: 1.45; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden; }
  .status:empty { display: none; }
  details[open] .status { display: block; }
  .body { display: grid; gap: 6px; margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--border-subtle); }
  h4 { margin: 6px 0 0; font-size: 12px; color: var(--text-muted); }
  p { margin: 0; }
  .text { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.5; max-height: 320px; overflow: auto; }
  .names { margin: 0; padding-left: 18px; font-family: ui-monospace, monospace; font-size: 12.5px; max-height: 160px; overflow: auto; }
  form { display: flex; gap: 8px; margin-top: 8px; }
  form input { flex: 1; min-width: 0; }
  .unsaved { margin-top: 8px; font-size: 13px; overflow-wrap: anywhere; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 10px; }
</style>
