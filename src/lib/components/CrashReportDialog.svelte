<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { crashReport } from "#lib/crashReport.svelte";
  import { diagnosticsApi, reportText } from "#lib/diagnostics";
  import { t } from "#lib/i18n/index.svelte";

  // Zeigt den Fehlerbericht. Nichts verlässt den Rechner ohne Klick (ADR-0055).
  const report = $derived(crashReport.report);
  const title = $derived(t(report?.pending ? "diagnostics.crashed" : "diagnostics.title"));

  let text = $state("");
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    text = report ? reportText(report) : "";
    message = null;
    error = null;
  });

  async function copy(): Promise<boolean> {
    error = null;
    message = null;
    try {
      await navigator.clipboard.writeText(text);
      message = t("diagnostics.copied");
      return true;
    } catch {
      error = t("diagnostics.copyFailed");
      return false;
    }
  }

  async function openIssue() {
    const copied = await copy();
    try {
      await diagnosticsApi.openIssue();
      if (copied) message = t("diagnostics.issueOpened");
    } catch (err) {
      error = String(err);
    }
  }
</script>

<Dialog open={report !== null} label={title} wide onClose={() => crashReport.close()}>
  <h2>{title}</h2>
  {#if report?.pending}<p>{t("diagnostics.crashedText")}</p>{/if}
  <p class="ui-muted">{t("diagnostics.privacy")}</p>
  <textarea class="ui-input" aria-label={t("diagnostics.label")} rows="14" spellcheck="false" bind:value={text}></textarea>
  <div aria-live="polite">
    {#if message}<p class="ui-muted">{message}</p>{/if}
    {#if error}<p class="err" role="alert"><Pointed text={error} /></p>{/if}
  </div>
  <div class="actions">
    <button class="ui-btn primary" onclick={openIssue}>{t("diagnostics.issue")}</button>
    <button class="ui-btn" onclick={copy}>{t("diagnostics.copy")}</button>
    <button class="ui-btn" onclick={() => crashReport.close()}>{t("diagnostics.close")}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 16px; margin: 0 0 8px; }
  p { margin: 0 0 8px; line-height: 1.55; }
  textarea { width: 100%; box-sizing: border-box; margin: 4px 0 8px; font-family: ui-monospace, monospace; font-size: 12px; line-height: 1.5; resize: vertical; }
  .err { color: var(--err-fg); }
  .actions { display: flex; gap: 10px; flex-wrap: wrap; margin-top: 8px; }
</style>
