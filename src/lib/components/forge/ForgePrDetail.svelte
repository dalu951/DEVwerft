<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import type { MergeMethod, PullRequestDetail } from "#lib/forge";

  let {
    activePr,
    allowRebase,
    busy,
    mergeMethod = $bindable<MergeMethod>("merge"),
    commentBody = $bindable(""),
    onBack,
    onMerge,
    onSendComment,
  }: {
    activePr: PullRequestDetail;
    allowRebase: boolean;
    busy: boolean;
    mergeMethod: MergeMethod;
    commentBody: string;
    onBack: () => void;
    onMerge: () => void;
    onSendComment: () => void;
  } = $props();
</script>

<div class="pr-detail" style="margin-top: 12px">
  <button class="secondary" onclick={onBack}>{t("forges.backToList")}</button>
  <h3 style="margin: 12px 0 4px">#{activePr.pr.number} {activePr.pr.title}</h3>
  <p class="muted" style="margin: 0 0 8px">
    {activePr.pr.head} → {activePr.pr.base} · {activePr.pr.author}
    {#if activePr.mergeable === true} · <span class="badge ok">{t("forges.mergeableYes")}</span>{/if}
    {#if activePr.mergeable === false} · <span class="badge warn">{t("forges.mergeableNo")}</span>{/if}
  </p>
  <pre class="pr-body">{activePr.body || t("forges.noDescription")}</pre>

  {#if activePr.pr.state === "open"}
    <div class="row" style="margin-top: 12px; gap: 8px; flex-wrap: wrap">
      <label class="muted">{t("forges.mergeMethod")}
        <select bind:value={mergeMethod}>
          <option value="merge">{t("forges.mergeMerge")}</option>
          <option value="squash">{t("forges.mergeSquash")}</option>
          {#if allowRebase}<option value="rebase">{t("forges.mergeRebase")}</option>{/if}
        </select>
      </label>
      <button class="primary" onclick={onMerge} disabled={busy}>{t("forges.mergeBtn")}</button>
    </div>
  {/if}

  <h4 style="margin: 16px 0 8px">{t("forges.comments", { n: activePr.comments.length })}</h4>
  <ul class="comment-list">
    {#each activePr.comments as c (c.id)}
      <li>
        <div class="muted" style="font-size: 0.85em">{c.author} · {c.created_at}</div>
        <pre class="comment-body">{c.body}</pre>
      </li>
    {:else}
      <li class="muted">{t("forges.noComments")}</li>
    {/each}
  </ul>
  {#if activePr.comments_truncated}<p class="muted">{t("forges.commentsTruncated")}</p>{/if}
  <div class="form" style="margin-top: 10px">
    <textarea bind:value={commentBody} placeholder={t("forges.commentPlaceholder")} aria-label={t("forges.commentPlaceholder")}></textarea>
    <p style="margin: 0">
      <button class="secondary" onclick={onSendComment} disabled={busy || !commentBody.trim()}>{t("forges.sendComment")}</button>
    </p>
  </div>
</div>

<style>
  .pr-body,
  .comment-body {
    white-space: pre-wrap;
    font-family: inherit;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 10px;
    margin: 6px 0;
  }
  .comment-list {
    list-style: none;
    padding: 0;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
</style>
