<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import ProofPanel from "#lib/components/proof/ProofPanel.svelte";
  import ReviewSummary from "#lib/components/review/ReviewSummary.svelte";
  import ReviewFileCard from "#lib/components/review/ReviewFileCard.svelte";
  import ReviewLooseNotes from "#lib/components/review/ReviewLooseNotes.svelte";
  import ReviewAcceptedList from "#lib/components/review/ReviewAcceptedList.svelte";
  import type { ReviewDraft } from "#lib/components/review/types";
  import { t } from "#lib/i18n/index.svelte";
  import {
    countHunks,
    lineNumber,
    hunks,
    type RejectUndo,
    type ReviewFile,
    type ReviewHunk,
    type ReviewLine,
    type ReviewNote,
  } from "#lib/hunks";

  // Der Ordner kommt aus dem gewählten Projekt (ADR-0016).
  let {
    repo,
    onSendToAgent,
    onCommit,
  }: { repo: string; onSendToAgent: (prompt: string) => void; onCommit: () => void } = $props();

  let open = $state<ReviewFile[]>([]);
  let accepted = $state<ReviewFile[]>([]);
  let notes = $state<ReviewNote[]>([]);
  let loaded = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let lastReject = $state<{ undo: RejectUndo; label: string } | null>(null);
  let focus = $state(0);
  /** Zählt hoch, sobald sich die Dateien geändert haben können. */
  let version = $state(0);

  /** Offenes Kommentarfeld: zu einem Abschnitt, optional zu einer Zeile. */
  let draft = $state<ReviewDraft | null>(null);

  const openCount = $derived(countHunks(open));
  const acceptedCount = $derived(countHunks(accepted));
  const flat = $derived(open.flatMap((f) => f.hunks.map((h) => ({ file: f, hunk: h }))));
  const looseNotes = $derived(notes.filter((n) => !flat.some((x) => x.hunk.id === n.hunk)));

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
      await refresh().catch(() => {});
    } finally {
      busy = false;
    }
  }

  async function refresh() {
    [open, accepted, notes] = await Promise.all([
      hunks.list(repo, "open"),
      hunks.list(repo, "accepted"),
      hunks.notes(repo),
    ]);
    focus = Math.min(focus, Math.max(0, countHunks(open) - 1));
    loaded = true;
    version += 1;
  }

  function getHunkIndex(filePath: string, hunkId: string): number {
    return flat.findIndex((x) => x.file.path === filePath && x.hunk.id === hunkId);
  }

  function accept(file: ReviewFile, hunk: ReviewHunk) {
    run(async () => {
      await hunks.accept(repo, file.path, hunk.id);
      lastReject = null;
      await refresh();
    });
  }

  function reject(file: ReviewFile, hunk: ReviewHunk) {
    run(async () => {
      const undo = await hunks.reject(repo, file.path, hunk.id);
      lastReject = {
        undo,
        label: file.whole_file
          ? t("hunks.undoFile", { path: file.path })
          : t("hunks.undoHunk", { path: file.path }),
      };
      await refresh();
    });
  }

  function undoReject() {
    const last = lastReject;
    if (!last) return;
    run(async () => {
      await hunks.undoReject(repo, last.undo);
      lastReject = null;
      await refresh();
    });
  }

  function unaccept(file: ReviewFile, hunk: ReviewHunk) {
    run(async () => {
      await hunks.unaccept(repo, file.path, hunk.id);
      await refresh();
    });
  }

  function acceptAll() {
    run(async () => {
      // Die Kennungen hängen nur am Inhalt und bleiben beim Annehmen gültig.
      for (const file of open) {
        for (const hunk of file.hunks) {
          await hunks.accept(repo, file.path, hunk.id);
          if (file.whole_file) break;
        }
      }
      lastReject = null;
      await refresh();
    });
  }

  function startNote(file: ReviewFile, hunk: ReviewHunk, line: ReviewLine | null = null) {
    const first = hunk.lines.find((l) => l.kind !== "context");
    const picked = line ?? first ?? null;
    draft = {
      path: file.path,
      hunk: hunk.id,
      line: picked ? lineNumber(picked) : null,
      excerpt: line ? line.text : "",
      text: draft?.hunk === hunk.id ? draft.text : "",
    };
  }

  function updateDraftText(text: string) {
    if (draft) draft.text = text;
  }

  function saveNote() {
    const d = draft;
    if (!d || !d.text.trim()) return;
    run(async () => {
      await hunks.addNote(repo, { path: d.path, hunk: d.hunk, line: d.line, excerpt: d.excerpt, text: d.text });
      draft = null;
      notes = await hunks.notes(repo);
    });
  }

  function removeNote(id: string) {
    run(async () => {
      await hunks.removeNote(repo, id);
      notes = await hunks.notes(repo);
    });
  }

  function sendToAgent() {
    run(async () => {
      const prompt = await hunks.takeFeedback(repo);
      notes = [];
      if (prompt) onSendToAgent(prompt);
    });
  }

  /** Tastatur: j/k wechseln, a annimmt, r lehnt ab, c kommentiert. */
  function onKey(event: KeyboardEvent) {
    const target = event.target as HTMLElement | null;
    if (busy || event.ctrlKey || event.metaKey || event.altKey) return;
    if (target && ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)) return;
    const current = flat[focus];
    if (event.key === "j") focus = Math.min(focus + 1, flat.length - 1);
    else if (event.key === "k") focus = Math.max(focus - 1, 0);
    else if (!current) return;
    else if (event.key === "a") accept(current.file, current.hunk);
    else if (event.key === "r") reject(current.file, current.hunk);
    else if (event.key === "c") startNote(current.file, current.hunk);
    else return;
    event.preventDefault();
    document.getElementById(`hunk-${focus}`)?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }

  run(refresh);
</script>

<svelte:window onkeydown={onKey} />

<header>
  <div>
    <h1>{t("hunks.title")}</h1>
    <p class="muted lead">{t("hunks.lead")}</p>
  </div>
  <button class="secondary" onclick={() => run(refresh)} disabled={busy}>{t("common.refresh")}</button>
</header>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if lastReject}
  <div class="notice undo" role="status">
    <span>{t("hunks.rejectedNotice", { label: lastReject.label })}</span>
    <button class="link" onclick={undoReject} disabled={busy}>{t("hunks.undo")}</button>
  </div>
{/if}

{#if loaded}
  <ReviewSummary
    {acceptedCount}
    {openCount}
    notesCount={notes.length}
    {busy}
    onAcceptAll={acceptAll}
    onSendToAgent={sendToAgent}
    {onCommit}
  />

  <ProofPanel project={repo} {version} {onSendToAgent} />

  {#if !open.length}
    <section class="card empty">
      <p><strong>{acceptedCount ? t("hunks.allReviewed") : t("hunks.noChanges")}</strong></p>
      <p class="muted">{acceptedCount ? t("hunks.allReviewedHint") : t("hunks.noChangesHint")}</p>
    </section>
  {:else}
    <p class="muted keys">
      {t("hunks.keysPrefix")} <kbd>j</kbd> <kbd>k</kbd> {t("hunks.keyMove")}, <kbd>a</kbd> {t("hunks.keyAccept")},
      <kbd>r</kbd> {t("hunks.keyReject")}, <kbd>c</kbd> {t("hunks.keyComment")}
    </p>
  {/if}

  {#each open as file (file.path)}
    <ReviewFileCard
      {repo}
      {file}
      {notes}
      draft={draft?.path === file.path ? draft : null}
      {focus}
      {busy}
      {getHunkIndex}
      onAccept={accept}
      onReject={reject}
      onStartNote={startNote}
      onDraftText={updateDraftText}
      onSaveNote={saveNote}
      onCancelDraft={() => (draft = null)}
      onRemoveNote={removeNote}
    />
  {/each}

  <ReviewLooseNotes notes={looseNotes} {busy} onRemoveNote={removeNote} />

  <ReviewAcceptedList {accepted} {acceptedCount} {busy} onUnaccept={unaccept} />
{/if}

<style>
  header { align-items: flex-start; }
  .lead { margin: -8px 0 20px; }
  .keys { font-size: 12px; margin: 0 0 12px; }
  kbd { font-family: ui-monospace, monospace; font-size: 11px; border: 1px solid var(--border); border-bottom-width: 2px; border-radius: 4px; padding: 0 5px; background: var(--surface); }
  .notice.undo { display: flex; justify-content: space-between; align-items: center; background: var(--primary-bg); color: var(--primary-fg); }
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; font-size: 13px; }
  .link:disabled { opacity: .5; cursor: default; }
  .notice.undo .link { color: inherit; text-decoration: underline; }
</style>
