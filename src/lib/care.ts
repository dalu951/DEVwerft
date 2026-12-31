import { formatDate, labels, t } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/git/types.rs und src-tauri/src/commands/care.rs
export type CleanupReason = "merged" | "gone" | "stale";

export interface BranchCleanup {
  name: string;
  reason: CleanupReason;
  unique_commits: number;
  last_commit: number;
  summary: string;
}

export interface BranchReport {
  base: string;
  candidates: BranchCleanup[];
}

export interface DeletedBranch {
  name: string;
  tip: string;
  upstream: [string, string] | null;
}

export const reasonLabel = labels<CleanupReason>("care.reason");

export const care = {
  branches: (repo: string, base: string | null, staleDays = 90) =>
    invoke<BranchReport>("care_branches", { repo, base, staleDays }),
  deleteBranches: (repo: string, names: string[], base: string, allowUnmerged: boolean) =>
    invoke<DeletedBranch[]>("care_delete_branches", { repo, names, base, allowUnmerged }),
  restoreBranches: (repo: string, branches: DeletedBranch[]) =>
    invoke<void>("care_restore_branches", { repo, branches }),
};

// Abhängigkeiten (crates/devwerft-core/src/care)
export type Ecosystem = "cargo" | "npm" | "pnpm" | "yarn" | "go" | "python" | "composer" | "bundler";
export type UpdateKind = "compatible" | "major";
export type ForgeFlavor = "git-hub" | "other";

export interface Outdated {
  name: string;
  current: string;
  target: string;
  kind: UpdateKind;
  /** Tag, ab dem die Version die Wartefrist hinter sich hat (JJJJ-MM-TT). */
  ready_on?: string;
  /** Schließt eine bekannte Sicherheitslücke. */
  security: boolean;
}

export interface ProjectReport {
  project: { ecosystem: Ecosystem; dir: string };
  /** Schreibt das Projekt seine Versionen fest? */
  pinned: boolean;
  outdated: Outdated[];
  /** Pakete, deren neue Hauptversion sich geführt umstellen lässt. */
  jumps: string[];
  error: string | null;
}

export type HoldReason =
  | { kind: "unknown-package" | "unknown-version" | "no-date" }
  | { kind: "malware"; id: string }
  | { kind: "too-young"; published: string; ready: string };

export interface HeldPackage {
  ecosystem: string;
  name: string;
  version: string;
  file: string;
  reason: HoldReason;
  instead: string | null;
}

export interface UpdateOutcome {
  branch: string;
  commit: string;
  files: string[];
  held: HeldPackage[];
  /** Teile des Projekts, die sich nicht aktualisieren ließen. */
  skipped: { project: ProjectReport["project"]; reason: string }[];
}

/** Wartefristen zur Auswahl, in Tagen. */
export const COOLDOWN_DAYS = [0, 1, 3, 7, 14, 30];

/** Kommt mit dem nächsten Aktualisieren ins Projekt. */
export const isReady = (o: Outdated) => o.kind === "compatible" && !o.ready_on;

export const day = (iso: string) => formatDate(new Date(iso), { dateStyle: "medium" });

/** Paket mit dem Grund, warum es nicht übernommen wurde. */
export function heldText(held: HeldPackage): string {
  const name = held.version ? `${held.name} ${held.version}` : held.name;
  const { reason } = held;
  if (reason.kind === "malware") return t("deps.held.malware", { name, id: reason.id });
  if (reason.kind === "too-young") return t("deps.held.too-young", { name, date: day(reason.ready) });
  return t(`deps.held.${reason.kind}`, { name });
}

export interface CiPreview {
  flavor: ForgeFlavor;
  file: { path: string; content: string };
  exists: boolean;
}

export const ecosystemLabel: Record<Ecosystem, string> = {
  cargo: "Rust (Cargo)",
  npm: "JavaScript (npm)",
  pnpm: "JavaScript (pnpm)",
  yarn: "JavaScript (Yarn)",
  go: "Go",
  python: "Python",
  composer: "PHP (Composer)",
  bundler: "Ruby (Bundler)",
};

export const deps = {
  check: (repo: string) => invoke<ProjectReport[]>("care_deps_check", { repo }),
  update: (repo: string) => invoke<UpdateOutcome>("care_deps_update", { repo }),
  cooldown: () => invoke<{ days: number }>("cooldown_get"),
  setCooldown: (days: number) => invoke<void>("cooldown_save", { cooldown: { days } }),
  ciPreview: (repo: string, flavor: ForgeFlavor | null) =>
    invoke<CiPreview>("care_ci_preview", { repo, flavor }),
  ciWrite: (repo: string, flavor: ForgeFlavor) => invoke<string>("care_ci_write", { repo, flavor }),
};

// Sicherheit
export type Severity = "critical" | "high" | "moderate" | "low" | "unknown";
export type CiSystem = "actions" | "git-lab";

export interface Vulnerability {
  id: string;
  aliases: string[];
  summary: string;
  severity: Severity;
  package: string;
  version: string;
  file: string;
  fixed: string | null;
}

export interface SecretFinding {
  file: string;
  line: number;
  rule: string;
  preview: string;
  /** Prüfsumme und höchstens die letzten vier Zeichen, leer bei Prüfungen aus älteren Versionen. */
  id?: string;
  tail?: string;
}

export type UncheckedReason = "no-lockfile" | "unknown-format" | "unreadable" | "unpinned" | "foreign-source" | "shallow-history";

/** Was sich nicht mit der Datenbank abgleichen ließ. */
export interface Unchecked {
  file: string;
  reason: UncheckedReason;
  /** Zahl betroffener Pakete, 0 wenn die ganze Datei betroffen ist. */
  count: number;
}

export interface SecurityReport {
  packages: number;
  unchecked: Unchecked[];
  vulnerabilities: Vulnerability[];
  database_error: string | null;
}

export interface SecurityCiPreview {
  system: CiSystem;
  file: { path: string; content: string };
  exists: boolean;
}

const severityTone: Record<Severity, string> = {
  critical: "ui-err",
  high: "ui-err",
  moderate: "ui-warn",
  low: "ui-neutral",
  unknown: "ui-neutral",
};

/** Bezeichnung und Farbe je Schwere. */
export const severityLabel = new Proxy({} as Record<Severity, [string, string]>, {
  get: (_, key) =>
    typeof key === "string" ? [t(`severity.${key as Severity}`), severityTone[key as Severity]] : undefined,
});

/** Grund in Worten, warum etwas ungeprüft bleibt. */
export function uncheckedText(entry: Unchecked): string {
  return entry.reason === "unpinned" || entry.reason === "foreign-source"
    ? t(`security.unchecked.${entry.reason}`, { count: entry.count })
    : t(`security.unchecked.${entry.reason}`);
}

/** Was in der gespeicherten Stückliste steht und was fehlt (ADR-0092). */
export interface SavedBom {
  packages: number;
  unchecked: Unchecked[];
}

/** Dateiname für eine Stückliste. Die Endung erkennen andere Werkzeuge. */
export function bomFile(project: string): string {
  const folder = project.split(/[\\/]/).filter(Boolean).pop() ?? "";
  return `${folder.replace(/[:*?"<>|]+/g, " ").trim() || "projekt"}.cdx.json`;
}

export const security = {
  /** Ohne `commit` gilt der letzte gesicherte Stand. */
  saveBom: (repo: string, commit: string | null, target: string) =>
    invoke<SavedBom>("care_bom_save", { repo, commit, target }),
  scan: (repo: string) => invoke<SecurityReport>("care_security_scan", { repo }),
  ciPreview: (repo: string, system: CiSystem | null) =>
    invoke<SecurityCiPreview>("care_security_ci_preview", { repo, system }),
  ciWrite: (repo: string, system: CiSystem) =>
    invoke<string>("care_security_ci_write", { repo, system }),
};

// Releases
export type Bump = "major" | "minor" | "patch";
export type ChangeGroup = "breaking" | "security" | "features" | "fixes" | "performance" | "other";

export interface ReleasePlan {
  previous: string | null;
  version: string;
  tag: string;
  bump: Bump | null;
  entries: { group: ChangeGroup; scope: string | null; text: string; commit: string }[];
  notes: string;
  files: string[];
  head: string;
  /** Nummer und Text stehen schon im Projekt, es fehlt nur der Tag. `later` Commits kamen danach. */
  prepared: { commit: string; later: number } | null;
}

export interface ReleaseView {
  plan: ReleasePlan | null;
  latest: string | null;
  message: string | null;
}

export interface ReleaseOutcome {
  tag: string;
  commit: string;
  files: string[];
}

export interface PublishOutcome {
  tag: string;
  branch: string;
  release_url: string | null;
  note: string | null;
}

export const bumpLabel = labels<Bump>("bump");

export const groupLabel = labels<ChangeGroup>("group");

export const releases = {
  plan: (repo: string) => invoke<ReleaseView>("care_release_plan", { repo }),
  create: (repo: string, tag: string) => invoke<ReleaseOutcome>("care_release_create", { repo, tag }),
  publish: (repo: string) => invoke<PublishOutcome>("care_release_publish", { repo }),
};

// Issues und Pull Requests
export interface Issue {
  number: number;
  title: string;
  body: string;
  labels: string[];
  author: string;
  updated_at: string;
  comments: number;
  is_pull_request: boolean;
  draft: boolean;
  html_url: string;
}

export interface TriageItem {
  issue: Issue;
  suggested_labels: string[];
  stale: boolean;
  idle_days: number;
}

export interface TriageReport {
  account: string;
  repo: string;
  items: TriageItem[];
  /** Kennt der Dienst Labels? Bitbucket nicht. */
  labels: boolean;
  /** Beim Dienst gibt es mehr offene Einträge, als geladen wurden. */
  truncated: boolean;
}

export const triage = {
  load: (repo: string, staleDays = 60) => invoke<TriageReport>("care_triage", { repo, staleDays }),
  label: (repo: string, number: number, isPullRequest: boolean, labels: string[]) =>
    invoke<void>("care_triage_label", { repo, number, isPullRequest, labels }),
  close: (repo: string, number: number, isPullRequest: boolean, comment: string) =>
    invoke<void>("care_triage_close", { repo, number, isPullRequest, comment }),
};
