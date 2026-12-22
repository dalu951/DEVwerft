import { invoke } from "@tauri-apps/api/core";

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

export interface ReplaceOptions {
  query: string;
  replacement: string;
  case_sensitive: boolean;
  regex: boolean;
  path_filter: string;
  files?: string[];
  dry_run: boolean;
}

export interface ReplaceFileResult {
  path: string;
  replacements: number;
}

export interface ReplaceResult {
  files: ReplaceFileResult[];
  total_replacements: number;
  dry_run: boolean;
}

export interface ImagePreview {
  path: string;
  mime: string;
  base64: string;
  size: number;
}

export interface EditorPrefs {
  fontSize: number;
  wordWrap: boolean;
  tabSize: 2 | 4;
}

export function normalizeEditorPrefs(raw: Partial<EditorPrefs>): EditorPrefs {
  const fontSize = Math.min(18, Math.max(12, Math.round(Number(raw.fontSize) || 13)));
  const tabSize: 2 | 4 = raw.tabSize === 4 ? 4 : 2;
  return { fontSize, wordWrap: Boolean(raw.wordWrap), tabSize };
}

export function isMarkdownPath(path: string): boolean {
  return /\.(md|markdown)$/i.test(path);
}

export function isImagePath(path: string): boolean {
  return /\.(png|jpe?g|gif|webp|ico|svg)$/i.test(path);
}

/** Zerlegt einen `[code] nachricht`-Fehlerstring aus dem Datei-Backend. */
export function parseFileError(err: unknown): { code: string | null; message: string } {
  const raw = String(err).replace(/^Error:\s*/, "");
  const match = raw.match(/^\[([a-z0-9_]+)\]\s*(.*)$/s);
  if (match) return { code: match[1], message: match[2] };
  return { code: null, message: raw };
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
  replace: (root: string, options: ReplaceOptions) => invoke<ReplaceResult>("files_replace", { root, options }),
  readImage: (root: string, file: string) => invoke<ImagePreview>("files_read_image", { root, file }),
};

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
