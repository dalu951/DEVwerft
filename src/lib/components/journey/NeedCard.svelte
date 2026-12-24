<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import { HALTED } from "#lib/damaged";
  import { t, said } from "#lib/i18n/index.svelte";
  import type { Need } from "#lib/journey";

  let {
    need,
    busy,
    onRetry,
    onSkip,
    onContinue,
    onSetup,
  }: {
    need: Need;
    busy: boolean;
    onRetry: (hint: string) => void;
    onSkip: () => void;
    onContinue: () => void;
    /** Fehlt am Handy, dort lässt sich nichts einrichten und nicht diktieren. */
    onSetup?: () => void;
  } = $props();

  let tip = $state("");
  const text = $derived.by(() => {
    if (need.need === "confirm") return "";
    return need.need === "budget" && need.message === HALTED ? said(HALTED) : t(`journey.need.${need.need}`);
  });
</script>

<section class="ui-card need">
  <p class="text">{text}</p>
  {#if need.need === "stuck"}
    <ul>
      {#each need.tasks as task (task.id)}
        <li>
          <strong>{task.title}</strong>
          {#if task.reason}<details><summary>{t("journey.need.why")}</summary><p class="ui-muted">{task.reason}</p></details>{/if}
        </li>
      {/each}
    </ul>
    {#snippet field()}
      <label>
        {t("journey.need.stuckHint")}
        <textarea rows="2" bind:value={tip} placeholder={t("journey.need.stuckPlaceholder")} disabled={busy}></textarea>
      </label>
    {/snippet}
    {#if onSetup}
      <Dictate bind:value={tip} disabled={busy}>{@render field()}</Dictate>
    {:else}
      {@render field()}
    {/if}
    <div class="actions">
      <button class="ui-btn primary" onclick={() => onRetry(tip)} disabled={busy}>{t("journey.need.retry")}</button>
      <button class="ui-btn" onclick={onSkip} disabled={busy}>{t("journey.need.skip")}</button>
    </div>
  {:else}
    {#if need.need === "secrets"}
      <ul>{#each need.files as file (file)}<li><code>{file}</code></li>{/each}</ul>
    {:else if need.need !== "confirm" && need.message && need.message !== HALTED}
      <details><summary>{t("journey.need.why")}</summary><p class="ui-muted">{said(need.message)}</p></details>
    {/if}
    <div class="actions">
      <button class="ui-btn primary" onclick={onContinue} disabled={busy}>
        {t(need.need === "problem" ? "journey.need.retry" : "journey.need.continue")}
      </button>
      {#if need.need === "agent" && onSetup}<button class="ui-btn" onclick={onSetup}>{t("journey.toSetup")}</button>{/if}
    </div>
  {/if}
</section>

<style>
  .need { border-color: var(--warn-fg); display: flex; flex-direction: column; gap: 14px; }
  .text { margin: 0; font-size: 15px; line-height: 1.6; }
  ul { margin: 0; padding-left: 18px; }
  li { padding: 3px 0; }
  details p { white-space: pre-wrap; overflow-wrap: anywhere; margin: 6px 0 0; font-size: 13px; }
  summary { cursor: pointer; color: var(--text-muted); font-size: 13px; }
  label { display: flex; flex-direction: column; gap: 6px; font-weight: 500; }
  .actions { display: flex; gap: 10px; flex-wrap: wrap; }
</style>
