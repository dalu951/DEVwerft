<script lang="ts">
  // Was DEVwerft belegt und was davon weg kann (ADR-0148).
  import { onMount } from "svelte";
  import { formatBytes } from "#lib/backup";
  import Dialog from "#lib/components/Dialog.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { relativeTime } from "#lib/git";
  import { t } from "#lib/i18n/index.svelte";
  import { freeable, spaceApi, totalOf, type Freeable, type SpaceOverview } from "#lib/space";

  let view = $state<SpaceOverview | null>(null);
  let measuring = $state(false);
  let freeing = $state<Freeable | null>(null);
  let asked = $state<Exclude<Freeable, "copies"> | null>(null);
  let error = $state<string | null>(null);
  let done = $state(false);

  const used = $derived(totalOf(view?.areas ?? []));

  async function measure() {
    measuring = true;
    try {
      view = await spaceApi.overview();
    } catch (err) {
      error = String(err);
    } finally {
      measuring = false;
    }
  }

  onMount(() => {
    void measure();
    const listening = spaceApi.onChanged(() => void measure());
    return () => void listening.then((stop) => stop()).catch(() => {});
  });

  async function free(kind: Freeable) {
    asked = null;
    freeing = kind;
    error = null;
    done = false;
    try {
      await spaceApi.free(kind);
      done = true;
    } catch (err) {
      error = String(err);
    }
    await measure();
    freeing = null;
  }

  async function setAuto(enabled: boolean) {
    error = null;
    try {
      await spaceApi.auto(enabled);
      if (view) view.auto = enabled;
    } catch (err) {
      error = String(err);
      await measure();
    }
  }
</script>

<div class="top">
  <h2 id="space-title">{t("space.title")}</h2>
  <button class="ui-btn" disabled={measuring || freeing !== null} onclick={measure}>{t(measuring ? "space.measuring" : "space.again")}</button>
</div>
<section class="ui-card" aria-labelledby="space-title" aria-busy={measuring}>
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if done}<div class="notice ok" role="status">{t("space.freed")}</div>{/if}
  {#if view}
    <p class="first">
      <strong>{view.room ? t("space.total", { used: formatBytes(used), free: formatBytes(view.room.free) }) : t("space.totalOnly", { used: formatBytes(used) })}</strong>
      {#if view.room?.tight}<span class="warn">{t("space.tight")}</span>{/if}
      <span class="ui-muted small">{t("space.intro")}</span>
    </p>
    <ul>
      {#each view.areas as area (area.kind)}
        {@const kind = freeable(area)}
        <li>
          <span class="grow">
            <span><strong>{t(`space.kind.${area.kind}`)}</strong> · {formatBytes(area.bytes)}</span>
            <span class="ui-muted small"><Pointed text={t(`space.about.${area.kind}`)} /></span>
            {#if area.parts.length > 1}
              <details class="small">
                <summary>{t("space.projects")}</summary>
                {#each area.parts as part (part.project)}<span class="part">{t("space.part", { name: part.name, size: formatBytes(part.bytes) })}</span>{/each}
              </details>
            {/if}
          </span>
          {#if kind}
            <button
              class="ui-btn"
              disabled={freeing !== null || measuring}
              aria-label="{t(`space.kind.${kind}`)}: {t('space.free', { size: formatBytes(area.spare) })}"
              onclick={() => (kind === "copies" ? free(kind) : (asked = kind))}
            >
              {freeing === kind ? t("space.freeing") : t(kind === "copies" ? "space.free" : "space.freeAsk", { size: formatBytes(area.spare) })}
            </button>
          {/if}
        </li>
      {/each}
    </ul>
    <label>
      <input type="checkbox" checked={view.auto} aria-describedby="space-auto" onchange={(e) => setAuto(e.currentTarget.checked)} />
      <span>
        <span>{t("space.auto")}</span>
        <span class="ui-muted small" id="space-auto">{t("space.autoText")}</span>
        {#if view.last}<span class="ui-muted small">{t("space.last", { when: relativeTime(view.last.at), freed: formatBytes(view.last.freed) })}</span>{/if}
      </span>
    </label>
  {:else if measuring}
    <p class="ui-muted first">{t("space.measuring")}</p>
  {/if}
</section>

<Dialog open={asked !== null} label={asked ? t(`space.ask.${asked}`) : ""} onClose={() => (asked = null)}>
  {#if asked}
    {@const kind = asked}
    <h2 class="first">{t(`space.ask.${kind}`)}</h2>
    <p>{t(`space.askText.${kind}`)}</p>
    <div class="buttons">
      <button class="ui-btn" onclick={() => (asked = null)}>{t("common.cancel")}</button>
      <button class="ui-btn primary" onclick={() => free(kind)}>{t("space.confirm")}</button>
    </div>
  {/if}
</Dialog>

<style>
  .top { display: flex; align-items: baseline; justify-content: space-between; gap: 10px; }
  .first { margin-top: 0; }
  p > span, label > span > span { display: block; }
  .small { font-size: 12px; line-height: 1.5; }
  .warn { color: var(--warn-fg); }
  ul { list-style: none; margin: 0 0 14px; padding: 0; }
  li { display: flex; align-items: center; gap: 12px; padding: 10px 0; border-top: 1px solid var(--border); }
  .grow { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  summary { cursor: pointer; }
  .part { display: block; overflow-wrap: anywhere; }
  label { display: flex; align-items: flex-start; gap: 10px; cursor: pointer; padding-top: 14px; border-top: 1px solid var(--border); }
  label input { margin-top: 3px; }
  .buttons { display: flex; justify-content: flex-end; gap: 10px; margin-top: 18px; }
</style>
