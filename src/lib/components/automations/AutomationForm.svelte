<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import {
    automationsApi,
    foreign,
    LAST_DAY,
    predecessors,
    timed,
    draftOf,
    emptyForm,
    formOf,
    levels,
    triggerOf,
    triggerText,
    usable,
    whenText,
    type Automation,
    type CiResult,
    type Form,
    type ProductChange,
    type Trigger,
  } from "#lib/automations";
  import AccountNote from "#lib/components/AccountNote.svelte";
  import Weekdays from "#lib/components/automations/Weekdays.svelte";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import { monthDayText } from "#lib/automationWords";
  import type { HarnessInfo } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import { onMount } from "svelte";

  // Eine Automation anlegen oder ändern. Welche Angaben gelten, prüft das Backend.
  let {
    project,
    harnesses,
    automation = null,
    all = [],
    start = {},
    understood = false,
    onSaved,
    onCancel,
  }: {
    project: string;
    harnesses: HarnessInfo[];
    automation?: Automation | null;
    /** Alle Automationen des Projekts, auf die sich warten lässt. */
    all?: Automation[];
    /** Vorbelegung aus einem Satz oder einer Vorlage. */
    start?: Partial<Form>;
    /** Zeigt oben, wie DEVwerft den Satz verstanden hat (ADR-0121). */
    understood?: boolean;
    onSaved: (id: string) => void;
    onCancel: () => void;
  } = $props();

  const KINDS: Trigger["kind"][] = ["schedule", "monthly", "issue", "comment", "merged", "ci", "release", "product", "care", "after"];
  const RESULTS: CiResult[] = ["red", "green", "any"];
  const CHANGES: ProductChange[] = ["down", "up", "any"];
  const MONTH_DAYS = Array.from({ length: LAST_DAY }, (_, i) => i + 1);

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

  const trigger = $derived(triggerOf(form));
  const before = $derived(predecessors(all, automation?.id ?? null));
  const valid = $derived(
    timed(form.kind) ? form.time !== "" && (form.kind !== "schedule" || form.days.length > 0) : form.kind !== "after" || before.some((a) => a.id === form.after),
  );
  let next = $state<number[]>([]);
  $effect(() => {
    let current = true;
    next = [];
    if (valid && timed(trigger.kind)) {
      automationsApi.next(trigger).then((slots) => { if (current) next = slots; }).catch((err) => { if (current) error = String(err); });
    }
    return () => { current = false; };
  });

  let summary = $state<HTMLElement | null>(null);
  onMount(() => summary?.focus());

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

{#snippet slots()}
  {#if next.length}
    <div class="slots">
      <span>{t("automations.nextSlots")}</span>
      <ul>{#each next as slot (slot)}<li>{whenText(slot)}</li>{/each}</ul>
    </div>
  {/if}
{/snippet}

<form class="card automation-form" onsubmit={save}>
  <h2>{t(automation ? "automations.edit" : "automations.new")}</h2>

  {#if understood}
    <section class="understood" aria-labelledby="automation-understood" tabindex="-1" bind:this={summary}>
      <h3 id="automation-understood">{t("automations.understood")}</h3>
      {#if valid}<p><strong>{triggerText(trigger, all)}</strong></p>{/if}
      {#if form.task.trim()}<p class="said">{form.task}</p>{:else}<p>{t("automations.understoodNoTask")}</p>{/if}
      {@render slots()}
      {#if form.autonomy === "read-only"}<p class="muted">{t("automations.onlyReads")}</p>{/if}
      <p class="muted">{t("automations.understoodHint")}</p>
      <div class="line">
        <button class="primary" type="submit" disabled={busy || !info || !valid || !form.task.trim()}>{t("automations.save")}</button>
      </div>
    </section>
  {/if}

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
        <Weekdays bind:days={form.days} />
        <input type="time" bind:value={form.time} aria-label={t("automations.time")} required />
      </div>
      {#if !understood}{@render slots()}{/if}
    {:else if form.kind === "monthly"}
      <div class="line">
        <select class="ui-input" bind:value={form.monthDay} aria-label={t("automations.monthDay")}>
          {#each MONTH_DAYS as day (day)}<option value={day}>{monthDayText(day)}</option>{/each}
        </select>
        <input type="time" bind:value={form.time} aria-label={t("automations.time")} required />
      </div>
      {#if form.monthDay > 28 && form.monthDay < LAST_DAY}<p class="muted">{t("automations.monthDayHint")}</p>{/if}
      {#if !understood}{@render slots()}{/if}
    {:else if form.kind === "product"}
      <div class="options" role="radiogroup" aria-label={t("automations.productOn")}>
        {#each CHANGES as change (change)}
          <label class="option"><input type="radio" name="product" value={change} bind:group={form.productOn} /> {t(`automations.product.${change}`)}</label>
        {/each}
      </div>
      <p class="muted"><Pointed text={t("automations.productHint")} /></p>
    {:else if form.kind === "after"}
      {#if before.length}
        <div class="line">
          <select class="ui-input" bind:value={form.after} aria-label={t("automations.after")} required>
            <option value="" disabled>{t("automations.afterChoose")}</option>
            {#each before as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
          </select>
        </div>
      {:else}
        <p class="notice warn">{t("automations.ask.afterNone")}</p>
      {/if}
      <p class="muted">{t("automations.afterHint")}</p>
    {:else if form.kind === "release"}
      <p class="muted">{t("automations.releaseHint")}</p>
    {:else if form.kind === "care"}
      <p class="muted"><Pointed text={t("automations.careHint")} /></p>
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
    {#if form.kind === "issue" || form.kind === "comment" || form.kind === "merged" || form.kind === "ci"}
      <p class="muted">{t("automations.eventHint")}</p>
    {/if}
    {#if foreign(form.kind)}<p class="muted">{t("automations.foreignHint")}</p>{/if}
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
    <button class="primary" type="submit" disabled={busy || !info || !valid || !form.task.trim()}>{t("automations.save")}</button>
    <button class="secondary" type="button" onclick={onCancel}>{t("automations.cancel")}</button>
  </div>
</form>

<style>
  .automation-form { display: grid; gap: 16px; margin-bottom: 16px; }
  h2, h3 { margin: 0; }
  .understood { display: grid; gap: 8px; border: 1px solid var(--border); border-radius: 10px; padding: 14px; }
  .understood .said { white-space: pre-wrap; overflow-wrap: anywhere; }
  .slots { font-size: 13px; }
  .slots ul { margin: 4px 0 0; padding-left: 20px; }
  .field { display: grid; gap: 4px; }
  .field .name, legend { font-weight: 600; }
  fieldset { border: 0; border-top: 1px solid var(--border-subtle); margin: 0; padding: 12px 0 0; display: grid; gap: 10px; min-width: 0; }
  legend { float: left; padding: 0; }
  legend + * { clear: both; }
  .options, .line { display: flex; flex-wrap: wrap; gap: 8px 16px; align-items: center; }
  .option { display: flex; gap: 6px; align-items: center; cursor: pointer; }
  input[type="time"] { font: inherit; padding: 5px 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: inherit; }
  .limits { align-items: end; }
  .limits input { width: 150px; box-sizing: border-box; }
  select { width: auto; max-width: 100%; }
  p { margin: 0; line-height: 1.5; font-size: 13px; }
</style>
