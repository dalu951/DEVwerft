<script lang="ts">
  import {
    changeLabel,
    countHunks,
    lineNumber,
    hunks,
    type RejectUndo,
    type ReviewFile,
    type ReviewHunk,
    type ReviewLine,
    type ReviewNote,
  } from "$lib/hunks";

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
  let showAccepted = $state(false);
  let focus = $state(0);

  /** Offenes Kommentarfeld: zu einem Abschnitt, optional zu einer Zeile. */
  let draft = $state<{ path: string; hunk: string; line: number | null; excerpt: string; text: string } | null>(null);

  const openCount = $derived(countHunks(open));
  const acceptedCount = $derived(countHunks(accepted));
  const total = $derived(openCount + acceptedCount);
  const flat = $derived(open.flatMap((f) => f.hunks.map((h) => ({ file: f, hunk: h }))));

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
  }

  const hunkLabel = (file: ReviewFile, hunk: ReviewHunk) =>
    file.whole_file ? file.path : `${file.path}${hunk.section ? ` · ${hunk.section}` : ""}`;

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
      lastReject = { undo, label: file.whole_file ? `Änderung an ${file.path}` : `Abschnitt in ${file.path}` };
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

  const notesFor = (hunk: ReviewHunk) => notes.filter((n) => n.hunk === hunk.id);
  const sign = (line: ReviewLine) => (line.kind === "added" ? "+" : line.kind === "removed" ? "−" : " ");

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
    <h1>Änderungen prüfen</h1>
    <p class="muted lead">Was ein Agent geändert hat, Abschnitt für Abschnitt. Angenommenes landet im nächsten Commit.</p>
  </div>
  <button class="secondary" onclick={() => run(refresh)} disabled={busy}>Aktualisieren</button>
</header>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if lastReject}
  <div class="notice undo" role="status">
    <span>{lastReject.label} abgelehnt und zurückgesetzt.</span>
    <button class="link" onclick={undoReject} disabled={busy}>Rückgängig</button>
  </div>
{/if}

{#if loaded}
  <section class="summary card">
    <div class="progress">
      <div class="numbers">
        <strong>{acceptedCount} von {total}</strong>
        <span class="muted">Abschnitten angenommen</span>
      </div>
      <div class="bar" aria-hidden="true"><span style="width: {total ? (acceptedCount / total) * 100 : 0}%"></span></div>
    </div>
    <div class="actions">
      {#if openCount > 1}
        <button class="secondary" onclick={acceptAll} disabled={busy}>Alle annehmen</button>
      {/if}
      {#if notes.length}
        <button class="primary" onclick={sendToAgent} disabled={busy}>
          Rückmeldung an den Agenten ({notes.length})
        </button>
      {:else if acceptedCount && !openCount}
        <button class="primary" onclick={onCommit}>Zum Commit</button>
      {/if}
    </div>
  </section>

  {#if !open.length}
    <section class="card empty">
      <p><strong>{acceptedCount ? "Alles geprüft" : "Keine offenen Änderungen"}</strong></p>
      <p class="muted">
        {acceptedCount
          ? "Die angenommenen Abschnitte liegen bereit für den Commit."
          : "Sobald ein Agent in diesem Projekt etwas ändert, prüfst du es hier."}
      </p>
    </section>
  {:else}
    <p class="muted keys">Tastatur: <kbd>j</kbd> <kbd>k</kbd> wechseln, <kbd>a</kbd> annehmen, <kbd>r</kbd> ablehnen, <kbd>c</kbd> kommentieren</p>
  {/if}

  {#each open as file (file.path)}
    <section class="file card">
      <div class="file-head">
        <span class="path">{file.path}</span>
        <span class="ui-badge ui-neutral">{changeLabel[file.change]}</span>
        <span class="stat">
          <span class="plus">+{file.hunks.reduce((s, h) => s + h.added, 0)}</span>
          <span class="minus">−{file.hunks.reduce((s, h) => s + h.removed, 0)}</span>
        </span>
      </div>

      {#each file.hunks as hunk (hunk.id)}
        {@const index = flat.findIndex((x) => x.hunk.id === hunk.id && x.file.path === file.path)}
        <div class="hunk" class:focused={index === focus} id="hunk-{index}">
          {#if !file.whole_file}
            <div class="hunk-head">
              <span>Zeile {hunk.new_start}</span>
              {#if hunk.section}<span class="section">{hunk.section}</span>{/if}
            </div>
          {/if}
          {#if file.binary}
            <p class="muted binary">Binärdatei, nur als Ganzes prüfbar.</p>
          {:else}
            <div class="lines" role="table" aria-label="Änderungen in {file.path}">
              {#each hunk.lines as line}
                <button
                  class="line {line.kind}"
                  class:picked={draft?.hunk === hunk.id && draft.line === lineNumber(line) && draft.excerpt === line.text}
                  title="Diese Zeile kommentieren"
                  onclick={() => startNote(file, hunk, line)}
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
                {#if note.line}<span class="muted">Zeile {note.line}</span>{/if}
                <p>{note.text}</p>
              </div>
              <button class="link" onclick={() => removeNote(note.id)} disabled={busy}>Entfernen</button>
            </div>
          {/each}

          {#if draft?.hunk === hunk.id}
            <div class="composer">
              <span class="muted">
                {draft.line ? `Kommentar zu Zeile ${draft.line}` : "Kommentar zum Abschnitt"}
                {#if draft.excerpt}<code>{draft.excerpt.trim()}</code>{/if}
              </span>
              <!-- svelte-ignore a11y_autofocus -->
              <textarea
                autofocus
                placeholder="Was soll der Agent hier anders machen?"
                bind:value={draft.text}
                onkeydown={(e) => {
                  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) saveNote();
                  if (e.key === "Escape") draft = null;
                }}
              ></textarea>
              <div class="composer-actions">
                <button class="secondary" onclick={() => (draft = null)}>Abbrechen</button>
                <button class="primary" onclick={saveNote} disabled={busy || !draft.text.trim()}>Kommentar speichern</button>
              </div>
            </div>
          {/if}

          <div class="hunk-actions">
            <button class="ui-btn accept" onclick={() => accept(file, hunk)} disabled={busy}>✓ Annehmen</button>
            <button class="ui-btn reject" onclick={() => reject(file, hunk)} disabled={busy}>✕ Ablehnen</button>
            <button class="ui-btn" onclick={() => startNote(file, hunk)} disabled={busy}>Kommentieren</button>
            <span class="hint muted">+{hunk.added} −{hunk.removed}</span>
          </div>
        </div>
      {/each}
    </section>
  {/each}

  {@const loose = notes.filter((n) => !flat.some((x) => x.hunk.id === n.hunk))}
  {#if loose.length}
    <h2>Weitere Kommentare</h2>
    <section class="card plain">
      {#each loose as note (note.id)}
        <div class="note">
          <div>
            <span class="muted">{note.path}{note.line ? `, Zeile ${note.line}` : ""}</span>
            <p>{note.text}</p>
          </div>
          <button class="link" onclick={() => removeNote(note.id)} disabled={busy}>Entfernen</button>
        </div>
      {/each}
    </section>
  {/if}

  {#if acceptedCount}
    <h2>
      <button class="toggle" onclick={() => (showAccepted = !showAccepted)} aria-expanded={showAccepted}>
        {showAccepted ? "▾" : "▸"} Angenommen ({acceptedCount})
      </button>
    </h2>
    {#if showAccepted}
      <section class="card plain">
        <ul class="accepted">
          {#each accepted as file (file.path)}
            {#each file.hunks as hunk (hunk.id)}
              <li>
                <span class="path">{hunkLabel(file, hunk)}</span>
                <span class="stat"><span class="plus">+{hunk.added}</span> <span class="minus">−{hunk.removed}</span></span>
                <button class="link" onclick={() => unaccept(file, hunk)} disabled={busy}>Zurücknehmen</button>
              </li>
            {/each}
          {/each}
        </ul>
      </section>
    {/if}
  {/if}
{/if}

<style>
  header { align-items: flex-start; }
  .lead { margin: -8px 0 20px; }
  .summary { display: flex; align-items: center; justify-content: space-between; gap: 24px; padding: 16px 20px; margin-bottom: 16px; position: sticky; top: 0; z-index: 5; }
  .progress { flex: 1; max-width: 420px; }
  .numbers { display: flex; gap: 6px; align-items: baseline; margin-bottom: 8px; }
  .bar { height: 6px; border-radius: 999px; background: #f4f4f5; overflow: hidden; }
  .bar span { display: block; height: 100%; background: #16a34a; border-radius: 999px; transition: width .2s; }
  .actions { display: flex; gap: 8px; }
  .keys { font-size: 12px; margin: 0 0 12px; }
  kbd { font-family: ui-monospace, monospace; font-size: 11px; border: 1px solid #e4e4e7; border-bottom-width: 2px; border-radius: 4px; padding: 0 5px; background: #fff; }
  .notice.undo { display: flex; justify-content: space-between; align-items: center; background: #18181b; color: #fafafa; }
  .notice.undo .link { color: #93c5fd; }
  .link { all: unset; cursor: pointer; color: #2563eb; font-weight: 500; font-size: 13px; }
  .link:disabled { opacity: .5; cursor: default; }
  .file { padding: 0; overflow: hidden; margin-bottom: 16px; }
  .file-head { display: flex; align-items: center; gap: 10px; padding: 12px 16px; border-bottom: 1px solid #e4e4e7; background: #fafafa; }
  .path { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .file-head .path { flex: 0 1 auto; }
  .stat { font-family: ui-monospace, monospace; font-size: 12px; margin-left: auto; }
  .plus { color: #16a34a; }
  .minus { color: #dc2626; }
  .hunk { border-left: 3px solid transparent; }
  .hunk + .hunk { border-top: 1px solid #e4e4e7; }
  .hunk.focused { border-left-color: #2563eb; }
  .hunk-head { display: flex; gap: 12px; padding: 6px 16px; font-size: 12px; color: #2563eb; background: #eff6ff; font-family: ui-monospace, monospace; }
  .section { color: #52525b; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lines { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; line-height: 1.55; overflow-x: auto; padding: 4px 0; }
  .line { all: unset; display: grid; grid-template-columns: 44px 44px 18px 1fr; width: 100%; box-sizing: border-box; cursor: pointer; }
  .line:hover .no { color: #2563eb; }
  .line.added { background: #f0fdf4; }
  .line.added .sign, .line.added .code { background: #dcfce7; }
  .line.removed { background: #fef2f2; }
  .line.removed .sign, .line.removed .code { background: #fee2e2; }
  .line.picked { outline: 2px solid #2563eb; outline-offset: -2px; }
  .no { text-align: right; padding-right: 8px; color: #a1a1aa; user-select: none; }
  .sign { text-align: center; color: #71717a; user-select: none; }
  .code { white-space: pre; padding-right: 16px; }
  .binary { padding: 12px 16px; margin: 0; }
  .note { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; margin: 8px 16px; padding: 10px 12px; border-radius: 8px; background: #fefce8; border: 1px solid #fde68a; }
  .note p { margin: 2px 0 0; white-space: pre-wrap; }
  .note .muted { font-size: 12px; }
  .plain .note { margin: 8px 0; }
  .composer { margin: 8px 16px; display: grid; gap: 8px; }
  .composer code { margin-left: 6px; font-size: 12px; background: #f4f4f5; padding: 1px 6px; border-radius: 4px; }
  .composer-actions { display: flex; justify-content: flex-end; gap: 8px; }
  .hunk-actions { display: flex; align-items: center; gap: 8px; padding: 10px 16px 14px; }
  .hunk-actions .hint { margin-left: auto; font-size: 12px; font-family: ui-monospace, monospace; }
  .ui-btn { font-size: 13px; padding: 5px 12px; }
  .ui-btn.accept { background: #16a34a; border-color: #16a34a; color: #fff; }
  .ui-btn.reject:hover:not(:disabled) { border-color: #dc2626; color: #dc2626; }
  .toggle { all: unset; cursor: pointer; }
  ul.accepted { list-style: none; margin: 0; padding: 0; }
  ul.accepted li { display: flex; align-items: center; gap: 12px; padding: 8px 0; border-bottom: 1px solid #f4f4f5; }
  ul.accepted li:last-child { border-bottom: 0; }
  ul.accepted .path { font-weight: 500; }
  ul.accepted .stat { margin-left: auto; }
  @media (prefers-color-scheme: dark) {
    .file-head { background: #18181b; border-color: #27272a; }
    .bar { background: #27272a; }
    .hunk + .hunk { border-color: #27272a; }
    .hunk-head { background: #172554; color: #93c5fd; }
    .line.added { background: #052e16; }
    .line.added .sign, .line.added .code { background: #14532d; }
    .line.removed { background: #450a0a; }
    .line.removed .sign, .line.removed .code { background: #7f1d1d; }
    .note { background: #422006; border-color: #713f12; }
    kbd, .composer code { background: #27272a; border-color: #3f3f46; }
    ul.accepted li { border-color: #27272a; }
  }
</style>
