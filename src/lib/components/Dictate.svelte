<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Umschließt ein Auftragsfeld und ergänzt einen Mikrofonknopf (ADR-0074). Der
  // Text landet an der Schreibmarke und wird nie von selbst abgeschickt.
  import { onDestroy, tick, type Snippet } from "svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import SpeechSetup from "#lib/components/SpeechSetup.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import {
    clock,
    insertAt,
    meter,
    rememberLanguage,
    speechApi,
    speechError,
    spokenLanguage,
    type SpokenLanguage,
  } from "#lib/speech";

  let {
    value = $bindable(),
    disabled = false,
    children,
  }: {
    /** Der Text des Feldes. */
    value: string;
    disabled?: boolean;
    children: Snippet;
  } = $props();

  type Stage = "idle" | "opening" | "recording" | "converting";
  let stage = $state<Stage>("idle");
  let seconds = $state(0);
  let level = $state(0);
  let percent = $state(0);
  let error = $state<string | null>(null);
  let inserted = $state(false);
  let setup = $state(false);
  let language = $state<SpokenLanguage>(spokenLanguage());

  let box: HTMLElement;
  let id: number | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gone = false;

  const field = () => box.querySelector("textarea");

  async function start() {
    error = null;
    inserted = false;
    stage = "opening";
    seconds = level = percent = 0;
    language = spokenLanguage();
    try {
      const opened = await speechApi.start();
      if (gone) return void speechApi.cancel(opened);
      id = opened;
      stage = "recording";
      follow(opened);
    } catch (err) {
      stage = "idle";
      if (String(err).includes("[no_model]")) setup = true;
      else error = speechError(err);
    }
  }

  async function follow(mine: number) {
    try {
      const now = await speechApi.progress(mine);
      if (gone || id !== mine) return;
      if (now.percent === null) {
        seconds = now.seconds;
        level = now.level;
        if (now.ended && stage === "recording") void finish();
      } else {
        percent = now.percent;
      }
    } catch (err) {
      // Beim Umwandeln meldet sich `finish` selbst.
      if (id === mine && stage === "recording") {
        reset();
        error = speechError(err);
      }
      if (stage !== "converting") return;
    }
    if (!gone && id === mine) timer = setTimeout(() => follow(mine), stage === "converting" ? 300 : 100);
  }

  async function finish() {
    const mine = id;
    if (mine === null || stage !== "recording") return;
    stage = "converting";
    try {
      const spoken = await speechApi.finish(mine, language);
      if (gone || id !== mine) return;
      const area = field();
      const next = insertAt(value, spoken, area?.selectionStart ?? value.length);
      value = next.value;
      inserted = true;
      reset();
      await tick();
      area?.focus();
      area?.setSelectionRange(next.caret, next.caret);
    } catch (err) {
      if (gone || id !== mine) return;
      reset();
      error = speechError(err);
    }
  }

  function cancel() {
    if (id !== null) speechApi.cancel(id).catch(() => {});
    reset();
  }

  function reset() {
    clearTimeout(timer);
    id = null;
    stage = "idle";
  }

  onDestroy(() => {
    gone = true;
    cancel();
  });
</script>

<div class="dictate" bind:this={box} oninput={() => (inserted = false)}>
  {@render children()}

  <div class="bar">
    {#if stage === "idle" || stage === "opening"}
      <button type="button" class="ui-btn" onclick={start} disabled={disabled || stage === "opening"}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 15a3 3 0 0 0 3-3V6a3 3 0 0 0-6 0v6a3 3 0 0 0 3 3Zm-6-3a6 6 0 0 0 12 0M12 18v3" /></svg>
        {t(stage === "opening" ? "speech.opening" : "speech.start")}
      </button>
    {:else if stage === "recording"}
      <span class="live"><span class="dot" aria-hidden="true"></span>{t("speech.recording")} <span class="time">{clock(seconds)}</span></span>
      <span class="meter" role="meter" aria-label={t("speech.level")} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(meter(level) * 100)}>
        <span style="width: {meter(level) * 100}%"></span>
      </span>
      <select class="ui-input" aria-label={t("speech.language")} bind:value={language} onchange={() => rememberLanguage(language)}>
        <option value="de">{t("speech.language.de")}</option>
        <option value="en">{t("speech.language.en")}</option>
      </select>
      <button type="button" class="ui-btn primary" onclick={finish}>{t("speech.finish")}</button>
      <button type="button" class="ui-btn" onclick={cancel}>{t("speech.discard")}</button>
    {:else}
      <span class="ui-muted">{percent > 0 ? t("speech.convertingPercent", { percent }) : t("speech.converting")}</span>
      <button type="button" class="ui-btn" onclick={cancel}>{t("speech.cancel")}</button>
    {/if}
    <span aria-live="polite">
      {#if inserted}<span class="ui-muted">{t("speech.inserted")}</span>{/if}
      {#if error}<span class="problem" role="alert"><Pointed text={error} /></span>{/if}
    </span>
  </div>
</div>

<Dialog open={setup} label={t("speech.title")} onClose={() => (setup = false)} wide>
  <h2>{t("speech.title")}</h2>
  <SpeechSetup />
  <div class="close"><button type="button" class="ui-btn" onclick={() => (setup = false)}>{t("speech.close")}</button></div>
</Dialog>

<style>
  .dictate { align-self: stretch; display: flex; flex-direction: column; gap: 8px; min-width: 0; flex: 1; }
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; min-height: 30px; font-size: 12px; font-weight: 400; }
  .bar .ui-btn { font-size: 12px; padding: 4px 10px; display: inline-flex; align-items: center; gap: 6px; }
  .bar select { font-size: 12px; padding: 4px 8px; }
  svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; }
  .live { display: inline-flex; align-items: center; gap: 6px; color: var(--err-fg); font-weight: 500; }
  .time { font-variant-numeric: tabular-nums; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: currentColor; animation: pulse 1.4s ease-in-out infinite; }
  .meter { width: 90px; height: 6px; border-radius: 3px; background: var(--neutral-bg); overflow: hidden; }
  .meter span { display: block; height: 100%; background: var(--ok-fg); }
  .problem { color: var(--err-fg); line-height: 1.5; }
  h2 { margin: 0 0 10px; font-size: 17px; }
  .close { display: flex; justify-content: flex-end; margin-top: 16px; }
  @keyframes pulse { 50% { opacity: 0.35; } }
  @media (prefers-reduced-motion: reduce) { .dot { animation: none; } }
</style>
