<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import type { HarnessInfo } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import { barredText, logins, type Rule } from "#lib/logins";
  import { clock, outlook, plans, restartAt, type Limit, type Setup, type Work } from "#lib/resume.svelte";

  // Unterbrochene Arbeit fortsetzen, sofort oder nach der Nutzungsgrenze (ADR-0079).
  let {
    work,
    id,
    agent,
    project,
    limit,
    interrupted = false,
    phase = null,
    setup,
    disabled = false,
    onnow,
  }: {
    work: Work;
    /** Verlaufs-ID. */
    id: string;
    agent: HarnessInfo | undefined;
    /** Ordner, in dem es weitergeht. */
    project: string;
    limit: Limit | null | undefined;
    interrupted?: boolean;
    /** Der Schritt des geführten Ablaufs, mit dem es weitergeht. */
    phase?: string | null;
    setup: Setup;
    disabled?: boolean;
    onnow: () => void;
  } = $props();

  let now = $state(Date.now() / 1000);
  let error = $state<string | null>(null);
  $effect(() => {
    const timer = setInterval(() => (now = Date.now() / 1000), 15_000);
    return () => clearInterval(timer);
  });
  $effect(() => {
    void id;
    plans.load().catch(() => {});
  });

  const planned = $derived(plans.of(id));
  const when = $derived(limit ? outlook(limit, now) : null);
  const label = $derived(agent?.label ?? "Agent");

  // Ob der Agent mit seiner Anmeldung von selbst weiterarbeiten darf (ADR-0081).
  // Solange das offen ist, gibt es nur das Weitermachen von Hand.
  let barred = $state<Rule | null>(null);
  let known = $state(false);
  const kind = $derived(agent?.kind);
  $effect(() => {
    let stale = false;
    known = false;
    barred = null;
    if (!kind || !limit) return;
    logins
      .alone(kind, project)
      .then((found) => {
        if (stale) return;
        barred = found.barred;
        known = true;
      })
      .catch(() => {});
    return () => {
      stale = true;
    };
  });

  const title = $derived.by(() => {
    if (planned) {
      const { time, today } = clock(planned.at);
      return t(today ? "resume.planned" : "resume.plannedDay", { time });
    }
    if (limit) return t("resume.limit");
    return t(interrupted ? "resume.interrupted" : "resume.stopped");
  });
  const free = $derived.by(() => {
    if (!limit) return interrupted ? t("resume.interruptedHint") : null;
    if (when === "at") return t("resume.freeAt", { agent: label, time: clock(limit.until!).time });
    return t(when === "now" ? "resume.freeNow" : "resume.freeUnknown", { agent: label });
  });
  const later = $derived.by(() => {
    if (!limit || when === "now" || !known || barred) return null;
    if (when === "unknown") return t("resume.inHour");
    const { time, today } = clock(restartAt(limit));
    return t(today ? "resume.at" : "resume.atDay", { time });
  });

  async function change(what: () => Promise<void>) {
    error = null;
    try {
      await what();
    } catch (err) {
      error = String(err);
    }
  }
</script>

<section class="resume" aria-label={title}>
  <div class="text" role="status">
    <strong>{title}</strong>
    {#if planned}
      <p>{t("resume.plannedHint")}</p>
    {:else}
      {#if free}<p>{free}</p>{/if}
      {#if phase}<p>{t("resume.flowHint", { phase })}</p>{/if}
      {#if kind && barred}<p>{barredText(kind, barred)}</p>{/if}
    {/if}
    {#if error}<p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>{/if}
  </div>
  <div class="buttons">
    {#if planned}
      <button class="ui-btn" {disabled} onclick={() => change(() => plans.cancel(id))}>{t("resume.cancel")}</button>
    {:else if later && limit}
      <button class="ui-btn primary" {disabled} onclick={() => change(() => plans.set(work, id, restartAt(limit), setup))}>{later}</button>
    {/if}
    <button class="ui-btn" class:primary={!later && !planned} {disabled} onclick={onnow}>{t("resume.now")}</button>
  </div>
</section>

<style>
  .resume { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 16px; margin-top: 16px; padding: 12px 14px; border: 1px solid var(--border); border-radius: 12px; background: var(--surface); color: var(--text); font-size: 13px; }
  .text { flex: 1 1 260px; min-width: 0; }
  p { margin: 3px 0 0; line-height: 1.5; }
  .buttons { display: flex; flex-wrap: wrap; gap: 8px; }
</style>
