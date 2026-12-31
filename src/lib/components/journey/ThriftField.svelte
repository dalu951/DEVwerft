<script lang="ts">
  // Ob einfache Schritte ein kleineres Modell macht (ADR-0137).
  import type { Effort, Thrift } from "#lib/effort";
  import { t } from "#lib/i18n/index.svelte";

  let {
    value,
    sparing,
    busy,
    onChange,
  }: {
    value: Thrift;
    sparing: Effort["sparing"];
    busy: boolean;
    onChange: (thrift: Thrift) => void;
  } = $props();

  const uid = $props.id();
</script>

{#if sparing === "possible"}
  <div class="thrift">
    <label for="{uid}-thrift">{t("thrift.label")}</label>
    <select id="{uid}-thrift" {value} aria-describedby="{uid}-hint" onchange={(e) => onChange(e.currentTarget.value as Thrift)} disabled={busy}>
      <option value="thorough">{t("thrift.thorough")}</option>
      <option value="balanced">{t("thrift.balanced")}</option>
    </select>
    <small id="{uid}-hint" class="ui-muted">{t("thrift.hint")}</small>
  </div>
{:else if sparing === "own-model"}
  <p class="ui-muted">{t("thrift.own")}</p>
{/if}

<style>
  .thrift { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; }
  label { font-weight: 500; }
  select { max-width: 100%; }
  small { line-height: 1.5; }
  p { margin: 0; font-size: 13px; line-height: 1.5; }
</style>
