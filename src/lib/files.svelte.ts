import { invoke } from "@tauri-apps/api/core";
import type { EditorState, Text } from "@codemirror/state";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/files

export interface Entry {
  name: string;
  path: string;
  dir: boolean;
  ignored: boolean;
}

export interface FileContent {
  path: string;
  text: string;
  binary: boolean;
  too_large: boolean;
  size: number;
  version: string;
}

export interface SearchOptions {
  query: string;
  regex: boolean;
  case_sensitive: boolean;
  whole_word: boolean;
  path_filter: string;
}

export interface SearchHit {
  line: number;
  column: number;
  length: number;
  text: string;
  start: number;
  end: number;
}

export interface SearchFile {
  path: string;
  hits: SearchHit[];
}

export interface SearchResult {
  files: SearchFile[];
  total: number;
  truncated: boolean;
}

export const filesApi = {
  list: (root: string, dir: string) => invoke<Entry[]>("files_list", { root, dir }),
  all: (root: string) => invoke<string[]>("files_all", { root }),
  read: (root: string, file: string) => invoke<FileContent>("files_read", { root, file }),
  version: (root: string, file: string) => invoke<string | null>("files_version", { root, file }),
  write: (root: string, file: string, text: string, expected: string | null) =>
    invoke<string>("files_write", { root, file, text, expected }),
  create: (root: string, path: string, dir: boolean) => invoke<void>("files_create", { root, path, dir }),
  rename: (root: string, from: string, to: string) => invoke<void>("files_rename", { root, from, to }),
  remove: (root: string, path: string) => invoke<void>("files_delete", { root, path }),
  search: (root: string, options: SearchOptions) => invoke<SearchResult>("files_search", { root, options }),
};

/** Ein geöffneter Tab. `state` hält Text, Auswahl und Rückgängig-Verlauf von CodeMirror. */
export interface Tab {
  path: string;
  /** Stand auf der Platte beim letzten Laden oder Speichern. */
  version: string;
  /** Gespeicherter Text, zum Erkennen ungespeicherter Änderungen. */
  saved: Text | null;
  dirty: boolean;
  /** Zeilenende der Datei, damit Windows-Dateien so bleiben. */
  lineSeparator: "\n" | "\r\n";
  binary: boolean;
  tooLarge: boolean;
  /** Die Datei wurde außerhalb geändert, während hier ungespeicherte Änderungen liegen. */
  conflict: boolean;
  /** Die Datei gibt es auf der Platte nicht mehr. */
  gone: boolean;
  state: EditorState | null;
}

interface ProjectEditor {
  tabs: Tab[];
  active: string | null;
}

/** Ziel eines Sprungs in den Editor; `seq` macht gleiche Ziele unterscheidbar. */
export interface Jump {
  root: string;
  path: string;
  line: number;
  column: number;
  seq: number;
}

/**
 * Offene Tabs je Projekt. Sie bleiben erhalten, wenn man den Bereich wechselt,
 * damit ungespeicherte Änderungen nicht verloren gehen.
 */
class Editors {
  byProject = $state<Record<string, ProjectEditor>>({});
  jump = $state<Jump | null>(null);
  #seq = 0;

  for(root: string): ProjectEditor {
    if (!this.byProject[root]) this.byProject[root] = { tabs: [], active: null };
    return this.byProject[root];
  }

  /** Gibt es irgendwo ungespeicherte Änderungen? */
  dirtyCount(root: string): number {
    return this.byProject[root]?.tabs.filter((t) => t.dirty).length ?? 0;
  }

  /**
   * Öffnet eine Datei an einer Zeile. `path` darf relativ zum Projekt oder absolut sein.
   * Die Seite wechselt daraufhin in den Bereich „Dateien“.
   */
  openAt(root: string, path: string, line = 1, column = 1) {
    const rel = relativeTo(root, path);
    if (rel === null) return;
    this.jump = { root, path: rel, line: Math.max(1, line), column: Math.max(1, column), seq: ++this.#seq };
  }
}

export const editors = new Editors();

/** Bequemer Einstieg für andere Bereiche (Git, Prüfen, Reviews). */
export function openInEditor(root: string, path: string, line = 1, column = 1) {
  editors.openAt(root, path, line, column);
}

/** Macht aus einem absoluten oder relativen Pfad einen Pfad relativ zum Projekt. */
export function relativeTo(root: string, path: string): string | null {
  const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "");
  const base = norm(root);
  const target = norm(path);
  if (!/^([a-zA-Z]:)?\//.test(target)) return target.replace(/^\.\//, "");
  if (target === base) return "";
  return target.startsWith(base + "/") ? target.slice(base.length + 1) : null;
}

/**
 * Zeile in der neuen Datei für jede Zeile eines Unified-Diffs (`null` für entfernte
 * Zeilen und Kopfzeilen). Entfernte Zeilen springen zur Stelle, an der sie standen.
 */
export function diffLineTargets(diff: string): (number | null)[] {
  let next = 0;
  return diff.split("\n").map((line) => {
    const hunk = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
    if (hunk) {
      next = Number(hunk[1]);
      return Math.max(1, next);
    }
    if (next === 0 || line.startsWith("+++") || line.startsWith("---")) return null;
    if (line.startsWith("-")) return Math.max(1, next);
    if (line.startsWith("\\")) return null;
    return next++;
  });
}

export function fileName(path: string): string {
  return path.split("/").pop() ?? path;
}

export function parentDir(path: string): string {
  const index = path.lastIndexOf("/");
  return index < 0 ? "" : path.slice(0, index);
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/**
 * Einfache Unschärfe-Suche für das schnelle Öffnen: alle Zeichen in Reihenfolge,
 * Treffer im Dateinamen und am Wortanfang zählen mehr. `null` = kein Treffer.
 */
export function fuzzyScore(query: string, path: string): number | null {
  const q = query.toLowerCase().replace(/\s+/g, "");
  if (!q) return 0;
  const p = path.toLowerCase();
  const nameStart = p.lastIndexOf("/") + 1;
  let score = 0;
  let from = 0;
  let previous = -2;
  for (const ch of q) {
    const index = p.indexOf(ch, from);
    if (index < 0) return null;
    score += 1;
    if (index === previous + 1) score += 3;
    if (index >= nameStart) score += 2;
    if (index === 0 || "/._-".includes(p[index - 1])) score += 2;
    previous = index;
    from = index + 1;
  }
  if (p.slice(nameStart).startsWith(q)) score += 10;
  return score - p.length * 0.01;
}
