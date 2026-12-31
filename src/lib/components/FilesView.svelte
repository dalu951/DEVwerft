<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import type { EditorState } from "@codemirror/state";
  import {
    editorPrefs,
    editors,
    filesApi,
    fileName,
    formatSize,
    isImagePath,
    isMarkdownPath,
    parentDir,
    parseFileError,
    type Entry,
    type ImagePreview,
    type Tab,
  } from "#lib/files.svelte";
  import { git, type ChangeKind } from "#lib/git";
  import { t } from "#lib/i18n/index.svelte";
  import { blameNotes, insight } from "#lib/insight";
  import CodeEditor from "./files/CodeEditor.svelte";
  import EditorStatus from "./files/EditorStatus.svelte";
  import EditorTabs from "./files/EditorTabs.svelte";
  import EditorToolbar from "./files/EditorToolbar.svelte";
  import FileHistory from "./files/FileHistory.svelte";
  import FileTree from "./files/FileTree.svelte";
  import MarkdownPreview from "./files/MarkdownPreview.svelte";
  import QuickOpen from "./files/QuickOpen.svelte";
  import SearchPanel from "./files/SearchPanel.svelte";
  import { createState, detectIndent, languageFor, prefersDark } from "./files/codemirror";

  // Der Ordner kommt aus dem gewählten Projekt (ADR-0016); die Ansicht wird je Projekt neu gebaut.
  let { root }: { root: string } = $props();
  const project = untrack(() => editors.for(root));

  let panel = $state<"tree" | "search">("tree");
  let children = $state<Record<string, Entry[]>>({});
  let expanded = $state<Record<string, boolean>>({ "": true });
  let selectedPath = $state<string | null>(null);
  let closing = $state<string | null>(null);
  let quickOpen = $state(false);
  let mdMode = $state<"code" | "preview" | "split">("code");
  let images = $state<Record<string, ImagePreview>>({});
  let sizes = $state<Record<string, number>>({});
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  let blameOn = $state(false);
  let historyOn = $state(false);
  let historyPick = $state<{ commit: string; seq: number } | null>(null);
  let cursor = $state({ line: 1, column: 1 });
  let gitState = $state<Record<string, ChangeKind>>({});
  let inGit = $state(false);
  let editor = $state<CodeEditor | null>(null);
  let search = $state<SearchPanel | null>(null);
  let tree = $state<FileTree | null>(null);

  const activeTab = $derived(project.tabs.find((t) => t.path === project.active) ?? null);
  const activeIsMarkdown = $derived(activeTab ? isMarkdownPath(activeTab.path) : false);
  const activeIsImage = $derived(activeTab ? isImagePath(activeTab.path) : false);
  const activeImage = $derived(activeTab ? (images[activeTab.path] ?? null) : null);
  const activeText = $derived(
    activeTab?.state ? (activeTab.path === project.active ? (editor?.current()?.sliceDoc() ?? activeTab.state.sliceDoc()) : activeTab.state.sliceDoc()) : "",
  );
  const dirtyTabs = $derived(project.tabs.filter((t) => t.dirty).length);

  onDestroy(() => {
    if (noticeTimer) clearTimeout(noticeTimer);
  });

  function fail(err: unknown) {
    error = String(err);
  }

  function flash(text: string) {
    notice = text;
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => {
      notice = null;
      noticeTimer = undefined;
    }, 2500);
  }

  // ---------- Dateibaum und Git-Status ----------

  async function loadDir(dir: string) {
    try {
      children[dir] = await filesApi.list(root, dir);
    } catch (err) {
      // Ein verschwundener Ordner klappt einfach zu.
      delete children[dir];
      if (dir === "") fail(err);
      else expanded[dir] = false;
    }
  }

  async function refreshTree() {
    const open = Object.keys(expanded).filter((dir) => expanded[dir]);
    await Promise.all(open.map(loadDir));
  }

  async function ensureExpanded(dir: string) {
    if (dir && !expanded[dir]) {
      expanded[dir] = true;
      await loadDir(dir);
    }
  }

  async function toggle(entry: Entry) {
    selectedPath = entry.path;
    if (!entry.dir) return openFile(entry.path);
    expanded[entry.path] = !expanded[entry.path];
    if (expanded[entry.path]) await loadDir(entry.path);
  }

  /** Klappt alle Ordner bis zu einer Datei auf, damit sie im Baum zu sehen ist. */
  async function revealInTree(path: string) {
    let dir = parentDir(path);
    const chain: string[] = [];
    while (dir) {
      chain.unshift(dir);
      dir = parentDir(dir);
    }
    for (const part of chain) await ensureExpanded(part);
    selectedPath = path;
  }

  function relativePrefix(repoRoot: string): string | null {
    const base = repoRoot.replace(/\\/g, "/").replace(/\/+$/, "");
    const own = root.replace(/\\/g, "/").replace(/\/+$/, "");
    if (own === base || !own.startsWith(base + "/")) return null;
    return own.slice(base.length + 1) + "/";
  }

  async function loadGitState() {
    try {
      const info = await git.open(root);
      const prefix = relativePrefix(info.root);
      const next: Record<string, ChangeKind> = {};
      for (const change of await git.status(root)) {
        const kind = change.unstaged ?? change.staged;
        if (!kind || kind === "deleted") continue;
        const rel = prefix === null ? change.path : change.path.startsWith(prefix) ? change.path.slice(prefix.length) : null;
        if (rel === null) continue;
        next[rel] = kind;
        // Ordner zeigen, dass darin etwas geändert ist.
        let dir = parentDir(rel);
        while (dir) {
          next[dir] ??= "modified";
          dir = parentDir(dir);
        }
      }
      gitState = next;
      inGit = true;
    } catch {
      gitState = {};
      inGit = false;
    }
  }

  // ---------- Tabs und Editor ----------

  function tabFor(path: string | null): Tab | undefined {
    return project.tabs.find((t) => t.path === path);
  }

  function onChange(tab: Tab, state: EditorState) {
    tab.state = state;
    tab.dirty = tab.saved ? !tab.saved.eq(state.doc) : false;
    if (tab.path === project.active) {
      const head = state.selection.main.head;
      const line = state.doc.lineAt(head);
      cursor = { line: line.number, column: head - line.from + 1 };
    }
  }

  async function fillState(tab: Tab, text: string, version: string) {
    const state = createState({
      text,
      language: await languageFor(tab.path),
      lineSeparator: tab.lineSeparator,
      indent: detectIndent(text),
      dark: prefersDark(),
      fontSize: editorPrefs.value.fontSize,
      wordWrap: editorPrefs.value.wordWrap,
      tabSize: editorPrefs.value.tabSize,
      onSave: () => save(tab.path),
      onChange: (s) => {
        const live = project.tabs.find((t) => t.path === tab.path);
        if (live) onChange(live, s);
      },
    });
    tab.state = state;
    tab.saved = state.doc;
    tab.version = version;
    tab.dirty = false;
    tab.conflict = false;
    tab.gone = false;
  }

  async function buildTab(path: string): Promise<Tab> {
    const content = await filesApi.read(root, path);
    const tab: Tab = {
      path,
      version: content.version,
      saved: null,
      dirty: false,
      lineSeparator: content.text.includes("\r\n") ? "\r\n" : "\n",
      binary: content.binary,
      tooLarge: content.too_large,
      conflict: false,
      gone: false,
      state: null,
    };
    if (!content.binary && !content.too_large) {
      await fillState(tab, content.text, content.version);
    } else {
      sizes[path] = content.size;
    }
    if (isImagePath(path)) {
      try {
        images[path] = await filesApi.readImage(root, path);
      } catch {
        // Bild zu groß oder ungültig: Platzhalter anzeigen.
      }
    }
    return tab;
  }

  async function openFile(path: string, line = 0, column = 1, length = 0) {
    error = null;
    try {
      if (!project.tabs.some((t) => t.path === path)) {
        const tab = await buildTab(path);
        if (!project.tabs.some((t) => t.path === path)) project.tabs.push(tab);
      }
      project.active = path;
      revealInTree(path);
      await tick();
      if (line > 0) editor?.reveal(line, column, length);
      else editor?.focus();
    } catch (err) {
      fail(err);
    }
  }

  async function save(path: string | null, overwrite = false) {
    const tab = tabFor(path);
    if (!tab?.state || (!tab.dirty && !overwrite && !tab.gone)) return;
    const state = editor && tab.path === project.active ? (editor.current() ?? tab.state) : tab.state;
    const wasGone = tab.gone;
    try {
      const text = state.sliceDoc();
      tab.version = await filesApi.write(root, tab.path, text, overwrite || wasGone ? null : tab.version);
      tab.saved = state.doc;
      tab.dirty = false;
      tab.conflict = false;
      tab.gone = false;
      flash(t("files.saved", { name: fileName(tab.path) }));
      loadGitState();
      if (wasGone) await refreshTree();
    } catch (err) {
      if (parseFileError(err).code === "changed_on_disk") tab.conflict = true;
      else fail(err);
    }
  }

  /** Verwirft eigene Änderungen und lädt den Stand von der Platte. */
  async function reload(path: string) {
    const tab = tabFor(path);
    if (!tab) return;
    try {
      const content = await filesApi.read(root, path);
      if (tab.path === project.active && editor && tab.state) {
        editor.replaceText(content.text);
        const state = editor.current();
        if (state) {
          tab.state = state;
          tab.saved = state.doc;
        }
        tab.version = content.version;
        tab.dirty = false;
        tab.conflict = false;
        tab.gone = false;
      } else {
        await fillState(tab, content.text, content.version);
      }
    } catch (err) {
      fail(err);
    }
  }

  function close(path: string, force = false) {
    const tab = tabFor(path);
    if (!tab) return;
    if (tab.dirty && !force) {
      closing = path;
      project.active = path;
      return;
    }
    closing = null;
    const index = project.tabs.indexOf(tab);
    project.tabs.splice(index, 1);
    if (project.active === path) {
      project.active = project.tabs[Math.min(index, project.tabs.length - 1)]?.path ?? null;
    }
  }

  // Änderungen von außen (Agenten, Git) erkennen: unveränderte Tabs laden still neu,
  // geänderte bekommen einen Hinweis statt überschrieben zu werden.
  async function watchDisk() {
    for (const tab of [...project.tabs]) {
      try {
        const version = await filesApi.version(root, tab.path);
        if (version === null) {
          tab.gone = true;
        } else if (version !== tab.version) {
          if (tab.binary || tab.tooLarge) tab.version = version;
          else if (!tab.dirty) await reload(tab.path);
          else tab.conflict = true;
        } else if (tab.gone) {
          tab.gone = false;
        }
      } catch {
        // Kurzzeitige Lesefehler (Datei wird gerade geschrieben) ignorieren.
      }
    }
  }

  // ---------- Dateien anlegen, umbenennen, löschen ----------

  async function createEntry(path: string, folder: boolean) {
    try {
      await filesApi.create(root, path, folder);
      await refreshTree();
      if (folder) {
        expanded[path] = true;
        await loadDir(path);
        selectedPath = path;
      } else {
        await openFile(path);
      }
    } catch (err) {
      fail(err);
    }
  }

  async function renameEntry(path: string, target: string) {
    try {
      await filesApi.rename(root, path, target);
      // Offene Tabs ziehen mit.
      for (const tab of project.tabs) {
        if (tab.path === path || tab.path.startsWith(path + "/")) {
          const moved = target + tab.path.slice(path.length);
          if (project.active === tab.path) project.active = moved;
          tab.path = moved;
        }
      }
      if (expanded[path]) {
        expanded[target] = true;
        delete expanded[path];
      }
      selectedPath = target;
      await refreshTree();
    } catch (err) {
      fail(err);
    }
  }

  async function deleteEntry(path: string) {
    try {
      await filesApi.remove(root, path);
      for (const tab of [...project.tabs]) {
        if (tab.path === path || tab.path.startsWith(path + "/")) close(tab.path, true);
      }
      await refreshTree();
    } catch (err) {
      fail(err);
    }
  }

  function collapseAll() {
    expanded = { "": true };
  }

  // ---------- Herkunft, Aktualisierung und Tastenkürzel ----------

  function pickCommit(commit: string) {
    historyPick = { commit, seq: (historyPick?.seq ?? 0) + 1 };
    historyOn = true;
  }

  // Herkunft je Zeile: neu nach Tabwechsel und jedem Speichern oder Neuladen.
  $effect(() => {
    const path = activeTab?.state ? activeTab.path : null;
    void activeTab?.version;
    const view = editor;
    if (!path || !view) return;
    if (!blameOn) {
      view.blame(null, pickCommit);
      return;
    }
    let current = true;
    void (async () => {
      await tick();
      const state = view.current();
      if (!state) return;
      try {
        const blame = await insight.blame(root, path, state.sliceDoc());
        // Wurde inzwischen getippt, passen die Zeilen nicht mehr.
        if (!current || view.current()?.doc !== state.doc) return;
        view.blame(blameNotes(blame), pickCommit);
        if (!blame.commits.length) flash(t("insight.blameNew"));
      } catch (err) {
        if (current) fail(err);
      }
    })();
    return () => {
      current = false;
    };
  });

  $effect(() => {
    untrack(() => {
      loadDir("");
      loadGitState();
    });
    const disk = setInterval(watchDisk, 2_500);
    const treeTimer = setInterval(() => {
      if (document.visibilityState !== "visible") return;
      refreshTree();
      loadGitState();
    }, 6_000);
    return () => {
      clearInterval(disk);
      clearInterval(treeTimer);
    };
  });

  // Sprünge aus anderen Bereichen (Git, Prüfen, Reviews).
  $effect(() => {
    const jump = editors.jump;
    if (!jump || jump.root !== root) return;
    untrack(() => {
      editors.jump = null;
      openFile(jump.path, jump.line, jump.column);
    });
  });

  function keydown(event: KeyboardEvent) {
    const mod = event.ctrlKey || event.metaKey;
    if (!mod) return;
    const key = event.key.toLowerCase();
    if (key === "p" && !event.shiftKey) {
      event.preventDefault();
      quickOpen = true;
    } else if (key === "f" && event.shiftKey) {
      event.preventDefault();
      panel = "search";
      const selection = editor?.current();
      const text = selection ? selection.sliceDoc(selection.selection.main.from, selection.selection.main.to) : "";
      tick().then(() => search?.focus(text && !text.includes("\n") ? text : undefined));
    } else if (key === "s" && !(event.target as HTMLElement)?.closest?.(".cm-editor")) {
      event.preventDefault();
      save(project.active);
    }
  }

  function openFromPalette(value: string) {
    quickOpen = false;
    const match = /^(.*):(\d+)$/.exec(value);
    if (match) openFile(match[1], Number(match[2]));
    else openFile(value);
  }
</script>

<svelte:window onkeydown={keydown} />

<div class="files-view">
  <aside class="side">
    <div class="side-tabs">
      <div class="tablist" role="tablist" aria-label={t("nav.files")}>
        <button role="tab" aria-selected={panel === "tree"} class={{ on: panel === "tree" }} onclick={() => (panel = "tree")}>{t("files.tabFiles")}</button>
        <button role="tab" aria-selected={panel === "search"} class={{ on: panel === "search" }} onclick={() => { panel = "search"; tick().then(() => search?.focus()); }}>{t("files.tabSearch")}</button>
      </div>
      <span class="spacer"></span>
      {#if panel === "tree"}
        <button class="tool" title={t("files.newFile")} aria-label={t("files.newFile")} onclick={() => tree?.startCreate(false)}>
          <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M9 1.5H4a1 1 0 0 0-1 1v11a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1V5.5zM9 1.5V5.5h4M8 8v4M6 10h4" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" /></svg>
        </button>
        <button class="tool" title={t("files.newFolder")} aria-label={t("files.newFolder")} onclick={() => tree?.startCreate(true)}>
          <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M1.5 4a1 1 0 0 1 1-1h3.5l1.5 1.5h6a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1zM8 7v4M6 9h4" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" /></svg>
        </button>
        <button class="tool" title={t("files.collapseAll")} aria-label={t("files.collapseAll")} onclick={collapseAll}>
          <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M4 6l4-3 4 3M4 13l4-3 4 3" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" /></svg>
        </button>
      {/if}
    </div>

    {#if panel === "tree"}
      <FileTree
        bind:this={tree}
        {children}
        {expanded}
        {selectedPath}
        activePath={project.active}
        {gitState}
        isDirty={(path) => !!tabFor(path)?.dirty}
        onToggle={toggle}
        onEnsureExpanded={ensureExpanded}
        onCreate={createEntry}
        onRename={renameEntry}
        onDelete={deleteEntry}
      />
    {:else}
      <SearchPanel
        bind:this={search}
        {root}
        onOpen={(path, line, column, length) => openFile(path, line, column, length)}
        onReplaced={async (paths) => {
          for (const p of paths) {
            const openTab = tabFor(p);
            if (openTab && !openTab.dirty) await reload(p);
          }
          loadGitState();
        }}
      />
    {/if}
  </aside>

  <section class="editor-area">
    <EditorTabs
      tabs={project.tabs}
      active={project.active}
      onSelect={(path) => { project.active = path; revealInTree(path); }}
      onClose={(path) => close(path)}
    />

    <EditorToolbar
      {activeTab}
      {error}
      {closing}
      {activeIsMarkdown}
      {mdMode}
      {inGit}
      {blameOn}
      {historyOn}
      onDismissError={() => (error = null)}
      onSaveAndClose={async (path) => { await save(path); if (!tabFor(path)?.dirty) close(path); }}
      onForceClose={(path) => close(path, true)}
      onCancelClose={() => (closing = null)}
      onReload={reload}
      onKeepMine={(path) => save(path, true)}
      onRecreate={(path) => save(path, true)}
      onMdMode={(mode) => (mdMode = mode)}
      onToggleBlame={() => (blameOn = !blameOn)}
      onToggleHistory={() => { historyPick = null; historyOn = !historyOn; }}
    />

    {#if activeTab}
      {#if activeIsImage && activeImage && !activeTab.state}
        <div class="image-preview">
          <img src={`data:${activeImage.mime};base64,${activeImage.base64}`} alt={fileName(activeTab.path)} />
          <p class="muted">{fileName(activeTab.path)} · {formatSize(activeImage.size)}</p>
        </div>
      {:else if activeTab.state}
        <div class={["code", { "split-md": activeIsMarkdown && mdMode === "split" }]}>
          {#if !activeIsMarkdown || mdMode !== "preview"}
            <div class="pane"><CodeEditor bind:this={editor} state={activeTab.state} prefs={editorPrefs.value} /></div>
          {/if}
          {#if activeIsMarkdown && mdMode !== "code"}
            <div class="pane preview-pane"><MarkdownPreview text={activeText} /></div>
          {/if}
          {#if inGit && historyOn}
            <FileHistory {root} path={activeTab.path} pick={historyPick} onClose={() => (historyOn = false)} />
          {/if}
        </div>
        <EditorStatus {cursor} path={activeTab.path} lineSeparator={activeTab.lineSeparator} {notice} dirty={activeTab.dirty} />
      {:else}
        <div class="placeholder">
          <p><strong>{activeTab.binary ? t("files.binary") : activeIsImage ? t("files.imageTooLarge") : t("files.tooLarge")}</strong></p>
          <p class="muted">{fileName(activeTab.path)}{sizes[activeTab.path] !== undefined ? ` · ${formatSize(sizes[activeTab.path])}` : ""}</p>
        </div>
      {/if}
    {:else}
      <div class="placeholder">
        <p><strong>{t("files.noneOpen")}</strong></p>
        <p class="muted">{t("files.noneOpenHintBefore")} <kbd>{t("files.keyCtrl")}</kbd>+<kbd>P</kbd>{t("files.noneOpenHintMiddle")} <kbd>{t("files.keyCtrl")}</kbd>+<kbd>{t("files.keyShift")}</kbd>+<kbd>F</kbd>.</p>
        {#if dirtyTabs}<p class="muted">{t("files.unsavedCount", { count: dirtyTabs })}</p>{/if}
      </div>
    {/if}
  </section>
</div>

{#if quickOpen}
  <QuickOpen {root} onOpen={openFromPalette} onClose={() => (quickOpen = false)} />
{/if}

<style>
  .files-view { display: grid; grid-template-columns: 280px 1fr; flex: 1; min-height: 0; }
  .side { display: flex; flex-direction: column; border-right: 1px solid var(--border); background: var(--bg); min-height: 0; }
  .side-tabs { display: flex; align-items: center; gap: 2px; padding: 10px 10px 6px; border-bottom: 1px solid var(--border-subtle); }
  .tablist { display: contents; }
  .side-tabs button[role="tab"] { all: unset; cursor: pointer; padding: 5px 10px; border-radius: 7px; font-weight: 500; color: var(--text-muted); }
  .side-tabs button.on { background: var(--surface); color: var(--text); box-shadow: 0 0 0 1px var(--border); }
  .spacer { flex: 1; }
  .tool { all: unset; cursor: pointer; width: 26px; height: 26px; display: grid; place-items: center; border-radius: 6px; color: var(--text-soft); }
  .tool:hover { background: var(--surface-hover); }

  .editor-area { display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--surface); }
  .code { flex: 1; min-height: 0; display: flex; }
  .code .pane { flex: 1; min-width: 0; min-height: 0; height: 100%; }
  .code.split-md .preview-pane { border-left: 1px solid var(--border); }
  .image-preview { flex: 1; min-height: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; padding: 24px; overflow: auto; }
  .image-preview img { max-width: 100%; max-height: 75vh; object-fit: contain; border-radius: 6px; border: 1px solid var(--border); }
  .placeholder { margin: auto; text-align: center; max-width: 420px; padding: 24px; }
  kbd { font-family: inherit; font-size: 11.5px; border: 1px solid var(--border); border-bottom-width: 2px; border-radius: 5px; padding: 0 5px; background: var(--bg); }
</style>
