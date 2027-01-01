<script lang="ts">
  import { untrack } from "svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  // Sprachmodell fürs Diktieren laden, wählen und löschen (ADR-0074).
  import { t } from "#lib/i18n/index.svelte";
  import {
    megabytes,
    rememberLanguage,
    speechApi,
    speechError,
    spokenLanguage,
    type SpeechModelId,
    type SpeechStatus,
    type SpokenLanguage,
  } from "#lib/speech";

  let status = $state<SpeechStatus | null>(null);
  let error = $state<string | null>(null);
  let ready = $state(false);
  let stopping = $state(false);
  let language = $state<SpokenLanguage>(spokenLanguage());

  const loading = $derived(status?.download?.running ? status.download : null);
  const problem = $derived(error ?? (status?.download?.error ? speechError(status.download.error) : null));
  const sizeOf = (id: SpeechModelId) => status?.models.find((m) => m.id === id)?.size ?? 0;

  async function look() {
    const before = untrack(() => loading !== null);
    status = await speechApi.status();
    if (!status.download?.running) {
      stopping = false;
    }
    if (before && !status.download) {
      ready = status.chosen !== null;
    }
  }

  // Der Download läuft weiter, wenn man den Bereich verlässt.
  $effect(() => {
    let gone = false;
    let timer: ReturnType<typeof setTimeout>;
    async function follow() {
      await look().catch((err) => (error = speechError(err)));
      if (!gone) timer = setTimeout(follow, untrack(() => loading) ? 500 : 3000);
    }
    follow();
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  });

  async function run(action: () => Promise<void>) {
    error = null;
    ready = false;
    stopping = false;
    try {
      await action();
      await look();
    } catch (err) {
      error = speechError(err);
    }
  }

  function stop() {
    stopping = true;
    speechApi.stopInstall().catch((err) => {
      stopping = false;
      error = speechError(err);
    });
  }
</script>

<div class="speech">
  <p class="ui-muted">{t("speech.intro")}</p>

  {#if status && !status.supported}
    <p class="message ui-warn">{t("speech.error.unsupported")}</p>
  {:else if status}
    {#if problem}<p class="message ui-err" role="alert"><Pointed text={problem} /></p>{/if}
    {#if ready}<p class="message ui-ok" role="status">{t("speech.ready")}</p>{/if}

    <fieldset>
      <legend class="sr">{t("speech.model")}</legend>
      {#each status.models as model (model.id)}
        <div class="model" class:selected={status.chosen === model.id}>
          <label>
            <input
              type="radio"
              name="speech-model"
              checked={status.chosen === model.id}
              disabled={!model.installed}
              onchange={() => run(() => speechApi.choose(model.id))}
            />
            <span class="text">
              <span class="line">
                <strong>{t(`speech.model.${model.id}`)}</strong>
                {#if model.id === "small"}<span class="ui-badge ui-ok">{t("speech.recommended")}</span>{/if}
                {#if model.installed}<span class="ui-badge ui-neutral">{t("speech.installed")}</span>{/if}
              </span>
              <span class="small ui-muted">{t(`speech.note.${model.id}`)}</span>
            </span>
          </label>
          {#if model.installed}
            <button type="button" class="link small" disabled={!!loading} onclick={() => run(() => speechApi.remove(model.id))}>{t("speech.remove")}</button>
          {:else if loading?.model !== model.id}
            <button
              type="button"
              class="ui-btn"
              class:primary={model.id === "small" && !status.chosen}
              disabled={!!loading}
              onclick={() => run(() => speechApi.install(model.id))}>{t("speech.download", { size: megabytes(model.size) })}</button
            >
          {/if}
        </div>
      {/each}
    </fieldset>

    {#if loading}
      <div class="progress">
        <progress max={sizeOf(loading.model)} value={loading.done} aria-label={t(`speech.model.${loading.model}`)}></progress>
        <span class="small ui-muted">{t("speech.downloading", { done: megabytes(loading.done), total: megabytes(sizeOf(loading.model)) })}</span>
        <button type="button" class="ui-btn" onclick={stop} disabled={stopping}>{t(stopping ? "speech.stopping" : "speech.stop")}</button>
      </div>
    {/if}

    <label class="line">
      {t("speech.language")}
      <select class="ui-input" bind:value={language} onchange={() => rememberLanguage(language)}>
        <option value="de">{t("speech.language.de")}</option>
        <option value="en">{t("speech.language.en")}</option>
      </select>
    </label>
    <p class="small ui-muted">
      {t("speech.source")}
      <button type="button" class="link" onclick={() => speechApi.openSource()}>{t("speech.sourceLink")}</button>
    </p>
  {:else if error}
    <p class="message ui-err" role="alert"><Pointed text={error} /></p>
  {/if}
</div>

<style>
  .speech { display: grid; gap: 14px; }
  p { margin: 0; max-width: 75ch; line-height: 1.5; }
  .small { font-size: 12.5px; line-height: 1.5; }
  .message { padding: 10px 14px; border-radius: 8px; }
  fieldset { border: 0; margin: 0; padding: 0; display: grid; gap: 8px; min-width: 0; }
  .model { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 8px 16px; border: 1px solid var(--border); border-radius: 10px; padding: 12px 14px; }
  .model.selected { border-color: var(--text); box-shadow: 0 0 0 1px var(--text); }
  .model label { display: grid; grid-template-columns: auto 1fr; gap: 10px; align-items: start; flex: 1 1 260px; }
  .model input { margin: 4px 0 0; }
  .text { display: grid; gap: 4px; }
  .line { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 12px; }
  .progress { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 14px; }
  progress { flex: 1 1 180px; height: 8px; accent-color: var(--primary-bg); }
  .link { font: inherit; background: none; border: 0; padding: 0; color: inherit; text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
  .link.small { font-size: 12.5px; }
  .link:disabled { opacity: 0.6; cursor: default; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
</style>
