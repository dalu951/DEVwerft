<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import StartCard from "#lib/components/StartCard.svelte";
  import RaiseBudget from "#lib/components/journey/RaiseBudget.svelte";
  import TonightForm from "#lib/components/journey/TonightForm.svelte";
  import { HALTED } from "#lib/damaged";
  import { openInEditor } from "#lib/files.svelte";
  import type { HarnessKind } from "#lib/harness";
  import type { TimeOfDay } from "#lib/journeyHours";
  import { t, said } from "#lib/i18n/index.svelte";
  import { chosenWays, type Need } from "#lib/journey";
  import { agentName } from "#lib/logins";
  import { guided } from "#lib/toolbox";

  let {
    need,
    busy,
    path,
    harness,
    others = [],
    onRetry,
    onSkip,
    onContinue,
    onSetup,
    onModels,
    onKeep,
    onTonight,
  }: {
    need: Need;
    busy: boolean;
    /** Projektordner. Fehlt am Handy wie alles, was sich nur am Rechner lösen lässt. */
    path?: string;
    harness?: HarnessKind;
    /** Andere Agenten, die übernehmen könnten. Am Handy leer. */
    others?: HarnessKind[];
    /** Mit den gewählten Vorschlägen, dem Tipp für alles Übrige und vielleicht einem anderen Agenten. */
    onRetry: (hint: string, ways: Record<string, number>, by: HarnessKind | null) => void;
    onSkip: () => void;
    onContinue: () => void;
    /** Fehlt am Handy, dort lässt sich nichts einrichten und nicht diktieren. */
    onSetup?: () => void;
    onModels?: () => void;
    /** Zugangsdaten nie sichern und weitermachen. */
    onKeep?: () => void;
    /** Auf eine andere Zeit verschieben. */
    onTonight?: (at: TimeOfDay) => void;
  } = $props();

  let tip = $state("");
  let night = $state(false);
  /** Je Schritt der gewählte Vorschlag, `OWN` für den eigenen Tipp. Anfangs der erste. */
  let picked = $state<Record<string, number>>({});
  const OWN = -1;
  const uid = $props.id();
  const ways = $derived(need.need === "stuck" ? chosenWays(need.tasks, picked) : {});
  const asksTip = $derived(need.need === "stuck" && need.tasks.some((task) => !(task.id in ways)));
  /** Der Agent ist wieder da. */
  let ready = $state<boolean | null>(null);
  const halted = $derived(need.need === "budget" && need.message === HALTED);
  const text = $derived.by(() => {
    if (need.need === "confirm") return "";
    if (halted) return said(HALTED);
    if (need.need === "keys") return t("journey.need.keys", { services: need.services.join(", ") });
    return t(need.need === "budget" && !path ? "journey.need.budgetAfar" : `journey.need.${need.need}`);
  });
  /** Hier löst ein anderer Knopf das Problem, „Weitermachen“ kommt erst danach. */
  const solvable = $derived(!!path && ((need.need === "agent" && !ready) || need.need === "secrets" || (need.need === "budget" && !halted)));
</script>

<section class="ui-card need">
  <p class="text"><Pointed {text} /></p>
  {#if need.need === "stuck"}
    {#each need.tasks as task (task.id)}
      <fieldset disabled={busy}>
        <legend>{task.title}</legend>
        {#if task.reason}<details><summary>{t("journey.need.why")}</summary><p class="ui-muted">{task.reason}</p></details>{/if}
        {#if task.ways?.length}
          {#each task.ways as way, nr (nr)}
            <label class="way">
              <input type="radio" name="{uid}-{task.id}" checked={(picked[task.id] ?? 0) === nr} onchange={() => (picked[task.id] = nr)} />
              <span>{way.title}</span>
            </label>
          {/each}
          <label class="way">
            <input type="radio" name="{uid}-{task.id}" checked={picked[task.id] === OWN} onchange={() => (picked[task.id] = OWN)} />
            <span>{t("journey.need.ownTip")}</span>
          </label>
        {/if}
      </fieldset>
    {/each}
    {#if asksTip}
      {#snippet field()}
        <label class="tip">
          {t("journey.need.stuckHint")}
          <textarea rows="2" bind:value={tip} placeholder={t("journey.need.stuckPlaceholder")} disabled={busy}></textarea>
        </label>
      {/snippet}
      {#if onSetup}
        <Dictate bind:value={tip} disabled={busy}>{@render field()}</Dictate>
      {:else}
        {@render field()}
      {/if}
    {/if}
    <div class="actions">
      <button class="ui-btn primary" onclick={() => onRetry(tip, ways, null)} disabled={busy}>{t(asksTip ? "journey.need.retry" : "journey.need.retryWay")}</button>
      {#each others as kind (kind)}
        <button class="ui-btn" onclick={() => onRetry(tip, ways, kind)} disabled={busy} aria-describedby="{uid}-others">{t("journey.need.handOver", { agent: agentName(kind) })}</button>
      {/each}
      <button class="ui-btn" onclick={onSkip} disabled={busy}>{t("journey.need.skip")}</button>
    </div>
    {#if others.length}<p id="{uid}-others" class="ui-muted small">{t("journey.need.handOverHint")}</p>{/if}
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
    {:else if need.need !== "confirm" && need.need !== "keys" && need.need !== "overslept" && need.message && !halted && !(need.need === "budget" && path)}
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
    {#if need.need !== "keys"}
    <div class="actions">
      {#if need.need === "secrets" && onKeep}<button class="ui-btn primary" onclick={onKeep} disabled={busy}>{t("journey.need.keep")}</button>{/if}
      <button class="ui-btn" class:primary={!solvable} onclick={onContinue} disabled={busy}>
        {t(need.need === "problem" ? "journey.need.retry" : need.need === "trust" && path ? "journey.need.look" : need.need === "overslept" ? "journey.tonight.now" : "journey.need.continue")}
      </button>
      {#if need.need === "overslept" && onTonight}<button class="ui-btn" onclick={() => (night = !night)} disabled={busy} aria-expanded={night}>{t("journey.tonight.again")}</button>{/if}
      {#if need.need === "agent" && onSetup}<button class="ui-btn" onclick={onSetup}>{t("journey.toSetup")}</button>{/if}
    </div>
    {#if night && onTonight}<TonightForm {busy} onPlan={onTonight} />{/if}
    {/if}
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
  fieldset { border: 0; margin: 0; padding: 0; min-width: 0; display: flex; flex-direction: column; gap: 8px; }
  legend { padding: 0; margin-bottom: 8px; font-weight: 600; }
  .tip { display: flex; flex-direction: column; gap: 6px; font-weight: 500; }
  .way { display: flex; gap: 10px; align-items: baseline; line-height: 1.5; }
  .small { font-size: 13px; }
  .actions { display: flex; gap: 10px; flex-wrap: wrap; }
</style>
