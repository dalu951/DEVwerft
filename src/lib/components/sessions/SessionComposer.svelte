<script lang="ts">
  import Attachments from "#lib/components/Attachments.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import type { AttachmentDraft } from "#lib/attachments.svelte";
  import type { HarnessKind } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";

  // Eingabebereich mit Anhängen, Diktat, Kurzfassungs-Hinweis und Steuerungs-Schaltflächen.
  let {
    attached,
    harness,
    task = $bindable(""),
    hasEntries,
    hasSessionId,
    canHandOver,
    running,
    starting,
    listening,
    canStart,
    canQueue,
    briefFrom,
    branched,
    agentLabel,
    isMac,
    onStart,
    onEnqueue,
    onStop,
    onHandOver,
  }: {
    attached: AttachmentDraft;
    harness: HarnessKind | null;
    task: string;
    hasEntries: boolean;
    hasSessionId: boolean;
    canHandOver: boolean;
    running: boolean;
    starting: boolean;
    listening: boolean;
    canStart: boolean;
    canQueue: boolean;
    briefFrom: HarnessKind | null;
    branched: boolean;
    agentLabel: (kind: HarnessKind) => string;
    isMac: boolean;
    onStart: (followUp: boolean) => void;
    onEnqueue: (now: boolean) => void;
    onStop: () => void;
    onHandOver: () => void;
  } = $props();

  let input = $state<HTMLTextAreaElement | null>(null);

  /** Setzt den Fokus ans Ende des Textfelds (z. B. nach dem Abzweigen). */
  export function focusEnd(length: number) {
    input?.focus();
    input?.setSelectionRange(length, length);
    input?.scrollTo({ top: input.scrollHeight });
  }
</script>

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
          : hasEntries
            ? t("sessions.followUp")
            : t("sessions.prompt")}
        bind:value={task}
        onkeydown={(e) => {
          if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey)) return;
          if (running) onEnqueue(false);
          else if (canStart) onStart(hasEntries);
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
      <button class="ui-btn danger" onclick={onStop}>{t("sessions.stop")}</button>
      {#if listening}
        <button class="ui-btn" disabled={!canQueue || attached.files.length > 0} onclick={() => onEnqueue(true)}>
          {t("queue.say")}
        </button>
      {/if}
      <button class="ui-btn primary" disabled={!canQueue} onclick={() => onEnqueue(false)}>
        {t("queue.add")}
      </button>
    {:else}
      {#if canHandOver}
        <button class="ui-btn" onclick={onHandOver}>{t("archive.handoff")}</button>
      {/if}
      <button class="ui-btn primary" disabled={!canStart} onclick={() => onStart(hasEntries && hasSessionId)}>
        {starting ? t("sessions.starting") : hasEntries ? t("sessions.continue") : t("sessions.start")}
      </button>
    {/if}
  </div>
</section>

<style>
  p { margin: 0; }
  .composer { margin-top: 16px; display: flex; flex-direction: column; gap: 8px; }
  .brief { margin-top: 16px; background: var(--accent-soft); border-radius: 10px; padding: 12px 16px; line-height: 1.55; }
  .composer textarea { width: 100%; resize: vertical; min-height: 72px; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; }
  .hint { font-size: 12px; }
</style>
