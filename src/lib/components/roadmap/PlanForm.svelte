<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { iso, type PlanRequest } from "#lib/roadmap";

  let { busy = false, onsubmit }: { busy?: boolean; onsubmit: (req: PlanRequest) => void } = $props();

  const today = iso(new Date());
  let title = $state("");
  let goals = $state([{ label: "", date: "", detail: "" }]);
  let start = $state(today);
  let deadline = $state("");
  let hours = $state(20);
  let days = $state(5);
  let buffer = $state(20);
  let pauses = $state<{ label: string; from: string; to: string }[]>([]);
  let context = $state("");

  const valid = $derived(title.trim() !== "" && goals.some((g) => g.label.trim() !== "") && hours > 0);

  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!valid) return;
    onsubmit({
      title: title.trim(),
      goals: goals
        .filter((g) => g.label.trim())
        .map((g, i) => ({ label: g.label.trim(), date: g.date || undefined, detail: g.detail.trim(), primary: i === 0 })),
      start,
      deadline: deadline || null,
      capacity: { hours_per_week: hours, days_per_week: days, buffer: buffer / 100 },
      pauses: pauses.filter((p) => p.label && p.from && p.to),
      context,
    });
  }
</script>

<form class="card plan" onsubmit={submit}>
  <h2>{t("plan.title")}</h2>
  <p class="muted">{t("plan.intro")}</p>

  <label>{t("plan.project")}<input type="text" bind:value={title} placeholder={t("plan.projectPlaceholder")} required /></label>

  <fieldset>
    <legend>{t("plan.goals")}</legend>
    {#each goals as g, i (g)}
      <div class="goal-row">
        <input type="text" bind:value={g.label} placeholder={i === 0 ? t("plan.mainGoal") : t("plan.otherGoal")} aria-label={t("plan.goal")} />
        <input type="date" bind:value={g.date} aria-label={t("plan.date")} />
        <input type="text" bind:value={g.detail} placeholder={t("plan.goalDetail")} aria-label={t("plan.description")} />
        {#if goals.length > 1}<button type="button" class="icon-btn" aria-label={t("plan.removeGoal")} onclick={() => goals.splice(i, 1)}>×</button>{/if}
      </div>
    {/each}
    <button type="button" class="link" onclick={() => goals.push({ label: "", date: "", detail: "" })}>{t("plan.addGoal")}</button>
  </fieldset>

  <div class="grid">
    <label>{t("plan.start")}<input type="date" bind:value={start} /></label>
    <label>{t("plan.deadline")}<input type="date" bind:value={deadline} /></label>
    <label>{t("plan.hours")}<input type="number" min="1" max="80" bind:value={hours} /></label>
    <label>{t("plan.days")}<input type="number" min="1" max="7" bind:value={days} /></label>
    <label>{t("plan.buffer")}<input type="number" min="0" max="100" bind:value={buffer} /></label>
  </div>

  <fieldset>
    <legend>{t("plan.pauses")}</legend>
    {#each pauses as p, i (p)}
      <div class="goal-row">
        <input type="text" bind:value={p.label} placeholder={t("plan.pausePlaceholder")} aria-label={t("plan.pause")} />
        <input type="date" bind:value={p.from} aria-label={t("plan.from")} />
        <input type="date" bind:value={p.to} aria-label={t("plan.to")} />
        <button type="button" class="icon-btn" aria-label={t("plan.removePause")} onclick={() => pauses.splice(i, 1)}>×</button>
      </div>
    {/each}
    <button type="button" class="link" onclick={() => pauses.push({ label: "", from: "", to: "" })}>{t("plan.addPause")}</button>
  </fieldset>

  <Dictate bind:value={context}>
    <label>{t("plan.context")}<textarea bind:value={context} rows="3" placeholder={t("plan.contextPlaceholder")}></textarea></label>
  </Dictate>

  <div class="actions">
    <button class="primary" disabled={!valid || busy}>{busy ? t("plan.planning") : t("plan.submit")}</button>
  </div>
</form>

<style>
  .plan { display: flex; flex-direction: column; gap: 14px; max-width: 820px; }
  .plan h2 { margin: 0; }
  .plan p { margin: 0; }
  label { display: flex; flex-direction: column; gap: 4px; font-weight: 500; font-size: 13px; }
  label input, label textarea { font-weight: 400; }
  fieldset { border: 0; padding: 0; margin: 0; display: flex; flex-direction: column; gap: 6px; }
  legend { font-weight: 500; font-size: 13px; margin-bottom: 4px; }
  .goal-row { display: grid; grid-template-columns: 1.3fr 150px 1.6fr 24px; gap: 6px; align-items: center; }
  .grid { display: grid; grid-template-columns: repeat(5, 1fr); gap: 10px; }
  input[type="date"], input[type="number"] { font: inherit; border: 1px solid #e4e4e7; border-radius: 8px; padding: 6px 10px; background: #fff; color: inherit; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-size: 13px; width: fit-content; }
  .actions { display: flex; justify-content: flex-end; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) input[type="date"], :global(:root:not([data-theme="light"])) input[type="number"] { background: #18181b; border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) input[type="date"], :global(:root[data-theme="dark"]) input[type="number"] { background: #18181b; border-color: #27272a; }
</style>
