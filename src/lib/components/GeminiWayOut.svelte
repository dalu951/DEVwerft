<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import AntigravityRisk from "#lib/components/AntigravityRisk.svelte";
  import { antigravityLogin } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";

  // Zwei Wege für alle, deren privates Google-Konto mit Gemini CLI nicht mehr
  // geht (ADR-0093).
  let { installed }: { installed: boolean } = $props();
</script>

<div class="way-out" role="note" aria-labelledby="retired-title">
  <strong id="retired-title">{t("setup.retired.title")}</strong>
  <p>{t("setup.retired.text")}</p>
  <ol>
    <li>
      <strong>{t("setup.retired.antigravity")}</strong>
      <p><Pointed text={t(installed ? "setup.retired.installed" : "setup.retired.install")} /></p>
      <code>{antigravityLogin()}</code>
      <p>{t("setup.retired.choose")}</p>
      <!-- Installiert steht es schon beim Agenten selbst. -->
      {#if !installed}<AntigravityRisk />{/if}
      <p class="links">
        {#if !installed}
          <a href="https://antigravity.google/docs/install/?tab=cli" target="_blank" rel="noreferrer">{t("setup.retired.installLink")}</a>
        {/if}
        <a href="https://antigravity.google/docs/cli/gcli-migration/" target="_blank" rel="noreferrer">{t("setup.retired.moveLink")}</a>
      </p>
    </li>
    <li>
      <strong>{t("setup.retired.key")}</strong>
      <p><Pointed text={t("setup.retired.keyText")} /></p>
      <p class="links">
        <a href="https://ai.google.dev/gemini-api/docs/api-key" target="_blank" rel="noreferrer">{t("setup.retired.keyLink")}</a>
      </p>
    </li>
  </ol>
</div>

<style>
  .way-out { margin: 12px 0; padding: 12px 14px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface-muted); font-size: 13px; line-height: 1.5; }
  p { margin: 4px 0; }
  ol { display: grid; gap: 10px; margin: 8px 0 0; padding-left: 18px; }
  code { display: block; padding: 6px 8px; border: 1px solid var(--border); border-radius: 6px; background: var(--bg); overflow-wrap: anywhere; user-select: all; }
  .links { display: flex; flex-wrap: wrap; gap: 4px 16px; }
</style>
