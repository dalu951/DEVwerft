<script lang="ts">
  // Feste Arbeitszeiten eines Produkts (ADR-0149).
  import { NIGHT, readTime, shownTime, type Hours } from "#lib/journeyHours";
  import { t } from "#lib/i18n/index.svelte";

  let {
    value,
    busy,
    onChange,
  }: {
    value: Hours | null;
    busy: boolean;
    onChange: (hours: Hours | null) => Promise<boolean>;
  } = $props();

  const uid = $props.id();
  /** Was gerade eingetippt wird. `null`: es gilt das Gespeicherte. */
  let draft = $state<{ from: string; to: string } | null>(null);
  const on = $derived(!!value || !!draft);
  const shown = $derived(draft ?? { from: shownTime((value ?? NIGHT).from), to: shownTime((value ?? NIGHT).to) });
  const hours = $derived.by((): Hours | null => {
    const [from, to] = [readTime(shown.from), readTime(shown.to)];
    return from && to && shown.from !== shown.to ? { from, to } : null;
  });

  async function toggle(event: Event & { currentTarget: HTMLInputElement }) {
    const box = event.currentTarget;
    if (box.checked) draft = shown;
    else if (!value || (await onChange(null))) draft = null;
    else box.checked = true;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (hours && (await onChange(hours))) draft = null;
  }
</script>

<form onsubmit={save}>
  <label class="ask"><input type="checkbox" checked={on} onchange={toggle} disabled={busy} aria-describedby="{uid}-hint" /> {t("journey.hours.label")}</label>
  {#if on}
    <div class="row">
      <label for="{uid}-from">{t("journey.hours.from")}</label>
      <input id="{uid}-from" class="ui-input" type="time" value={shown.from} oninput={(e) => (draft = { ...shown, from: e.currentTarget.value })} disabled={busy} required />
      <label for="{uid}-to">{t("journey.hours.to")}</label>
      <input id="{uid}-to" class="ui-input" type="time" value={shown.to} oninput={(e) => (draft = { ...shown, to: e.currentTarget.value })} disabled={busy} required />
      {#if draft}<button class="ui-btn" disabled={busy || !hours}>{t("journey.hours.save")}</button>{/if}
    </div>
  {/if}
  <small id="{uid}-hint" class="ui-muted">{t("journey.hours.hint")}</small>
</form>

<style>
  form { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; margin-top: 14px; }
  .ask { display: flex; align-items: center; gap: 8px; font-weight: 500; }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .ui-input { width: auto; }
  small { line-height: 1.5; }
</style>
