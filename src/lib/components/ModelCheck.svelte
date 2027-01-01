<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Probe für ein gespeichertes Modell: starten, zusehen, Ergebnis mit dem nächsten Schritt.
  import { formatDate, t } from "#lib/i18n/index.svelte";
  import {
    gradeBadge,
    modelChecks,
    nextStep,
    stepKinds,
    stepResult,
    type CheckStep,
    type StepKind,
  } from "#lib/modelCheck";
  import type { ModelProfile } from "#lib/models";

  let {
    profile,
    running,
    onRunning,
    onDone,
  }: {
    profile: ModelProfile;
    /** Profil, das gerade geprüft wird. */
    running: string | null;
    onRunning: (id: string | null) => void;
    onDone: () => Promise<void>;
  } = $props();

  let active = $state<StepKind | null>(null);
  let steps = $state<CheckStep[]>([]);
  let error = $state<string | null>(null);

  const mine = $derived(running === profile.id);
  const check = $derived(profile.check);

  async function start() {
    error = null;
    steps = [];
    active = null;
    onRunning(profile.id);
    try {
      await modelChecks.start(profile.id, (event) => {
        if (event.type === "started") active = event.kind;
        else steps = [...steps, event.step];
      });
      await onDone();
    } catch (err) {
      error = String(err);
    } finally {
      onRunning(null);
    }
  }
</script>

<div class="check">
  {#if mine}
    {#if active}
      <ul aria-live="polite">
        {#each stepKinds as kind (kind)}
          {const done = $derived(steps.find((s) => s.kind === kind))}
          <li>
            <span>{t(`modelCheck.kind.${kind}`)}</span>
            {#if done}
              <span class="ui-badge {gradeBadge[done.grade]}">{t(`modelCheck.found.${done.finding}`)}</span>
            {:else}
              <span class="ui-muted">{t(active === kind ? "modelCheck.checking" : "modelCheck.waiting")}</span>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="ui-muted">{t("modelCheck.background")}</p>
    {/if}
    <button class="secondary" onclick={() => modelChecks.stop()}>{t("modelCheck.stop")}</button>
  {:else}
    {#if error}<p class="notice error" role="alert"><Pointed text={error} /></p>{/if}
    {#if check}
      <ul>
        {#each check.steps as step (step.kind)}
          {const next = $derived(nextStep(step, check.server))}
          <li>
            <span>{t(`modelCheck.kind.${step.kind}`)}</span>
            <div>
              <span class="ui-badge {gradeBadge[step.grade]}">{t(`modelCheck.found.${step.finding}`)}</span>
              {#if step.kind === "speed" || (step.kind === "context" && check.context > 0)}
                <span class="ui-muted small">{stepResult(step, check)}</span>
              {/if}
              {#if next}<p>{next}</p>{/if}
            </div>
          </li>
        {/each}
        {#if profile.images !== undefined}
          <li>
            <span>{t("modelCheck.images")}</span>
            <div>
              <span class="ui-badge {profile.images ? 'ui-ok' : 'ui-neutral'}">{t(profile.images ? "modelCheck.imagesYes" : "modelCheck.imagesNo")}</span>
            </div>
          </li>
        {/if}
      </ul>
      <p class="ui-muted small">
        {t("modelCheck.checkedOn", { date: formatDate(new Date(check.checked_at), { dateStyle: "medium" }) })}
        {#if check.context >= 32_000}· {t("modelCheck.applied")}{/if}
      </p>
    {:else}
      <p class="ui-muted small">{t("modelCheck.hint")}</p>
    {/if}
    <button class="secondary" onclick={start} disabled={running !== null}>
      {t(check ? "modelCheck.again" : "modelCheck.start")}
    </button>
  {/if}
</div>

<style>
  .check { display: grid; gap: 10px; justify-items: start; margin-top: 16px; padding-top: 16px; border-top: 1px solid var(--border); }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 10px; width: 100%; }
  li { display: grid; grid-template-columns: 140px 1fr; gap: 8px; align-items: start; }
  li > :first-child { color: var(--text-muted); }
  li > .ui-badge { justify-self: start; }
  p { margin: 0; max-width: 70ch; }
  li p { margin-top: 6px; overflow-wrap: anywhere; }
  .ui-badge { white-space: normal; }
  .small { font-size: 12px; }
</style>
