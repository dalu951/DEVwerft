<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";

  let {
    progress,
    activity,
  }: {
    progress: { index: number; total: number; label: string };
    activity: string;
  } = $props();

  const completed = $derived(Math.max(0, progress.index - 1));
  const width = $derived(progress.total ? (completed / progress.total) * 100 : 0);
</script>

<section class="card progress" aria-live="polite">
  <div class="row heading">
    <strong>{progress.label}</strong>
    <span class="muted">{t("evals.progressCount", { index: progress.index, total: progress.total })}</span>
  </div>
  <div class="meter" role="progressbar" aria-valuemin="0" aria-valuemax={progress.total} aria-valuenow={completed}>
    <span style={`width: ${width}%`}></span>
  </div>
  {#if activity}<p class="mono small activity">{activity}</p>{/if}
</section>

<style>
  .progress { display: grid; gap: 10px; margin-top: 12px; }
  .heading { justify-content: space-between; }
  .meter { height: 6px; border-radius: 999px; background: var(--neutral-bg); overflow: hidden; }
  .meter span { display: block; height: 100%; background: var(--primary-bg); transition: width 0.3s; }
  .activity { margin: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .small { font-size: 12px; }
</style>
