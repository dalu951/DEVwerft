<script lang="ts">
  import CommandNote from "#lib/components/CommandNote.svelte";
  import {
    AUTONOMY_LEVELS,
    askHint,
    autonomyHint,
    type Autonomy,
    type HarnessInfo,
    type HarnessKind,
  } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";

  // Auswahl von Agent, Freiheitsstufe und Live-Rückfragen für eine freie Sitzung.
  let {
    installed,
    harness = $bindable(),
    autonomy = $bindable(),
    ask = $bindable(),
    current,
    remaining,
    workdir,
    running,
    locked,
  }: {
    installed: HarnessInfo[];
    harness: HarnessKind | null;
    autonomy: Autonomy;
    ask: boolean;
    current: HarnessInfo | undefined;
    remaining: string | null;
    workdir: string;
    running: boolean;
    /** Sobald Einträge vorhanden sind oder ein Lauf aktiv ist, lässt sich der Agent nicht mehr wechseln. */
    locked: boolean;
  } = $props();
</script>

<section class="ui-card setup" aria-label={t("sessions.setup")}>
  <label class="field">
    <span>{t("sessions.agent")}</span>
    <select class="ui-input" bind:value={harness} disabled={locked}>
      {#each installed as h (h.kind)}
        <option value={h.kind}>{h.label}</option>
      {/each}
    </select>
    {#if remaining}<span class="hint-small">{remaining}</span>{/if}
  </label>
  <label class="field">
    <span>{t("sessions.autonomy")}</span>
    <select class="ui-input" bind:value={autonomy} disabled={running}>
      {#each AUTONOMY_LEVELS as level (level.value)}
        <option value={level.value} disabled={current ? !current.autonomy.includes(level.value) : false}>
          {level.label}
        </option>
      {/each}
    </select>
    {#if autonomyHint(current)}<span class="hint-small">{autonomyHint(current)}</span>{/if}
  </label>
  {#if current?.live_questions}
    <label class="ask">
      <input type="checkbox" bind:checked={ask} disabled={running} />
      <span>
        <strong>{t("req.askMe")}</strong>
        <span class="hint-small">{askHint(current)}</span>
      </span>
    </label>
  {/if}
  <CommandNote {harness} project={workdir} {autonomy} asks={ask && (current?.live_questions ?? false)} />
</section>

<style>
  .setup { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; padding: 16px; }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--text-muted); }
  .ask { grid-column: 1 / -1; display: flex; gap: 10px; align-items: flex-start; font-size: 13px; cursor: pointer; }
  .ask span { display: grid; gap: 2px; }
  .ask input { margin-top: 3px; }
  .hint-small { font-size: 11px; color: var(--text-subtle); }
</style>
