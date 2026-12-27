<script lang="ts">
  // Wer übernehmen darf, wenn der eigene Agent an einem Schritt hängt (ADR-0112).
  import type { HarnessKind } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import { agentName } from "#lib/logins";

  let {
    others,
    value,
    busy,
    onChange,
  }: {
    /** Alle anderen Agenten, die hier bauen können. */
    others: HarnessKind[];
    value: HarnessKind | null;
    busy: boolean;
    onChange: (helper: HarnessKind | null) => void;
  } = $props();

  const uid = $props.id();
  /** Ein gewählter Agent bleibt sichtbar, auch wenn er gerade fehlt. */
  const choices = $derived(value && !others.includes(value) ? [...others, value] : others);
</script>

{#if choices.length}
  <div class="helper">
    <label for="{uid}-helper">{t("journey.helper.label")}</label>
    <select id="{uid}-helper" value={value ?? ""} aria-describedby="{uid}-hint" onchange={(e) => onChange((e.currentTarget.value || null) as HarnessKind | null)} disabled={busy}>
      <option value="">{t("journey.helper.nobody")}</option>
      {#each choices as kind (kind)}<option value={kind}>{t("journey.helper.may", { agent: agentName(kind) })}</option>{/each}
    </select>
    <small id="{uid}-hint" class="ui-muted">{t("journey.helper.hint")}</small>
  </div>
{/if}

<style>
  .helper { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; }
  label { font-weight: 500; }
  small { line-height: 1.5; }
</style>
