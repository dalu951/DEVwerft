<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { cautions, checkpointApi, type Outlook, type ResetEntry, type RewindTarget } from "#lib/checkpoint";
  import type { HarnessKind } from "#lib/harness";
  import { i18n, t } from "#lib/i18n/index.svelte";

  // Zeigt vor dem Zurückgehen, was mit den Dateien geschieht (ADR-0075).
  let {
    historyId,
    target,
    onReset,
    onBranch,
    onClose,
  }: {
    historyId: string | null;
    target: RewindTarget | null;
    onReset: (entry: ResetEntry) => void;
    onBranch: (brief: string, agent: HarnessKind) => void;
    onClose: () => void;
  } = $props();

  let outlook = $state<Outlook | null>(null);
  let error = $state<string | null>(null);
  let way = $state<"reset" | "branch">("reset");
  let alsoFiles = $state(true);
  let busy = $state(false);

  const short = (text: string) => {
    const line = text.split("\n").find((l) => l.trim()) ?? "";
    return line.length > 60 ? `${line.slice(0, 59)}…` : line;
  };
  const task = $derived(target?.task ?? null);
  const label = $derived(task === null ? t("rewind.undoTitle") : t("rewind.title", { task: short(task) }));
  const changes = $derived((outlook?.total ?? 0) > 0);
  const files = $derived(changes && (way === "reset" || alsoFiles));

  $effect(() => {
    const checkpoint = target?.checkpoint;
    outlook = null;
    error = null;
    way = "reset";
    alsoFiles = true;
    if (!checkpoint || !historyId) return;
    let stale = false;
    checkpointApi.outlook(historyId, checkpoint).then(
      (found) => {
        if (stale) return;
        outlook = found;
        if (found.total === 0 && target?.task != null) way = "branch";
      },
      (err) => {
        if (!stale) error = String(err);
      },
    );
    return () => {
      stale = true;
    };
  });

  async function go() {
    if (!target || !historyId) return;
    const { checkpoint } = target;
    busy = true;
    error = null;
    try {
      if (files) onReset(await checkpointApi.restore(historyId, checkpoint));
      if (way === "branch") {
        const { brief, harness } = await checkpointApi.branch(historyId, checkpoint, files, i18n.locale);
        onBranch(brief, harness);
      } else {
        onClose();
      }
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  function close() {
    if (!busy) onClose();
  }
</script>

<Dialog open={target !== null} {label} onClose={close}>
  <h2>{label}</h2>
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if outlook}
    {#if task !== null}
      <div class="ways" role="radiogroup" aria-label={label}>
        <label class:off={!changes}>
          <input type="radio" bind:group={way} value="reset" disabled={busy || !changes} />
          <span><strong>{t("rewind.reset")}</strong><small class="ui-muted">{t(changes ? "rewind.resetHint" : "rewind.same")}</small></span>
        </label>
        <label>
          <input type="radio" bind:group={way} value="branch" disabled={busy} />
          <span><strong>{t("rewind.branch")}</strong><small class="ui-muted">{t("rewind.branchHintShort")}</small></span>
        </label>
        {#if way === "branch" && changes}
          <label class="inner"><input type="checkbox" bind:checked={alsoFiles} disabled={busy} /> <span>{t("rewind.alsoFiles")}</span></label>
        {/if}
      </div>
    {:else if !changes}
      <p>{t("rewind.same")}</p>
    {/if}
    {#if files}
      <h3>{t("rewind.files", { count: outlook.total })}</h3>
      <ul class="files">
        {#each outlook.files as file (file.path)}
          <li><code title={file.path}>{file.path}</code><span class="ui-muted">{t(`rewind.fate.${file.fate}`)}</span></li>
        {/each}
        {#if outlook.total > outlook.files.length}
          <li class="ui-muted">{t("rewind.more", { count: outlook.total - outlook.files.length })}</li>
        {/if}
      </ul>
      {#each cautions(outlook) as caution (caution)}<p class="small"><Pointed text={caution} /></p>{/each}
      <p class="small ui-muted">{t("rewind.safe")}</p>
    {/if}
  {:else if !error}
    <p class="ui-muted" role="status">{t("rewind.looking")}</p>
  {/if}
  <div class="actions">
    {#if outlook && (changes || way === "branch")}
      <button class="ui-btn primary" onclick={go} disabled={busy}>
        {busy ? t("rewind.working") : t(way === "branch" ? "rewind.goBranch" : "rewind.goReset")}
      </button>
    {/if}
    <button class="ui-btn" onclick={close} disabled={busy}>{t("common.cancel")}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 15px; margin: 0 0 12px; overflow-wrap: anywhere; }
  h3 { font-size: 13px; margin: 14px 0 6px; }
  p { line-height: 1.5; margin: 8px 0; }
  .small { font-size: 13px; }
  .ways { display: grid; gap: 8px; }
  .ways label { display: flex; gap: 10px; align-items: baseline; cursor: pointer; }
  .ways label.off { cursor: default; }
  .ways span { display: grid; gap: 2px; line-height: 1.45; }
  .ways strong { font-weight: 500; }
  .ways .inner { padding-left: 24px; }
  .files { list-style: none; margin: 0; padding: 8px 12px; border: 1px solid var(--border); border-radius: 8px; max-height: 180px; overflow-y: auto; font-size: 13px; }
  .files li { display: flex; justify-content: space-between; gap: 12px; padding: 2px 0; }
  .files code { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .files span { white-space: nowrap; }
  .actions { display: flex; gap: 8px; margin-top: 16px; }
  .notice { margin: 10px 0; }
</style>
