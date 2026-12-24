<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import StartCard from "#lib/components/StartCard.svelte";
  import RaiseBudget from "#lib/components/journey/RaiseBudget.svelte";
  import { HALTED } from "#lib/damaged";
  import { openInEditor } from "#lib/files.svelte";
  import type { HarnessKind } from "#lib/harness";
  import { t, said } from "#lib/i18n/index.svelte";
  import type { Need } from "#lib/journey";
  import { agentName } from "#lib/logins";
  import { guided } from "#lib/toolbox";

  let {
    need,
    busy,
    path,
    harness,
    onRetry,
    onSkip,
    onContinue,
    onSetup,
    onModels,
    onKeep,
  }: {
    need: Need;
    busy: boolean;
    /** Projektordner. Fehlt am Handy wie alles, was sich nur am Rechner lösen lässt. */
    path?: string;
    harness?: HarnessKind;
    onRetry: (hint: string) => void;
    onSkip: () => void;
    onContinue: () => void;
    /** Fehlt am Handy, dort lässt sich nichts einrichten und nicht diktieren. */
    onSetup?: () => void;
    onModels?: () => void;
    /** Zugangsdaten nie sichern und weitermachen. */
    onKeep?: () => void;
  } = $props();

  let tip = $state("");
  /** Der Agent ist wieder da. */
  let ready = $state<boolean | null>(null);
  const halted = $derived(need.need === "budget" && need.message === HALTED);
  const text = $derived.by(() => {
    if (need.need === "confirm") return "";
    if (halted) return said(HALTED);
    return t(need.need === "budget" && !path ? "journey.need.budgetAfar" : `journey.need.${need.need}`);
  });
  /** Hier löst ein anderer Knopf das Problem, „Weitermachen“ kommt erst danach. */
  const solvable = $derived(!!path && ((need.need === "agent" && !ready) || need.need === "secrets" || (need.need === "budget" && !halted)));
</script>

<section class="ui-card need">
  <p class="text"><Pointed {text} /></p>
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
      <ul>
        {#each need.files as file (file)}
          <li>
            <code>{file}</code>
            {#if path}<button class="ui-btn" onclick={() => openInEditor(path, file)} aria-label={t("journey.need.openFile", { file })}>{t("common.open")}</button>{/if}
          </li>
        {/each}
      </ul>
      {#if onKeep}<p class="ui-muted">{t("journey.need.keepHint")}</p>{/if}
    {:else if need.need !== "confirm" && need.message && !halted && !(need.need === "budget" && path)}
      <!-- Bei einem Problem steht oft genau hier, was hilft. Sonst löst es ein Knopf. -->
      <details open={need.need === "problem"}><summary>{t("journey.need.why")}</summary><p class="ui-muted"><Pointed text={said(need.message)} /></p></details>
    {/if}
    {#if path && need.need === "budget" && !halted}
      <RaiseBudget project={path} {busy} onRaised={onContinue} />
    {/if}
    {#if path && need.need === "agent" && harness}
      {#if guided(harness)}
        <StartCard bind:ready building only preferred={harness} onModels={() => onModels?.()} />
      {:else}
        <p><Pointed text={t("journey.need.agentOther", { agent: agentName(harness) })} /></p>
      {/if}
    {/if}
    <div class="actions">
      {#if need.need === "secrets" && onKeep}<button class="ui-btn primary" onclick={onKeep} disabled={busy}>{t("journey.need.keep")}</button>{/if}
      <button class="ui-btn" class:primary={!solvable} onclick={onContinue} disabled={busy}>
        {t(need.need === "problem" ? "journey.need.retry" : need.need === "trust" && path ? "journey.need.look" : "journey.need.continue")}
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
  li code { margin-right: 8px; overflow-wrap: anywhere; }
  p { margin: 0; line-height: 1.5; }
  details p { white-space: pre-wrap; overflow-wrap: anywhere; margin: 6px 0 0; font-size: 13px; }
  summary { cursor: pointer; color: var(--text-muted); font-size: 13px; }
  label { display: flex; flex-direction: column; gap: 6px; font-weight: 500; }
  .actions { display: flex; gap: 10px; flex-wrap: wrap; }
</style>
