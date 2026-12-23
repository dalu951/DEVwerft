// Einblick in die Geschichte: Verlauf mit Zweigen, Herkunft je Zeile, Verlauf je
// Datei. Spiegel der Rust-Typen aus crates/devwerft-core/src/git/{graph,origin}.rs
// (ADR-0080)
import { invoke } from "@tauri-apps/api/core";
import { t } from "#lib/i18n/index.svelte";
import { relativeTime, type ChangeKind, type CommitInfo } from "#lib/git";

export type GraphScope = "all" | "head";
export type RefKind = "head" | "branch" | "remote" | "tag";

export interface RefLabel {
  name: string;
  kind: RefKind;
}

/** Linie von der Spur `from` dieser Zeile zur Spur `to` der nächsten. */
export interface Edge {
  from: number;
  to: number;
  color: number;
}

export interface GraphRow extends CommitInfo {
  lane: number;
  edges: Edge[];
  merge: boolean;
  refs: RefLabel[];
}

export interface GraphPage {
  version: string;
  total: number;
  lanes: number;
  offset: number;
  rows: GraphRow[];
}

export interface Blame {
  commits: CommitInfo[];
  /** Je Zeile die Stelle in `commits`, `null`: noch nicht gesichert. */
  lines: (number | null)[];
}

export interface FileCommit extends CommitInfo {
  kind: ChangeKind;
  path: string;
  renamed_from: string | null;
}

export interface FileHistory {
  commits: FileCommit[];
  more: boolean;
}

export const insight = {
  graph: (repo: string, scope: GraphScope, offset: number, count: number) =>
    invoke<GraphPage>("git_graph", { repo, scope, offset, count }),
  blame: (project: string, file: string, text: string) => invoke<Blame>("git_blame", { project, file, text }),
  fileHistory: (project: string, file: string, limit: number) =>
    invoke<FileHistory>("git_file_history", { project, file, limit }),
  fileDiff: (repo: string, commit: FileCommit) =>
    invoke<string>("git_file_diff", { repo, sha: commit.id, path: commit.path, renamedFrom: commit.renamed_from }),
};

/** Höhe einer Zeile und Abstand der Spuren im Verlauf, in Pixeln. */
export const ROW = 30;
export const LANE = 14;
export const PAGE = 100;
/** So viele Zeilen werden über den sichtbaren Bereich hinaus gezeichnet. */
const SPARE = 6;
const COLORS = 6;

/** Zeilen, die beim Stand `top` der Bildlaufleiste zu zeichnen sind: `[von, bis)`. */
export function visibleRows(top: number, height: number, total: number): [number, number] {
  const first = Math.max(0, Math.floor(top / ROW) - SPARE);
  const last = Math.min(total, Math.ceil((top + height) / ROW) + SPARE);
  return [Math.min(first, last), last];
}

/** Seiten, die für diese Zeilen geladen sein müssen. */
export function pagesFor([first, last]: [number, number]): number[] {
  if (last <= first) return [];
  const pages: number[] = [];
  for (let page = Math.floor(first / PAGE); page <= Math.floor((last - 1) / PAGE); page++) pages.push(page);
  return pages;
}

export const laneX = (lane: number): number => LANE / 2 + 4 + lane * LANE;
export const laneColor = (lane: number): string => `var(--lane-${lane % COLORS})`;

/** Pfad einer Linie, `row` ist die Zeile ab dem Anfang der Zeichnung. */
export function edgePath(edge: Edge, row: number): string {
  const [x1, x2] = [laneX(edge.from), laneX(edge.to)];
  const y1 = row * ROW + ROW / 2;
  const y2 = y1 + ROW;
  if (x1 === x2) return `M${x1} ${y1}V${y2}`;
  const mid = y1 + ROW / 2;
  return `M${x1} ${y1}C${x1} ${mid} ${x2} ${mid} ${x2} ${y2}`;
}

export interface BlameNote {
  commit: string;
  /** Steht nur an der ersten Zeile eines Blocks. */
  text: string;
  title: string;
}

/** Beschriftung je Zeile. Gleiche Commits untereinander nennt nur die erste. */
export function blameNotes(blame: Blame): (BlameNote | null)[] {
  return blame.lines.map((index, line) => {
    const commit = index === null ? undefined : blame.commits[index];
    if (!commit) return null;
    const first = line === 0 || blame.lines[line - 1] !== index;
    const when = relativeTime(commit.time);
    return {
      commit: commit.id,
      text: first ? `${commit.author} · ${when}` : "",
      title: t("insight.blameTitle", { summary: commit.summary, id: commit.id.slice(0, 7), author: commit.author, when }),
    };
  });
}
