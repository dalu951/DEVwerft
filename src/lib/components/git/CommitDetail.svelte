<script lang="ts">
  import { openInEditor } from "#lib/files.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { diffLineClass, kindLabel, relativeTime, type CommitDetail } from "#lib/git";

  let {
    repo,
    root,
    detail,
    busy = false,
    onCherryPick,
    onClose,
  }: {
    repo: string;
    root: string;
    detail: CommitDetail;
    busy?: boolean;
    onCherryPick?: (sha: string) => void;
    onClose: () => void;
  } = $props();

  const diffLines = $derived(detail.diff ? detail.diff.split("\n") : []);

  function openFile(path: string) {
    openInEditor(repo, `${root.replace(/\/$/, "")}/${path}`, 1);
  }
</script>

<section class="card detail" aria-label={t("git.commitDetail")}>
  <div class="detail-head">
    <div>
      <div class="title-row">
        <span class="sha">{detail.id.slice(0, 7)}</span>
        <strong>{detail.summary}</strong>
      </div>
      <p class="muted small">{detail.author}{detail.email ? ` <${detail.email}>` : ""} · {relativeTime(detail.time)}</p>
    </div>
    <div class="row">
      {#if onCherryPick}
        <button class="secondary" onclick={() => onCherryPick(detail.id)} disabled={busy}>{t("git.cherryPick")}</button>
      {/if}
      <button class="secondary" onclick={onClose}>{t("common.cancel")}</button>
    </div>
  </div>
  {#if detail.body}
    <p class="body">{detail.body}</p>
  {/if}
  {#if detail.files.length}
    <ul class="changed-files">
      {#each detail.files as file (file.path)}
        <li>
          <button class="file-btn" onclick={() => openFile(file.path)}>
            <span class="mono">{file.path}</span>
            <span class="kind">{kindLabel[file.kind]}</span>
            <span class="stat">
              {#if file.additions}<span class="plus">+{file.additions}</span>{/if}
              {#if file.deletions}<span class="minus">-{file.deletions}</span>{/if}
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if detail.truncated}
    <p class="muted small truncated">{t("git.diffTruncated")}</p>
  {/if}
  {#if diffLines.length}
    <pre class="diff">{#each diffLines as line, index (index)}<span class={diffLineClass(line)}>{line || " "}</span>{/each}</pre>
  {/if}
</section>

<style>
  .detail { margin-top: 12px; padding: 0; overflow: hidden; }
  .detail-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; padding: 14px 16px; border-bottom: 1px solid #f4f4f5; }
  .title-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .sha { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--text-muted); }
  .small { font-size: 12px; margin: 4px 0 0; }
  .body { margin: 0; padding: 10px 16px; white-space: pre-wrap; border-bottom: 1px solid #f4f4f5; font-size: 13px; }
  .changed-files { list-style: none; margin: 0; padding: 6px 12px; border-bottom: 1px solid #f4f4f5; display: grid; gap: 2px; }
  .changed-files li { display: flex; }
  .changed-files .file-btn { padding: 4px 6px; border-radius: 6px; }
  .changed-files .file-btn:hover { background: #f4f4f5; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; flex: 1; text-align: left; }
  .kind { font-size: 11px; color: var(--text-muted); }
  .stat { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; display: flex; gap: 6px; }
  .plus { color: var(--ok-fg); }
  .minus { color: var(--err-fg); }
  .truncated { padding: 8px 16px 0; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .detail-head, :global(:root:not([data-theme="light"])) .body, :global(:root:not([data-theme="light"])) .changed-files { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .changed-files .file-btn:hover { background: #27272a; }
    :global(:root:not([data-theme="light"])) .plus { color: #4ade80; }
    :global(:root:not([data-theme="light"])) .minus { color: #f87171; }
  }
  :global(:root[data-theme="dark"]) .detail-head, :global(:root[data-theme="dark"]) .body, :global(:root[data-theme="dark"]) .changed-files { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .changed-files .file-btn:hover { background: #27272a; }
  :global(:root[data-theme="dark"]) .plus { color: #4ade80; }
  :global(:root[data-theme="dark"]) .minus { color: #f87171; }
</style>
