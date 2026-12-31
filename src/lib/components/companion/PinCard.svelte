<script lang="ts">
  import { untrack } from "svelte";
  import type { RemoteBoard, RemotePin } from "#lib/afarPins.svelte";
  import { t, type MessageKey } from "#lib/i18n/index.svelte";
  import { over, rests, shown, status, tone } from "#lib/lead";
  import { MAX_MESSAGE } from "#lib/talk.svelte";

  // Ein Pin am Handy (ADR-0144). Texte des Agenten erscheinen nur als Text.
  let {
    pin,
    board,
    busy,
    canSteer,
    onNote,
    onStop,
    onGoOn,
  }: {
    pin: RemotePin;
    board: RemoteBoard;
    busy: boolean;
    /** Am Rechner freigegeben. */
    canSteer: boolean;
    onNote: (text: string) => Promise<boolean>;
    onStop: () => void;
    onGoOn: () => void;
  } = $props();

  let note = $state("");
  // Beim ersten Blick offen, wenn er etwas braucht. Danach entscheidet der Mensch.
  let open = $state(untrack(() => pin.asks));

  const label = (key: MessageKey) => t("lead.actionFor", { action: t(key), title: pin.title });
  const working = $derived(pin.state === "running" || pin.state === "waiting");
  const goOn: MessageKey = $derived(rests(pin) ? "mobile.resumeNow" : pin.state === "stuck" ? "lead.retry" : "lead.goOn");

  async function send(event: SubmitEvent) {
    event.preventDefault();
    const text = note.trim();
    if (text && (await onNote(text)) && note.trim() === text) note = "";
  }
</script>

<article class="ui-card" aria-label={pin.title}>
  <div class="head">
    <span class="ui-badge {tone(shown(pin))}">{t(`lead.state.${shown(pin)}`)}</span>
    <strong><span class="muted">#{pin.id}</span> {pin.title}</strong>
  </div>
  <p class="small muted">{status(pin, board)}</p>
  {#if pin.state === "ready"}<p class="small">{t("mobile.pinReady")}</p>{/if}
  {#if pin.report}
    <details bind:open>
      <summary>{t("lead.report")}</summary>
      <div class="report">{pin.report}</div>
    </details>
  {/if}
  {#if canSteer && !over(pin)}
    <form onsubmit={send}>
      <!-- Unter 16px zoomt iOS beim Tippen hinein. -->
      <textarea rows="2" maxlength={MAX_MESSAGE} bind:value={note} aria-label={label("lead.note")} placeholder={t("lead.note")}></textarea>
      <button class="ui-btn" class:primary={pin.asks} disabled={busy || !note.trim()} aria-label={label("lead.noteSend")}>{t("lead.noteSend")}</button>
    </form>
    {#if pin.unread}<p class="small muted">{t("lead.unread", { count: pin.unread })}</p>{/if}
    <div class="actions">
      {#if working}
        <button class="ui-btn" onclick={onStop} disabled={busy} aria-label={label("lead.stop")}>{t("lead.stop")}</button>
      {:else if pin.state !== "ready"}
        <button class="ui-btn" onclick={onGoOn} disabled={busy} aria-label={label(goOn)}>{t(goOn)}</button>
        {#if rests(pin)}<button class="ui-btn" onclick={onStop} disabled={busy} aria-label={label("resume.cancel")}>{t("resume.cancel")}</button>{/if}
      {/if}
    </div>
  {/if}
</article>

<style>
  article { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; }
  .head { display: flex; gap: 8px; align-items: baseline; }
  .head strong { overflow-wrap: anywhere; font-size: 14.5px; line-height: 1.4; }
  .head .ui-badge { flex: none; }
  p { margin: 0; line-height: 1.5; overflow-wrap: anywhere; }
  p:empty, .actions:empty { display: none; }
  .small { font-size: 12.5px; }
  summary { min-height: 36px; display: flex; align-items: center; font-size: 13px; font-weight: 500; cursor: pointer; }
  .report { white-space: pre-wrap; overflow-wrap: anywhere; font-size: 14px; line-height: 1.5; }
  form { display: grid; gap: 8px; }
  textarea { width: 100%; box-sizing: border-box; font: inherit; font-size: 16px; }
  .ui-btn { min-height: 44px; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
</style>
