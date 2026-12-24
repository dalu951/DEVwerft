<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
</script>

<!-- Erlaubt, aber mit einem ungeklärten Sperrfall (ADR-0093). -->
<p class="ui-muted">
  {t("setup.risk")}
  <a href="https://antigravity.google/docs/faq" target="_blank" rel="noreferrer">{t("setup.riskLink")}</a>
</p>

<style>
  p { margin: 4px 0 12px; font-size: 13px; line-height: 1.5; }
</style>
