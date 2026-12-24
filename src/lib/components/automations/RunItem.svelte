<script lang="ts">
  import CheckReasons from "#lib/components/CheckReasons.svelte";
  import { late, troubled, type Run } from "#lib/automations";
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import { relativeTime } from "#lib/git";
  import { spentLine } from "#lib/history";
  import { said, t } from "#lib/i18n/index.svelte";

  // Ein Lauf mit Bericht. Der Bericht erscheint nur als Text.
  let { run, open = false, onReview }: { run: Run; open?: boolean; onReview: () => void } = $props();

  const tone = $derived(
    run.status === "done" ? (troubled(run) ? "ui-warn" : "ui-ok") : run.status === "failed" ? "ui-err" : run.status === "interrupted" ? "ui-warn" : "ui-neutral",
  );
  const facts = $derived(
    [t(`automations.cause.${run.cause}`), late(run) ? t("automations.late") : "", spentLine(run.cost_usd, run.tokens)].filter(Boolean).join(" · "),
  );
  // Die Namen dieser Prüfungen stehen fest in crates/devwerft-core/src/automation/work.rs.
  const checkName = (name: string) => (name === "Secret-Scan" ? t("automations.secretScan") : name === "Weniger Tests als vorher" ? t("automations.fewerTests") : said(name));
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
      {#each run.subjects as subject, i (i)}<li>{subject}</li>{/each}
      {#if run.more}<li class="muted">{t("automations.more", { count: run.more })}</li>{/if}
    </ul>
  {/if}
  <HiddenNotes items={run.hidden} />
  {#if run.status === "interrupted"}<p>{t("automations.interruptedText")}</p>{/if}
  {#if run.report}<div class="report">{run.report}</div>{/if}
  {#if run.worktree}
    <div class="changes">
      <strong>{t("automations.files", { count: run.files.length })}</strong>
      <ul class="names">{#each run.files as file (file)}<li>{file}</li>{/each}</ul>
      <button class="secondary" onclick={onReview}>{t("automations.review")}</button>
    </div>
  {/if}
  {#if run.checks.length}
    <ul class="checks">
      {#each run.checks as check (check.name)}
        <li>{checkName(check.name)}: <span class="ui-badge {check.outcome === 'passed' ? 'ui-ok' : check.outcome === 'unavailable' ? 'ui-neutral' : 'ui-err'}">{t(`automations.check.${check.outcome}`)}</span></li>
      {/each}
    </ul>
    <CheckReasons checks={run.checks} />
  {/if}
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
  .checks { list-style: none; padding: 0; display: flex; flex-wrap: wrap; gap: 6px 16px; font-size: 13px; }
</style>
