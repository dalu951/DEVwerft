<script lang="ts">
  import { tick, untrack } from "svelte";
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
  import FileHistory from "./files/FileHistory.svelte";
  import MarkdownPreview from "./files/MarkdownPreview.svelte";
  import QuickOpen from "./files/QuickOpen.svelte";
  import SearchPanel from "./files/SearchPanel.svelte";
  import { createState, detectIndent, languageFor, languageLabel, prefersDark } from "./files/codemirror";

  // Der Ordner kommt aus dem gewählten Projekt (ADR-0016); die Ansicht wird je Projekt neu gebaut.
  let { root }: { root: string } = $props();
  const project = untrack(() => editors.for(root));

  let panel = $state<"tree" | "search">("tree");
  let children = $state<Record<string, Entry[]>>({});
  let expanded = $state<Record<string, boolean>>({ "": true });
  let selectedPath = $state<string | null>(null);
  let creating = $state<{ dir: string; folder: boolean; name: string } | null>(null);
  let renaming = $state<{ path: string; name: string } | null>(null);
  let deleting = $state<string | null>(null);
  let closing = $state<string | null>(null);
  let quickOpen = $state(false);
  let mdMode = $state<"code" | "preview" | "split">("code");
  let showPrefs = $state(false);
  let images = $state<Record<string, ImagePreview>>({});
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let blameOn = $state(false);
  let historyOn = $state(false);
  let historyPick = $state<{ commit: string; seq: number } | null>(null);
  let cursor = $state({ line: 1, column: 1 });
  let editor = $state<CodeEditor | null>(null);
  let search = $state<SearchPanel | null>(null);

  const activeTab = $derived(project.tabs.find((t) => t.path === project.active) ?? null);
  const activeIsMarkdown = $derived(activeTab ? isMarkdownPath(activeTab.path) : false);
  const activeIsImage = $derived(activeTab ? isImagePath(activeTab.path) : false);
  const activeText = $derived(
    activeTab?.state ? (activeTab.path === project.active ? (editor?.current()?.sliceDoc() ?? activeTab.state.sliceDoc()) : activeTab.state.sliceDoc()) : "",
  );

  type Row = { entry: Entry; depth: number };
  const rows = $derived.by(() => {
    const out: Row[] = [];
    const walk = (dir: string, depth: number) => {
      for (const entry of children[dir] ?? []) {
        out.push({ entry, depth });
        if (entry.dir && expanded[entry.path]) walk(entry.path, depth + 1);
      }
    };
    walk("", 0);
    return out;
  });

  function fail(err: unknown) {
    error = String(err);
  }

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
    for (const part of chain) {
      if (!expanded[part]) {
        expanded[part] = true;
        await loadDir(part);
      }
    }
    selectedPath = path;
  }

  // ---------- Tabs und Editor ----------

  function onChange(tab: Tab, state: EditorState) {
    tab.state = state;
    tab.dirty = tab.saved ? !tab.saved.eq(state.doc) : false;
    if (tab.path === project.active) {
      const head = state.selection.main.head;
      const line = state.doc.lineAt(head);
      cursor = { line: line.number, column: head - line.from + 1 };
    }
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
      tab.version = content.version;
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

  let sizes = $state<Record<string, number>>({});

  // Git-Zustand für die Farben im Baum (geändert, neu); ohne Repository bleibt alles neutral.
  let gitState = $state<Record<string, ChangeKind>>({});
  let inGit = $state(false);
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

  /** Pfadteil zwischen Repository-Wurzel und Projektordner, falls das Projekt ein Unterordner ist. */
  function relativePrefix(repoRoot: string): string | null {
    const base = repoRoot.replace(/\\/g, "/").replace(/\/+$/, "");
    const own = root.replace(/\\/g, "/").replace(/\/+$/, "");
    if (own === base || !own.startsWith(base + "/")) return null;
    return own.slice(base.length + 1) + "/";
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

  function tabFor(path: string | null): Tab | undefined {
    return project.tabs.find((t) => t.path === path);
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
      notice = t("files.saved", { name: fileName(tab.path) });
      loadGitState();
      setTimeout(() => (notice = null), 2500);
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
    return () => (current = false);
  });

  function flash(text: string) {
    notice = text;
    setTimeout(() => (notice = null), 2500);
  }

  $effect(() => {
    untrack(() => {
      loadDir("");
      loadGitState();
    });
    const disk = setInterval(watchDisk, 2_500);
    const tree = setInterval(() => {
      if (document.visibilityState !== "visible") return;
      refreshTree();
      loadGitState();
    }, 6_000);
    return () => {
      clearInterval(disk);
      clearInterval(tree);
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

  // ---------- Dateien anlegen, umbenennen, löschen ----------

  function targetDir(): string {
    if (!selectedPath) return "";
    const entry = rows.find((r) => r.entry.path === selectedPath)?.entry;
    return entry?.dir ? entry.path : parentDir(selectedPath);
  }

  async function startCreate(folder: boolean) {
    const dir = targetDir();
    if (dir && !expanded[dir]) {
      expanded[dir] = true;
      await loadDir(dir);
    }
    creating = { dir, folder, name: "" };
  }

  async function finishCreate() {
    if (!creating) return;
    const { dir, folder, name } = creating;
    creating = null;
    const clean = name.trim().replace(/^\/+/, "");
    if (!clean) return;
    const path = dir ? `${dir}/${clean}` : clean;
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

  async function finishRename() {
    if (!renaming) return;
    const { path, name } = renaming;
    renaming = null;
    const clean = name.trim();
    if (!clean || clean === fileName(path)) return;
    const parent = parentDir(path);
    const target = parent ? `${parent}/${clean}` : clean;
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

  async function confirmDelete() {
    const path = deleting;
    deleting = null;
    if (!path) return;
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

  function inputKeys(event: KeyboardEvent, done: () => void, cancel: () => void) {
    if (event.key === "Enter") done();
    if (event.key === "Escape") cancel();
  }

  function autofocus(node: HTMLInputElement) {
    node.focus();
    const dot = node.value.lastIndexOf(".");
    node.setSelectionRange(0, dot > 0 ? dot : node.value.length);
  }

  async function collapseAll() {
    expanded = { "": true };
  }

  // ---------- Tastenkürzel ----------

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

  const dirtyTabs = $derived(project.tabs.filter((t) => t.dirty).length);
</script>

<svelte:window onkeydown={keydown} />

<div class="files-view">
  <aside class="side">
    <div class="side-tabs">
      <div class="tablist" role="tablist" aria-label={t("nav.files")}>
        <button role="tab" aria-selected={panel === "tree"} class:on={panel === "tree"} onclick={() => (panel = "tree")}>{t("files.tabFiles")}</button>
        <button role="tab" aria-selected={panel === "search"} class:on={panel === "search"} onclick={() => { panel = "search"; tick().then(() => search?.focus()); }}>{t("files.tabSearch")}</button>
      </div>
      <span class="spacer"></span>
      {#if panel === "tree"}
        <button class="tool" title={t("files.newFile")} aria-label={t("files.newFile")} onclick={() => startCreate(false)}>
          <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M9 1.5H4a1 1 0 0 0-1 1v11a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1V5.5zM9 1.5V5.5h4M8 8v4M6 10h4" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" /></svg>
        </button>
        <button class="tool" title={t("files.newFolder")} aria-label={t("files.newFolder")} onclick={() => startCreate(true)}>
          <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M1.5 4a1 1 0 0 1 1-1h3.5l1.5 1.5h6a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1zM8 7v4M6 9h4" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" /></svg>
        </button>
        <button class="tool" title={t("files.collapseAll")} aria-label={t("files.collapseAll")} onclick={collapseAll}>
          <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><path d="M4 6l4-3 4 3M4 13l4-3 4 3" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" /></svg>
        </button>
      {/if}
    </div>

    {#if panel === "tree"}
      <ul class="tree" role="tree" aria-label={t("files.tree")}>
        {#if creating && creating.dir === ""}
          <li class="row" style="--depth: 0">
            <span class="icon">{creating.folder ? "▸" : ""}</span>
            <input class="inline" placeholder={creating.folder ? t("files.namePlaceholderFolder") : t("files.namePlaceholderFile")} bind:value={creating.name} use:autofocus onkeydown={(e) => inputKeys(e, finishCreate, () => (creating = null))} onblur={finishCreate} aria-label="Name" />
          </li>
        {/if}
        {#each rows as { entry, depth } (entry.path)}
          <li class="row" style="--depth: {depth}" class:selected={selectedPath === entry.path} class:ignored={entry.ignored} class:open-file={project.active === entry.path} data-git={gitState[entry.path] ?? null} role="treeitem" aria-selected={selectedPath === entry.path} aria-expanded={entry.dir ? !!expanded[entry.path] : undefined}>
            {#if renaming?.path === entry.path}
              <span class="icon">{entry.dir ? "▸" : ""}</span>
              <input class="inline" bind:value={renaming.name} use:autofocus onkeydown={(e) => inputKeys(e, finishRename, () => (renaming = null))} onblur={finishRename} aria-label={t("files.newName")} />
            {:else if deleting === entry.path}
              <span class="confirm">{t(entry.dir ? "files.deleteConfirmDir" : "files.deleteConfirm", { name: entry.name })}</span>
              <button class="mini danger" onclick={confirmDelete}>{t("files.delete")}</button>
              <button class="mini" onclick={() => (deleting = null)}>{t("files.no")}</button>
            {:else}
              <button class="entry" onclick={() => toggle(entry)} title={entry.path}>
                <span class="icon">{entry.dir ? (expanded[entry.path] ? "▾" : "▸") : ""}</span>
                <span class="label">{entry.name}</span>
                {#if tabFor(entry.path)?.dirty}<span class="dot" title={t("files.unsaved")}></span>{/if}
              </button>
              <span class="actions">
                <button class="mini" title={t("files.rename")} aria-label={t("files.renameItem", { name: entry.name })} onclick={() => (renaming = { path: entry.path, name: entry.name })}>✎</button>
                <button class="mini" title={t("files.delete")} aria-label={t("files.deleteItem", { name: entry.name })} onclick={() => (deleting = entry.path)}>🗑</button>
              </span>
            {/if}
          </li>
          {#if creating && entry.dir && creating.dir === entry.path && expanded[entry.path]}
            <li class="row" style="--depth: {depth + 1}">
              <span class="icon">{creating.folder ? "▸" : ""}</span>
              <input class="inline" placeholder={creating.folder ? t("files.namePlaceholderFolder") : t("files.namePlaceholderFile")} bind:value={creating.name} use:autofocus onkeydown={(e) => inputKeys(e, finishCreate, () => (creating = null))} onblur={finishCreate} aria-label="Name" />
            </li>
          {/if}
        {:else}
          {#if children[""]}<li class="muted empty-tree">{t("files.emptyFolder")}</li>{/if}
        {/each}
      </ul>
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
    {#if project.tabs.length}
      <div class="tabs" role="tablist" aria-label={t("files.openFiles")}>
        {#each project.tabs as tab (tab.path)}
          <div class="tab" class:active={tab.path === project.active} class:gone={tab.gone} title={tab.path}>
            <button class="tab-name" role="tab" aria-selected={tab.path === project.active} onclick={() => { project.active = tab.path; revealInTree(tab.path); }}>
              {fileName(tab.path)}
            </button>
            <button class="tab-close" class:dirty={tab.dirty} title={tab.dirty ? t("files.closeUnsaved") : t("files.close")} aria-label={t("files.closeItem", { name: fileName(tab.path) })} onclick={() => close(tab.path)}>
              <span class="x">×</span><span class="d"></span>
            </button>
          </div>
        {/each}
      </div>
    {/if}

    {#if error}<div class="bar error" role="alert"><span>{error}</span><button class="mini" onclick={() => (error = null)}>{t("files.close")}</button></div>{/if}

    {#if activeTab}
      {#if closing === activeTab.path}
        <div class="bar warn" role="alert">
          <span>{t("files.unsavedChanges", { name: fileName(activeTab.path) })}</span>
          <button class="mini primary-mini" onclick={async () => { await save(activeTab.path); if (!activeTab.dirty) close(activeTab.path); }}>{t("files.saveAndClose")}</button>
          <button class="mini" onclick={() => close(activeTab.path, true)}>{t("files.discard")}</button>
          <button class="mini" onclick={() => (closing = null)}>{t("files.cancel")}</button>
        </div>
      {/if}
      {#if activeTab.conflict}
        <div class="bar warn" role="alert">
          <span>{t("files.changedOutside")}</span>
          <button class="mini" onclick={() => reload(activeTab.path)}>{t("files.reload")}</button>
          <button class="mini" onclick={() => save(activeTab.path, true)}>{t("files.keepMine")}</button>
        </div>
      {:else if activeTab.gone}
        <div class="bar warn" role="status">
          <span>{t("files.gone")}</span>
          {#if activeTab.state}<button class="mini" onclick={() => save(activeTab.path, true)}>{t("files.recreate")}</button>{/if}
          <button class="mini" onclick={() => close(activeTab.path, true)}>{t("files.closeTab")}</button>
        </div>
      {/if}

      <div class="crumbs-row">
        <div class="crumbs">{activeTab.path.split("/").join(" › ")}</div>
        <div class="crumbs-actions">
          {#if activeIsMarkdown}
            <button class="mini" class:primary-mini={mdMode === "code"} onclick={() => (mdMode = "code")}>{t("files.viewCode")}</button>
            <button class="mini" class:primary-mini={mdMode === "split"} onclick={() => (mdMode = "split")}>{t("files.viewSplit")}</button>
            <button class="mini" class:primary-mini={mdMode === "preview"} onclick={() => (mdMode = "preview")}>{t("files.viewPreview")}</button>
          {/if}
          {#if inGit && activeTab.state}
            <button class="mini" class:primary-mini={blameOn} aria-pressed={blameOn} title={t("insight.blameHint")} onclick={() => (blameOn = !blameOn)}>{t("insight.blame")}</button>
            <button class="mini" class:primary-mini={historyOn} aria-pressed={historyOn} title={t("insight.fileHint")} onclick={() => { historyPick = null; historyOn = !historyOn; }}>{t("insight.file")}</button>
          {/if}
          <button class="mini" onclick={() => (showPrefs = !showPrefs)}>{t("files.editorPrefs")}</button>
        </div>
      </div>

      {#if showPrefs}
        <div class="prefs-bar">
          <label>{t("files.fontSize")}
            <input type="number" min="12" max="18" value={editorPrefs.value.fontSize} oninput={(e) => editorPrefs.update({ fontSize: Number(e.currentTarget.value) })} />
          </label>
          <label class="prefs-check">
            <input type="checkbox" checked={editorPrefs.value.wordWrap} onchange={(e) => editorPrefs.update({ wordWrap: e.currentTarget.checked })} />
            {t("files.wordWrap")}
          </label>
          <label>{t("files.tabSize")}
            <select value={String(editorPrefs.value.tabSize)} onchange={(e) => editorPrefs.update({ tabSize: e.currentTarget.value === "4" ? 4 : 2 })}>
              <option value="2">2</option>
              <option value="4">4</option>
            </select>
          </label>
        </div>
      {/if}

      {#if activeIsImage && images[activeTab.path] && !activeTab.state}
        {@const img = images[activeTab.path]}
        <div class="image-preview">
          <img src={`data:${img.mime};base64,${img.base64}`} alt={fileName(activeTab.path)} />
          <p class="muted">{fileName(activeTab.path)} · {formatSize(img.size)}</p>
        </div>
      {:else if activeTab.state}
        <div class="code" class:split-md={activeIsMarkdown && mdMode === "split"}>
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
        <footer class="status">
          <span>{t("files.cursor", cursor)}</span>
          <span>{languageLabel(activeTab.path)}</span>
          <span>{activeTab.lineSeparator === "\r\n" ? "CRLF" : "LF"}</span>
          <span class="spacer"></span>
          {#if notice}<span class="saved">{notice}</span>{/if}
          {#if activeTab.dirty}<span class="unsaved">{t("files.unsavedHint")}</span>{/if}
        </footer>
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
  .files-view { display: grid; grid-template-columns: 280px 1fr; height: 100vh; min-height: 0; }
  .side { display: flex; flex-direction: column; border-right: 1px solid #e4e4e7; background: #fafafa; min-height: 0; }
  .side-tabs { display: flex; align-items: center; gap: 2px; padding: 10px 10px 6px; border-bottom: 1px solid #f4f4f5; }
  .tablist { display: contents; }
  .side-tabs button[role="tab"] { all: unset; cursor: pointer; padding: 5px 10px; border-radius: 7px; font-weight: 500; color: var(--text-muted); }
  .side-tabs button.on { background: #fff; color: inherit; box-shadow: 0 0 0 1px #e4e4e7; }
  .spacer { flex: 1; }
  .tool { all: unset; cursor: pointer; width: 26px; height: 26px; display: grid; place-items: center; border-radius: 6px; color: var(--text-soft); }
  .tool:hover { background: #e4e4e7; }

  .tree { list-style: none; margin: 0; padding: 6px; overflow: auto; flex: 1; min-height: 0; }
  .row { position: relative; display: flex; align-items: center; gap: 4px; padding-left: calc(var(--depth) * 14px); border-radius: 6px; min-height: 26px; }
  .row:hover, .row.selected { background: #f0f0f2; }
  .row.open-file .label { font-weight: 600; }
  .row.ignored .label { color: var(--text-subtle); }
  .row[data-git="modified"] .label, .row[data-git="renamed"] .label, .row[data-git="type-change"] .label { color: var(--warn-fg); }
  .row[data-git="added"] .label, .row[data-git="untracked"] .label { color: var(--ok-fg); }
  .entry { all: unset; cursor: pointer; display: flex; align-items: center; gap: 4px; flex: 1; min-width: 0; padding: 3px 4px; }
  .icon { width: 12px; font-size: 10px; color: var(--text-subtle); flex: none; text-align: center; }
  .label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: #2563eb; flex: none; }
  .actions { display: none; gap: 2px; padding-right: 4px; }
  .row:hover .actions, .row:focus-within .actions { display: flex; }
  .mini { all: unset; cursor: pointer; font-size: 12px; padding: 2px 7px; border-radius: 6px; border: 1px solid #e4e4e7; background: #fff; white-space: nowrap; }
  .actions .mini { border: 0; background: transparent; color: var(--text-muted); padding: 2px 5px; }
  .actions .mini:hover { background: #e4e4e7; }
  .mini.danger { background: #dc2626; color: #fff; border-color: #dc2626; }
  .mini.primary-mini { background: #18181b; color: #fff; border-color: #18181b; }
  .inline { flex: 1; min-width: 0; padding: 3px 6px !important; font-size: 13px; }
  .confirm { flex: 1; font-size: 12.5px; padding: 3px 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .empty-tree { padding: 12px; font-size: 13px; }

  .editor-area { display: flex; flex-direction: column; min-width: 0; min-height: 0; background: #fff; }
  .tabs { display: flex; overflow-x: auto; border-bottom: 1px solid #e4e4e7; background: #fafafa; flex: none; }
  .tab { display: flex; align-items: center; border-right: 1px solid #e4e4e7; padding-right: 4px; }
  .tab.active { background: #fff; box-shadow: inset 0 -2px 0 #18181b; }
  .tab.gone .tab-name { text-decoration: line-through; color: var(--text-subtle); }
  .tab-name { all: unset; cursor: pointer; padding: 9px 4px 9px 14px; font-size: 13px; white-space: nowrap; color: var(--text-soft); }
  .tab.active .tab-name { color: inherit; font-weight: 500; }
  .tab-close { all: unset; cursor: pointer; width: 20px; height: 20px; border-radius: 5px; display: grid; place-items: center; color: var(--text-subtle); }
  .tab-close:hover { background: #e4e4e7; color: inherit; }
  .tab-close .d { display: none; width: 8px; height: 8px; border-radius: 50%; background: #52525b; }
  .tab-close.dirty .x { display: none; }
  .tab-close.dirty .d { display: block; }
  .tab-close.dirty:hover .x { display: block; }
  .tab-close.dirty:hover .d { display: none; }

  .bar { display: flex; align-items: center; gap: 8px; padding: 8px 14px; font-size: 13px; flex: none; }
  .bar span { flex: 1; }
  .bar.warn { background: #fef9c3; color: #713f12; }
  .bar.error { background: var(--err-bg); color: var(--err-fg); }
  .crumbs-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 4px 14px; border-bottom: 1px solid #f4f4f5; flex: none; }
  .crumbs { font-size: 12px; color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .crumbs-actions { display: flex; gap: 4px; flex: none; }
  .prefs-bar { display: flex; gap: 14px; align-items: center; flex-wrap: wrap; padding: 6px 14px; border-bottom: 1px solid #f4f4f5; font-size: 12px; background: #fafafa; }
  .prefs-bar label { display: flex; align-items: center; gap: 6px; }
  .prefs-bar input[type="number"] { width: 54px; padding: 2px 4px; }
  .code { flex: 1; min-height: 0; display: flex; }
  .code .pane { flex: 1; min-width: 0; min-height: 0; height: 100%; }
  .code.split-md .preview-pane { border-left: 1px solid #e4e4e7; }
  .image-preview { flex: 1; min-height: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; padding: 24px; overflow: auto; }
  .image-preview img { max-width: 100%; max-height: 75vh; object-fit: contain; border-radius: 6px; border: 1px solid #e4e4e7; }
  .status { display: flex; gap: 16px; align-items: center; font-size: 12px; color: var(--text-muted); padding: 5px 14px; border-top: 1px solid #f4f4f5; flex: none; }
  .status .unsaved { color: var(--accent); font-weight: 500; }
  .status .saved { color: var(--ok-fg); }
  .placeholder { margin: auto; text-align: center; max-width: 420px; padding: 24px; }
  kbd { font-family: inherit; font-size: 11.5px; border: 1px solid #e4e4e7; border-bottom-width: 2px; border-radius: 5px; padding: 0 5px; background: #fafafa; }

  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .side, :global(:root:not([data-theme="light"])) .tabs { background: #111113; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .side-tabs { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .side-tabs button.on, :global(:root:not([data-theme="light"])) .tab.active, :global(:root:not([data-theme="light"])) .editor-area { background: #18181b; box-shadow: 0 0 0 1px #27272a; }
    :global(:root:not([data-theme="light"])) .tab.active { box-shadow: inset 0 -2px 0 #fafafa; }
    :global(:root:not([data-theme="light"])) .tab { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .row:hover, :global(:root:not([data-theme="light"])) .row.selected, :global(:root:not([data-theme="light"])) .tool:hover, :global(:root:not([data-theme="light"])) .tab-close:hover, :global(:root:not([data-theme="light"])) .actions .mini:hover { background: #27272a; }
    :global(:root:not([data-theme="light"])) .tab-name { color: var(--text-muted); }
    :global(:root:not([data-theme="light"])) .mini { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .mini.primary-mini { background: #fafafa; color: #09090b; }
    :global(:root:not([data-theme="light"])) .crumbs, :global(:root:not([data-theme="light"])) .status { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .bar.warn { background: #422006; color: #fde68a; }
    :global(:root:not([data-theme="light"])) .row[data-git="modified"] .label, :global(:root:not([data-theme="light"])) .row[data-git="renamed"] .label { color: #fbbf24; }
    :global(:root:not([data-theme="light"])) .row[data-git="added"] .label, :global(:root:not([data-theme="light"])) .row[data-git="untracked"] .label { color: #4ade80; }
    :global(:root:not([data-theme="light"])) .bar.error { background: #450a0a; color: #fecaca; }
    :global(:root:not([data-theme="light"])) kbd { background: #27272a; border-color: #3f3f46; }
  }
  :global(:root[data-theme="dark"]) .side, :global(:root[data-theme="dark"]) .tabs { background: #111113; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .side-tabs { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .side-tabs button.on, :global(:root[data-theme="dark"]) .tab.active, :global(:root[data-theme="dark"]) .editor-area { background: #18181b; box-shadow: 0 0 0 1px #27272a; }
  :global(:root[data-theme="dark"]) .tab.active { box-shadow: inset 0 -2px 0 #fafafa; }
  :global(:root[data-theme="dark"]) .tab { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .row:hover, :global(:root[data-theme="dark"]) .row.selected, :global(:root[data-theme="dark"]) .tool:hover, :global(:root[data-theme="dark"]) .tab-close:hover, :global(:root[data-theme="dark"]) .actions .mini:hover { background: #27272a; }
  :global(:root[data-theme="dark"]) .tab-name { color: var(--text-muted); }
  :global(:root[data-theme="dark"]) .mini { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .mini.primary-mini { background: #fafafa; color: #09090b; }
  :global(:root[data-theme="dark"]) .crumbs, :global(:root[data-theme="dark"]) .status { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .bar.warn { background: #422006; color: #fde68a; }
  :global(:root[data-theme="dark"]) .row[data-git="modified"] .label, :global(:root[data-theme="dark"]) .row[data-git="renamed"] .label { color: #fbbf24; }
  :global(:root[data-theme="dark"]) .row[data-git="added"] .label, :global(:root[data-theme="dark"]) .row[data-git="untracked"] .label { color: #4ade80; }
  :global(:root[data-theme="dark"]) .bar.error { background: #450a0a; color: #fecaca; }
  :global(:root[data-theme="dark"]) kbd { background: #27272a; border-color: #3f3f46; }
</style>
