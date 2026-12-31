<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import { openInEditor } from "#lib/files.svelte";
  import { takeFocus } from "#lib/focusTrap";
  import { t } from "#lib/i18n/index.svelte";
  import {
    changeLabel,
    lineNumber,
    type ReviewFile,
    type ReviewHunk,
    type ReviewLine,
    type ReviewNote,
  } from "#lib/hunks";
  import type { ReviewDraft } from "#lib/components/review/types";

  let {
    repo,
    file,
    notes,
    draft,
    focus,
    busy,
    getHunkIndex,
    onAccept,
    onReject,
    onStartNote,
    onDraftText,
    onSaveNote,
    onCancelDraft,
    onRemoveNote,
  }: {
    repo: string;
    file: ReviewFile;
    notes: ReviewNote[];
    draft: ReviewDraft | null;
    focus: number;
    busy: boolean;
    getHunkIndex: (filePath: string, hunkId: string) => number;
    onAccept: (file: ReviewFile, hunk: ReviewHunk) => void;
    onReject: (file: ReviewFile, hunk: ReviewHunk) => void;
    onStartNote: (file: ReviewFile, hunk: ReviewHunk, line?: ReviewLine | null) => void;
    onDraftText: (text: string) => void;
    onSaveNote: () => void;
    onCancelDraft: () => void;
    onRemoveNote: (id: string) => void;
  } = $props();

  const indexedHunks = $derived(
    file.hunks.map((hunk) => ({ hunk, index: getHunkIndex(file.path, hunk.id) })),
  );
  const notesFor = (hunk: ReviewHunk) => notes.filter((n) => n.hunk === hunk.id);
  const sign = (line: ReviewLine) => (line.kind === "added" ? "+" : line.kind === "removed" ? "−" : " ");
  const lineKey = (line: ReviewLine, index: number) =>
    `${line.kind}:${line.old_line ?? ""}:${line.new_line ?? ""}:${index}`;
</script>

<section class="file card">
  <div class="file-head">
    <span class="path">{file.path}</span>
    <span class="ui-badge ui-neutral">{changeLabel[file.change]}</span>
    {#if file.change !== "deleted" && !file.binary}
      <button
        class="link small-link"
        onclick={() => openInEditor(repo, file.path, file.hunks[0]?.new_start || 1)}
      >
        {t("hunks.openInEditor")}
      </button>
    {/if}
    <span class="stat">
      <span class="plus">+{file.hunks.reduce((s, h) => s + h.added, 0)}</span>
      <span class="minus">−{file.hunks.reduce((s, h) => s + h.removed, 0)}</span>
    </span>
  </div>

  {#each indexedHunks as { hunk, index } (hunk.id)}
    <div class={["hunk", { focused: index === focus }]} id="hunk-{index}">
      {#if !file.whole_file}
        <div class="hunk-head">
          <span>{t("hunks.line", { line: hunk.new_start })}</span>
          {#if hunk.section}<span class="section">{hunk.section}</span>{/if}
          {#if file.change !== "deleted" && !file.binary}
            <button
              class="link small-link hunk-open"
              onclick={() => openInEditor(repo, file.path, hunk.new_start || 1)}
            >
              {t("hunks.openInEditor")}
            </button>
          {/if}
        </div>
      {/if}
      {#if file.binary}
        <p class="muted binary">{t("hunks.binary")}</p>
      {:else}
        <div class="lines" role="group" aria-label={t("hunks.changesIn", { path: file.path })}>
          {#each hunk.lines as line, i (lineKey(line, i))}
            <button
              class={["line", line.kind, { picked: draft?.hunk === hunk.id && draft.line === lineNumber(line) && draft.excerpt === line.text }]}
              title={t("hunks.commentLineTitle")}
              onclick={() => onStartNote(file, hunk, line)}
            >
              <span class="no">{line.old_line ?? ""}</span>
              <span class="no">{line.new_line ?? ""}</span>
              <span class="sign">{sign(line)}</span>
              <span class="code">{line.text || " "}</span>
            </button>
          {/each}
        </div>
      {/if}

      {#each notesFor(hunk) as note (note.id)}
        <div class="note">
          <div>
            {#if note.line}<span class="muted">{t("hunks.line", { line: note.line })}</span>{/if}
            <p>{note.text}</p>
          </div>
          <button class="link" onclick={() => onRemoveNote(note.id)} disabled={busy}>{t("common.remove")}</button>
        </div>
      {/each}

      {#if draft?.hunk === hunk.id}
        <div class="composer">
          <span class="muted">
            {draft.line ? t("hunks.commentLine", { line: draft.line }) : t("hunks.commentHunk")}
            {#if draft.excerpt}<code>{draft.excerpt.trim()}</code>{/if}
          </span>
          <Dictate bind:value={() => draft.text, onDraftText}>
            <textarea
              {@attach takeFocus}
              placeholder={t("hunks.commentPlaceholder")}
              bind:value={() => draft.text, onDraftText}
              onkeydown={(e) => {
                if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) onSaveNote();
                if (e.key === "Escape") onCancelDraft();
              }}
            ></textarea>
          </Dictate>
          <div class="composer-actions">
            <button class="secondary" onclick={onCancelDraft}>{t("common.cancel")}</button>
            <button class="primary" onclick={onSaveNote} disabled={busy || !draft.text.trim()}>{t("hunks.saveComment")}</button>
          </div>
        </div>
      {/if}

      <div class="hunk-actions">
        <button class="ui-btn accept" onclick={() => onAccept(file, hunk)} disabled={busy}>{t("hunks.accept")}</button>
        <button class="ui-btn reject" onclick={() => onReject(file, hunk)} disabled={busy}>{t("hunks.reject")}</button>
        <button class="ui-btn" onclick={() => onStartNote(file, hunk)} disabled={busy}>{t("hunks.comment")}</button>
        <span class="hint muted">+{hunk.added} −{hunk.removed}</span>
      </div>
    </div>
  {/each}
</section>

<style>
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; font-size: 13px; }
  .link:disabled { opacity: .5; cursor: default; }
  .small-link { font-size: 12px; white-space: nowrap; }
  .hunk-open { margin-left: auto; font-family: inherit; }
  .file { padding: 0; overflow: hidden; margin-bottom: 16px; }
  .file-head { display: flex; align-items: center; gap: 10px; padding: 12px 16px; border-bottom: 1px solid var(--border); background: var(--bg); }
  .path { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 0 1 auto; }
  .stat { font-family: ui-monospace, monospace; font-size: 12px; margin-left: auto; }
  .plus { color: var(--ok-fg); }
  .minus { color: var(--err-fg); }
  .hunk { border-left: 3px solid transparent; }
  .hunk + .hunk { border-top: 1px solid var(--border); }
  .hunk.focused { border-left-color: var(--accent); }
  .hunk-head { display: flex; gap: 12px; align-items: center; padding: 6px 16px; font-size: 12px; color: var(--diff-hunk-fg); background: var(--diff-hunk-bg); font-family: ui-monospace, monospace; }
  .section { color: var(--text-soft); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lines { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; line-height: 1.55; overflow-x: auto; padding: 4px 0; }
  .line { all: unset; display: grid; grid-template-columns: 44px 44px 18px 1fr; width: 100%; box-sizing: border-box; cursor: pointer; }
  .line:hover .no { color: var(--accent); }
  .line.added { background: color-mix(in srgb, var(--diff-add-bg) 55%, var(--surface)); }
  .line.added .sign, .line.added .code { background: var(--diff-add-bg); }
  .line.removed { background: color-mix(in srgb, var(--diff-del-bg) 55%, var(--surface)); }
  .line.removed .sign, .line.removed .code { background: var(--diff-del-bg); }
  .line.picked { outline: 2px solid var(--accent); outline-offset: -2px; }
  .no { text-align: right; padding-right: 8px; color: var(--text-subtle); user-select: none; }
  .sign { text-align: center; color: var(--text-muted); user-select: none; }
  .code { white-space: pre; padding-right: 16px; }
  .binary { padding: 12px 16px; margin: 0; }
  .note { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; margin: 8px 16px; padding: 10px 12px; border-radius: 8px; background: var(--warn-bg); border: 1px solid color-mix(in srgb, var(--warn-fg) 30%, var(--warn-bg)); }
  .note p { margin: 2px 0 0; white-space: pre-wrap; }
  .note .muted { font-size: 12px; }
  .composer { margin: 8px 16px; display: grid; gap: 8px; }
  .composer code { margin-left: 6px; font-size: 12px; background: var(--neutral-bg); padding: 1px 6px; border-radius: 4px; }
  .composer-actions { display: flex; justify-content: flex-end; gap: 8px; }
  .hunk-actions { display: flex; align-items: center; gap: 8px; padding: 10px 16px 14px; }
  .hunk-actions .hint { margin-left: auto; font-size: 12px; font-family: ui-monospace, monospace; }
  .ui-btn { font-size: 13px; padding: 5px 12px; }
  .ui-btn.accept { background: var(--lane-2); border-color: var(--lane-2); color: var(--primary-fg); }
  .ui-btn.reject:hover:not(:disabled) { border-color: var(--err-fg); color: var(--err-fg); }
</style>
