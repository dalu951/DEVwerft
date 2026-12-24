<script lang="ts">
  // Was DEVwerft nach der Arbeit eines Agenten geprüft hat, mit Ergebnis.
  import CheckReasons from "#lib/components/CheckReasons.svelte";
  import type { CheckNote } from "#lib/checkReasons";
  import { said, t } from "#lib/i18n/index.svelte";

  let { checks }: { checks: CheckNote[] } = $props();

  // Die Namen dieser Prüfungen stehen fest in crates/devwerft-core/src/automation/work.rs.
  const checkName = (name: string) => (name === "Secret-Scan" ? t("automations.secretScan") : name === "Weniger Tests als vorher" ? t("automations.fewerTests") : said(name));
</script>

{#if checks.length}
  <ul class="checks">
    {#each checks as check (check.name)}
      <li>{checkName(check.name)}: <span class="ui-badge {check.outcome === 'passed' ? 'ui-ok' : check.outcome === 'unavailable' ? 'ui-neutral' : 'ui-err'}">{t(`automations.check.${check.outcome}`)}</span></li>
    {/each}
  </ul>
  <CheckReasons {checks} />
{/if}

<style>
  .checks { list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; gap: 6px 16px; font-size: 13px; }
</style>
