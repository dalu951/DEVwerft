<script lang="ts">
  // Holt etwas Angefangenes als eigene Kopie und zeigt, was es ist (ADR-0127).
  import { open } from "@tauri-apps/plugin-dialog";
  import FoundCard from "#lib/components/journey/FoundCard.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { nameProblem } from "#lib/project";
  import { nameFrom, takeoverApi, type Brought, type From } from "#lib/takeover";

  let {
    parent,
    disabled,
    brought = $bindable(),
    name = $bindable(),
  }: {
    parent: string;
    disabled: boolean;
    brought: Brought | null;
    /** So heißt die Kopie. */
    name: string;
  } = $props();

  const SOURCES: From[] = ["zip", "folder", "git"];
  let from = $state<From>("zip");
  let where = $state("");
  let typed = $state<string | null>(null);
  let fetching = $state(false);
  let error = $state<string | null>(null);

  const wanted = $derived(typed ?? nameFrom(where));
  const problem = $derived(where.trim() ? nameProblem(wanted) : null);
  const ready = $derived(!disabled && !fetching && where.trim() !== "" && wanted.trim() !== "" && !problem && parent.trim() !== "");

  async function pick() {
    const chosen = await open(from === "folder" ? { directory: true } : { filters: [{ name: "ZIP", extensions: ["zip"] }] });
    if (typeof chosen === "string") where = chosen;
  }

  async function fetch() {
    if (!ready) return;
    fetching = true;
    error = null;
    try {
      const label = wanted.trim();
      brought = await takeoverApi.bring(from, where.trim(), parent, label);
      name = label;
    } catch (err) {
      error = String(err);
    } finally {
      fetching = false;
    }
  }

  function other() {
    brought = null;
    where = "";
    typed = null;
  }

  // Die Eingabetaste holt, statt das Formular darum herum abzuschicken.
  function enter(event: KeyboardEvent) {
    if (event.key !== "Enter") return;
    event.preventDefault();
    fetch();
  }
</script>

{#if brought}
  <FoundCard found={brought.found} />
  <p class="ui-muted copy" role="status">
    {t("takeover.copy", { path: brought.path })}
    <button type="button" class="ui-btn" onclick={other} {disabled}>{t("takeover.other")}</button>
  </p>
{:else}
  <p class="ui-muted">{t("takeover.intro")}</p>
  <fieldset disabled={disabled || fetching}>
    <legend>{t("takeover.source")}</legend>
    {#each SOURCES as source (source)}
      <label><input type="radio" name="takeover-source" bind:group={from} value={source} onchange={() => (where = "")} /> {t(`takeover.source.${source}`)}</label>
    {/each}
  </fieldset>
  <div class="field">
    <label for="takeover-where">{t(from === "git" ? "takeover.url" : "takeover.path")}</label>
    <input id="takeover-where" type="text" bind:value={where} onkeydown={enter} disabled={disabled || fetching} />
    {#if from !== "git"}<button type="button" class="ui-btn" onclick={pick} disabled={disabled || fetching}>{t("takeover.pick")}</button>{/if}
  </div>
  {#if from !== "folder"}<p class="ui-muted hint"><Pointed text={t(from === "git" ? "takeover.gitHint" : "takeover.zipHint")} /></p>{/if}
  <label class="field">
    <span>{t("journey.new.name")}</span>
    <input type="text" value={wanted} oninput={(e) => (typed = e.currentTarget.value)} onkeydown={enter} disabled={disabled || fetching} />
  </label>
  {#if problem}<p class="problem" role="alert"><Pointed text={problem} /></p>{/if}
  {#if error}<p class="notice error" role="alert"><Pointed text={error} /></p>{/if}
  <div><button type="button" class="ui-btn primary" onclick={fetch} disabled={!ready}>{t(fetching ? "takeover.fetching" : "takeover.fetch")}</button></div>
{/if}

<style>
  p { margin: 0; line-height: 1.6; }
  .copy { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; font-size: 13px; overflow-wrap: anywhere; }
  .hint { font-size: 13px; }
  .problem { color: var(--err-fg); }
  fieldset { border: 0; padding: 0; margin: 0; display: flex; flex-wrap: wrap; gap: 8px 20px; }
  legend { font-weight: 500; margin-bottom: 8px; padding: 0; }
  .field { display: flex; align-items: center; gap: 10px; }
  .field > :first-child { min-width: 120px; font-weight: 500; }
  .field input { flex: 1; min-width: 0; }
</style>
