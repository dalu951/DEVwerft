<script lang="ts">
  import CheckList from "#lib/components/CheckList.svelte";
  import { late, troubled, type Run } from "#lib/automations";
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import { relativeTime } from "#lib/git";
  import { spentLine } from "#lib/history";
  import { said, t } from "#lib/i18n/index.svelte";

  // Ein Lauf mit Bericht. Der Bericht erscheint nur als Text.
  let { run, open = false, onReview }: { run: Run; open?: boolean; onReview: () => void } = $props();

  const tone = $derived(
    run.status === "done" ? (troubled(run) ? "ui-warn" : "ui-ok") : run.status === "failed" ? "ui-err" : run.status === "interrupted" || run.status === "postponed" ? "ui-warn" : "ui-neutral",
  );
  /** Diese Anlässe benennt DEVwerft selbst, alle anderen kommen von außen. */
  const own = $derived(["product", "care", "trial"].includes(run.cause));
  const facts = $derived(
    [t(`automations.cause.${run.cause}`), late(run) ? t("automations.late") : "", run.again ? t("automations.again") : "", spentLine(run.cost_usd, run.tokens)].filter(Boolean).join(" · "),
  );
</script>

<details class="run" {open}>
  <summary>
    <span class="ui-badge {tone}">{t(`automations.run.${run.status}`)}</span>
    <span>{relativeTime(run.started)}</span>
    <span class="muted">{facts}</span>
  </summary>
  {#if run.subjects.length}
    <p class="muted">{t("automations.subjects")}</p>
    <ul>
      {#each run.subjects as subject, i (i)}<li>{own ? said(subject) : subject}</li>{/each}
      {#if run.more}<li class="muted">{t("automations.more", { count: run.more })}</li>{/if}
    </ul>
  {/if}
  <HiddenNotes items={run.hidden} />
  {#if run.status === "interrupted"}<p>{t("automations.interruptedText")}</p>{/if}
  {#if run.status === "postponed"}<p>{t("automations.postponedText")}</p>{/if}
  {#if run.report}<div class="report">{said(run.report)}</div>{/if}
  {#if run.worktree}
    <div class="changes">
      <strong>{t("automations.files", { count: run.files.length })}</strong>
      <ul class="names">{#each run.files as file (file)}<li>{file}</li>{/each}</ul>
      <button class="secondary" onclick={onReview}>{t("automations.review")}</button>
    </div>
  {/if}
  <CheckList checks={run.checks} />
</details>

<style>
  .run { border-top: 1px solid var(--border-subtle); padding: 8px 0; }
  summary { cursor: pointer; display: flex; flex-wrap: wrap; gap: 4px 10px; align-items: center; }
  summary::before { content: "▸"; color: var(--text-subtle); }
  .run[open] > summary::before { content: "▾"; }
  p { margin: 8px 0 4px; }
  ul { margin: 0; padding-left: 18px; }
  .report { margin: 8px 0; padding: 10px 12px; border-radius: 8px; background: var(--neutral-bg); white-space: pre-wrap; overflow-wrap: anywhere; max-height: 420px; overflow: auto; line-height: 1.5; }
  .changes { display: grid; gap: 6px; justify-items: start; margin: 8px 0; }
  .names { font-family: ui-monospace, monospace; font-size: 12.5px; max-height: 160px; overflow: auto; }
</style>
