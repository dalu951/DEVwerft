<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { untrack } from "svelte";
  import { open as pick } from "@tauri-apps/plugin-dialog";
  import { t } from "#lib/i18n/index.svelte";
  import { parallelApi, parseLines, type CopyOptions } from "#lib/parallel.svelte";

  // Was jede neue Arbeitskopie startklar macht (ADR-0076).
  let { repo, options, onSaved }: { repo: string; options: CopyOptions; onSaved: () => Promise<void> } = $props();

  const saved = $derived(options.settings);
  const suggestion = $derived(options.suggestion);
  const worthwhile = $derived(Boolean(suggestion.setup || suggestion.carry.length));

  let editing = $state(false);
  let setup = $state("");
  let carry = $state("");
  let place = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  function fill(from: { setup: string; carry: string[]; place?: string | null }) {
    setup = from.setup;
    carry = from.carry.join("\n");
    place = from.place ?? null;
  }

  function edit() {
    fill(untrack(() => saved ?? suggestion));
    error = null;
    editing = true;
  }

  async function store(settings: { setup: string; carry: string[]; place: string | null }) {
    busy = true;
    error = null;
    try {
      await parallelApi.saveSettings(repo, settings);
      await onSaved();
      editing = false;
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function choosePlace() {
    const folder = await pick({ directory: true });
    if (typeof folder === "string") place = folder;
  }

  const summary = $derived.by(() => {
    if (!saved) return t("parallel.copyUnset");
    const parts: string[] = [];
    const commands = parseLines(saved.setup);
    if (commands.length) parts.push(commands.join(", "));
    if (saved.carry.length) parts.push(t("parallel.copyCarries", { files: saved.carry.join(", ") }));
    if (saved.place) parts.push(t("parallel.copyPlace", { folder: saved.place }));
    return parts.join(" · ") || t("parallel.copyNothing");
  });
</script>

<div class="copies">
  {#if !editing}
    <div class="line">
      <div class="text">
        <strong>{t("parallel.copyTitle")}</strong>
        <span class="ui-muted">{summary}</span>
      </div>
      <button class="ui-btn" onclick={edit}>{t("parallel.copyEdit")}</button>
    </div>
    {#if !saved && worthwhile}
      <div class="hint">
        <span>
          {t("parallel.copySuggest")}
          {#each parseLines(suggestion.setup) as command, i (`${i}:${command}`)}<code>{command}</code>{/each}
          {#if suggestion.carry.length}{t("parallel.copySuggestCarry")}
            {#each suggestion.carry as file, i (`${i}:${file}`)}<code>{file}</code>{/each}{/if}
        </span>
        <button class="ui-btn primary" disabled={busy} onclick={() => store({ ...suggestion, place: null })}>
          {t("parallel.copyAccept")}
        </button>
      </div>
    {/if}
  {:else}
    <strong>{t("parallel.copyTitle")}</strong>
    <label class="field">
      <span>{t("parallel.copySetup")}</span>
      <textarea class="ui-input code" rows="2" spellcheck="false" placeholder="npm ci" bind:value={setup}></textarea>
      <small class="ui-muted">{t("parallel.copySetupHint")}</small>
    </label>
    <label class="field">
      <span>{t("parallel.copyCarry")}</span>
      <textarea class="ui-input code" rows="2" spellcheck="false" placeholder=".env" bind:value={carry}></textarea>
      <small class="ui-muted">{t("parallel.copyCarryHint")}</small>
    </label>
    <div class="field">
      <span>{t("parallel.copyWhere")}</span>
      <div class="line">
        <code class="path">{place ?? t("parallel.copyDefaultPlace")}</code>
        {#if place}<button class="ui-btn" onclick={() => (place = null)}>{t("parallel.copyResetPlace")}</button>{/if}
        <button class="ui-btn" onclick={choosePlace}>{t("parallel.copyChoose")}</button>
      </div>
      <small class="ui-muted">{t("parallel.copyWhereHint")}</small>
    </div>
    <div class="buttons">
      <button class="ui-btn" disabled={busy} onclick={() => (editing = false)}>{t("common.cancel")}</button>
      <button class="ui-btn primary" disabled={busy} onclick={() => store({ setup, carry: parseLines(carry), place })}>
        {t("parallel.copySave")}
      </button>
    </div>
  {/if}
  {#if error}<p class="error" role="alert"><Pointed text={error} /></p>{/if}
</div>

<style>
  .copies { display: flex; flex-direction: column; gap: 10px; border-top: 1px solid var(--border); padding-top: 12px; font-size: 13px; }
  .line { display: flex; align-items: center; gap: 8px; }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .text span, .path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .path { flex: 1; min-width: 0; }
  .hint { display: flex; align-items: center; justify-content: space-between; gap: 12px; background: var(--accent-soft); border-radius: 8px; padding: 10px 12px; line-height: 1.7; }
  code { font-size: 12px; }
  .hint code { background: var(--surface); border: 1px solid var(--border); border-radius: 5px; padding: 1px 5px; margin-right: 4px; }
  .field { display: flex; flex-direction: column; gap: 6px; }
  .field small { line-height: 1.5; }
  .code { font-family: ui-monospace, monospace; font-size: 12px; width: 100%; resize: vertical; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; }
  .error { margin: 0; color: var(--err-fg); }
</style>
