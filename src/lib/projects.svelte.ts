import { invoke } from "#lib/tauri";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { t } from "#lib/i18n/index.svelte";
import type { CommitInfo } from "#lib/git";
import type { ForgeKind, PullRequest } from "#lib/forge";
import type { NextTask } from "#lib/flow";
import type { ProjectKind } from "#lib/project";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/project und src-tauri/src/commands/projects.rs

export interface ProjectView {
  id: string;
  name: string;
  path: string;
  opened: number;
  kind: ProjectKind | null;
  missing: boolean;
}

export interface Projects {
  projects: ProjectView[];
  active: string | null;
}

export type Severity = "info" | "warning" | "critical";
export type HintArea = "git" | "roadmap" | "branches" | "releases";

export interface Hint {
  area: HintArea;
  severity: Severity;
  text: string;
}

export interface GitSummary {
  branch: string | null;
  default_branch: string | null;
  changes: number;
  ahead: number;
  behind: number;
  has_remote: boolean;
  last_commit: CommitInfo | null;
}

export interface Goal {
  label: string;
  date?: string | null;
  detail: string;
  primary: boolean;
}

export interface StageForecast {
  id: number;
  short: string;
  target: string | null;
  forecast: string | null;
  slack_days: number | null;
  health: "on_track" | "tight" | "late" | "open";
}

export interface RoadmapSummary {
  title: string;
  progress: number;
  tasks_done: number;
  tasks_total: number;
  in_progress: number;
  blocked: number;
  open_questions: number;
  finish: string | null;
  next_goal: Goal | null;
  next_stage: StageForecast | null;
  next_tasks: NextTask[];
  draft_pending: boolean;
}

export interface Overview {
  git: GitSummary | null;
  roadmap: RoadmapSummary | null;
  hints: Hint[];
}

export type CiState = "success" | "pending" | "failure" | "none";

export interface CiStatus {
  state: CiState;
  total: number;
  failed: number;
  pending: number;
  url: string | null;
}

export interface RemoteOverview {
  kind: ForgeKind | null;
  repo: string | null;
  pull_requests: PullRequest[];
  ci: CiStatus | null;
  ci_branch: string | null;
  problem: string | null;
}

export interface RunningAgent {
  key: string;
  kind: "session" | "flow" | "ci-fix" | "review" | "talks" | "ideas" | "roadmap" | "journey" | "automation" | "upgrade" | "care" | "explain" | "lead";
  workdir: string;
  task: string;
  started: number;
}

export interface ProjectSummaryItem {
  id: string;
  name: string;
  path: string;
  kind: ProjectKind | null;
  missing: boolean;
  branch: string | null;
  dirty: number;
  roadmap_progress: number | null;
  hints_total: number;
  hints_critical: number;
  running: number;
}

export const projectApi = {
  list: () => invoke<Projects>("projects_list"),
  summary: () => invoke<ProjectSummaryItem[]>("projects_summary"),
  add: (path: string, name: string | null = null) => invoke<ProjectView>("projects_add", { path, name }),
  activate: (id: string) => invoke("projects_activate", { id }),
  rename: (id: string, name: string) => invoke("projects_rename", { id, name }),
  remove: (id: string) => invoke("projects_remove", { id }),
  overview: (path: string) => invoke<Overview>("project_overview", { path }),
  remote: (path: string) => invoke<RemoteOverview>("project_remote", { path }),
  agents: (path: string | null = null) => invoke<RunningAgent[]>("agents_running", { path }),
};

// Früher merkte sich jeder Bereich seinen Ordner selbst. Diese Ordner werden
// beim ersten Start einmalig in die Projektliste übernommen.
const LEGACY_KEYS = ["devwerft.lastRepo", "devwerft.workdir"];
const MIGRATED_KEY = "devwerft.projects.migrated";

/** Gewähltes Projekt und Projektliste, gemeinsam für alle Bereiche. */
class Workspace {
  projects = $state<ProjectView[]>([]);
  activeId = $state<string | null>(null);
  loaded = $state(false);
  error = $state<string | null>(null);
  readonly active = $derived(this.projects.find((p) => p.id === this.activeId) ?? null);

  async load() {
    try {
      await this.migrate();
      const list = await projectApi.list();
      this.projects = list.projects;
      this.activeId = list.active;
      this.error = null;
    } catch (err) {
      this.error = String(err);
    } finally {
      this.loaded = true;
    }
  }

  private async migrate() {
    const storage = globalThis.localStorage;
    if (!storage || storage.getItem(MIGRATED_KEY)) return;
    const paths = [...new Set(LEGACY_KEYS.map((k) => storage.getItem(k)?.trim()).filter((p): p is string => !!p))];
    for (const path of paths.reverse()) {
      try {
        await projectApi.add(path);
      } catch {
        // Ordner gibt es nicht mehr: nichts zu übernehmen.
      }
    }
    storage.setItem(MIGRATED_KEY, "1");
  }

  /** Lädt neu, wenn ein Projekt anderswo entstand, etwa am Handy (ADR-0126). */
  watch(): () => void {
    const stop = listen("projects-changed", () => void this.load());
    return () => void stop.then((off) => off()).catch(() => {});
  }

  /** Nimmt einen Ordner auf und wählt ihn. */
  async add(path: string, name: string | null = null) {
    const entry = await projectApi.add(path, name);
    await this.load();
    return entry;
  }

  /** Ordnerauswahl, dann aufnehmen. `null`, wenn abgebrochen. */
  async addFromDialog() {
    const picked = await open({ directory: true, multiple: false, title: t("switcher.dialogTitle") });
    if (typeof picked !== "string") return null;
    return this.add(picked);
  }

  async activate(id: string) {
    if (id === this.activeId) return;
    this.activeId = id;
    await projectApi.activate(id);
    await this.load();
  }

  async rename(id: string, name: string) {
    await projectApi.rename(id, name);
    await this.load();
  }

  async remove(id: string) {
    await projectApi.remove(id);
    await this.load();
  }
}

export const workspace = new Workspace();

/** Liegt `path` im Projektordner `root`? Gleiche Regel wie `belongs_to` im Rust-Kern. */
export function belongsTo(root: string, path: string): boolean {
  const norm = (p: string) => p.replace(/[\\/]+$/, "");
  const r = norm(root);
  const p = norm(path);
  return p === r || p.startsWith(r + "/") || p.startsWith(r + "\\");
}

/** „vor 5 Min.“ aus Sekunden seit 1970. */
export function since(seconds: number, now = Date.now() / 1000): string {
  const minutes = Math.max(0, Math.round((now - seconds) / 60));
  if (minutes < 1) return t("time.justStarted");
  if (minutes < 60) return t("time.sinceMinutes", { m: minutes });
  const hours = Math.floor(minutes / 60);
  return t("time.sinceHours", { h: hours, m: minutes % 60 });
}

/** Bereiche, in die die Startseite verlinkt. */
export type Section = "Mein Produkt" | "Sitzungen" | "Prüfen" | "Dateien" | "Roadmap" | "Ideen" | "Git" | "Terminal" | "Dienste" | "Sicherung" | "Repo-Pflege";

export const ciLabel: Record<CiState, string> = {
  get success() {
    return t("ci.success");
  },
  get pending() {
    return t("ci.pending");
  },
  get failure() {
    return t("ci.failure");
  },
  get none() {
    return t("ci.none");
  },
};
