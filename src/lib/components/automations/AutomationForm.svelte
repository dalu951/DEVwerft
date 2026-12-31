<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import {
    automationsApi,
    dayName,
    draftOf,
    emptyForm,
    formOf,
    levels,
    usable,
    type Automation,
    type CiResult,
    type Form,
    type Trigger,
  } from "#lib/automations";
  import AccountNote from "#lib/components/AccountNote.svelte";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import type { HarnessInfo } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";

  // Eine Automation anlegen oder ändern. Welche Angaben gelten, prüft das Backend.
  let {
    project,
    harnesses,
    automation = null,
    start = {},
    onSaved,
    onCancel,
  }: {
    project: string;
    harnesses: HarnessInfo[];
    automation?: Automation | null;
    /** Vorbelegung aus einem Beispiel. */
    start?: Partial<Form>;
    onSaved: (id: string) => void;
    onCancel: () => void;
  } = $props();

  const KINDS: Trigger["kind"][] = ["schedule", "issue", "comment", "ci"];
  const RESULTS: CiResult[] = ["red", "green", "any"];

  // Beim Öffnen übernommen, danach gehört das Formular dem Menschen.
  // svelte-ignore state_referenced_locally
  let form = $state<Form>(automation ? formOf(automation) : { ...emptyForm(), ...start });
  let busy = $state(false);
  let error = $state<string | null>(null);

  const choices = $derived(usable(harnesses));
  const info = $derived(choices.find((h) => h.kind === form.harness));
  const allowed = $derived(levels(info, form.kind));

  $effect(() => {
    if (!info && choices.length) form.harness = choices[0].kind;
  });
  $effect(() => {
    if (allowed.length && !allowed.includes(form.autonomy)) form.autonomy = allowed[allowed.length - 1];
  });

  function toggleDay(day: number) {
    form.days = form.days.includes(day) ? form.days.filter((d) => d !== day) : [...form.days, day];
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!form.harness) return;
    busy = true;
    error = null;
    try {
      onSaved(await automationsApi.save(automation?.id ?? null, draftOf(form, project, form.harness)));
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

<form class="card automation-form" onsubmit={save}>
  <h2>{t(automation ? "automations.edit" : "automations.new")}</h2>

  <div class="field">
    <label class="name" for="automation-task">{t("automations.task")}</label>
    <Dictate bind:value={form.task} disabled={busy}>
      <textarea id="automation-task" rows="4" bind:value={form.task} placeholder={t("automations.taskHint")} required></textarea>
    </Dictate>
  </div>
  <label class="field">
    <span class="name">{t("automations.name")}</span>
    <input type="text" bind:value={form.name} maxlength="80" placeholder={t("automations.nameHint")} />
  </label>

  <fieldset>
    <legend>{t("automations.when")}</legend>
    <div class="options">
      {#each KINDS as kind (kind)}
        <label class="option"><input type="radio" name="kind" value={kind} bind:group={form.kind} /> {t(`automations.kind.${kind}`)}</label>
      {/each}
    </div>
    {#if form.kind === "schedule"}
      <div class="line">
        <div class="days" role="group" aria-label={t("automations.days")}>
          {#each { length: 7 } as _, day (day)}
            <button type="button" class:chosen={form.days.includes(day)} aria-pressed={form.days.includes(day)} aria-label={dayName(day, "long")} onclick={() => toggleDay(day)}>
              {dayName(day)}
            </button>
          {/each}
        </div>
        <input type="time" bind:value={form.time} aria-label={t("automations.time")} required />
      </div>
    {:else if form.kind === "ci"}
      <div class="options" role="radiogroup" aria-label={t("automations.ciOn")}>
        {#each RESULTS as result (result)}
          <label class="option"><input type="radio" name="ci" value={result} bind:group={form.ciOn} /> {t(`automations.ci.${result}`)}</label>
        {/each}
      </div>
    {:else}
      <label class="field">
        <span>{t("automations.contains")}</span>
        <input type="text" bind:value={form.contains} maxlength="100" />
      </label>
      <label class="option"><input type="checkbox" bind:checked={form.mineOnly} /> {t("automations.mineOnly")}</label>
    {/if}
    {#if form.kind !== "schedule"}
      <p class="muted">{t("automations.eventHint")}</p>
      <p class="muted">{t("automations.foreignHint")}</p>
    {/if}
  </fieldset>

  <fieldset>
    <legend>{t("automations.who")}</legend>
    {#if choices.length}
      <div class="line">
        <select class="ui-input" bind:value={form.harness} aria-label={t("automations.agent")}>
          {#each choices as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
        </select>
        <select class="ui-input" bind:value={form.autonomy} aria-label={t("automations.autonomy")}>
          {#each allowed as level (level)}<option value={level}>{t(`autonomy.${level}`)}</option>{/each}
        </select>
      </div>
      {#if form.autonomy !== "read-only"}<p class="muted">{t("automations.copyHint")}</p>{/if}
      <CommandNote harness={form.harness} {project} autonomy={form.autonomy} />
      <AccountNote harness={form.harness} {project} />
    {:else}
      <p class="notice warn">{t("automations.noAgent")}</p>
    {/if}
  </fieldset>

  <fieldset>
    <legend>{t("automations.limits")}</legend>
    <div class="line limits">
      <label class="field"><span>{t("automations.runsPerDay")}</span><input type="number" min="1" max="50" bind:value={form.runsPerDay} required /></label>
      <label class="field"><span>{t("automations.usd")}</span><input type="number" min="0" step="any" bind:value={form.usd} /></label>
      <label class="field"><span>{t("automations.tokens")}</span><input type="number" min="0" step="any" bind:value={form.tokens} /></label>
    </div>
    <p class="muted">{t("automations.limitsHint")}</p>
  </fieldset>

  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  <div class="line">
    <button class="primary" type="submit" disabled={busy || !info || !form.task.trim()}>{t("automations.save")}</button>
    <button class="secondary" type="button" onclick={onCancel}>{t("automations.cancel")}</button>
  </div>
</form>

<style>
  .automation-form { display: grid; gap: 16px; margin-bottom: 16px; }
  h2 { margin: 0; }
  .field { display: grid; gap: 4px; }
  .field .name, legend { font-weight: 600; }
  fieldset { border: 0; border-top: 1px solid var(--border-subtle); margin: 0; padding: 12px 0 0; display: grid; gap: 10px; min-width: 0; }
  legend { float: left; padding: 0; }
  legend + * { clear: both; }
  .options, .line { display: flex; flex-wrap: wrap; gap: 8px 16px; align-items: center; }
  .option { display: flex; gap: 6px; align-items: center; cursor: pointer; }
  .days { display: flex; flex-wrap: wrap; gap: 4px; }
  .days button { font: inherit; min-width: 40px; padding: 6px 8px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: var(--text-muted); cursor: pointer; }
  .days button.chosen { background: var(--primary-bg); border-color: var(--primary-bg); color: var(--primary-fg); }
  input[type="time"] { font: inherit; padding: 5px 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: inherit; }
  .limits { align-items: end; }
  .limits input { width: 150px; box-sizing: border-box; }
  select { width: auto; max-width: 100%; }
  p { margin: 0; line-height: 1.5; font-size: 13px; }
</style>
