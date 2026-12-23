<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { trustApi, trustQuestion, type TrustReport } from "#lib/trust.svelte";

  // Sagt, wenn Agenten auf eine Freigabe warten (ADR-0051), auch die im Hintergrund.
  let { project }: { project: string } = $props();
  let report = $state<TrustReport | null>(null);

  $effect(() => {
    void trustQuestion.approvals;
    const path = project;
    let stale = false;
    const load = () =>
      trustApi.report(path).then(
        (r) => {
          if (!stale) report = r;
        },
        () => {
          if (!stale) report = null;
        },
      );
    report = null;
    void load();
    const timer = setInterval(load, 30_000);
    window.addEventListener("focus", load);
    return () => {
      stale = true;
      clearInterval(timer);
      window.removeEventListener("focus", load);
    };
  });
</script>

{#if report?.open.length}
  <div class="hint ui-warn" role="status">
    <span>{t("trust.hint", { count: report.open.length })}</span>
    <button class="ui-btn" onclick={() => report && trustQuestion.ask(project, report)}>{t("trust.look")}</button>
  </div>
{/if}

<style>
  .hint { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; border-radius: 10px; padding: 10px 14px; margin: 12px 0; font-size: 14px; }
</style>
