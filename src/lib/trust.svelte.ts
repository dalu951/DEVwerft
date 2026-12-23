import { invoke } from "@tauri-apps/api/core";
import { t } from "#lib/i18n/index.svelte";

// Vertrauensprüfung vor jedem Agentenstart (ADR-0051). Spiegel der Rust-Typen
// aus crates/devwerft-core/src/trust.

export type PartKind =
  | "settings"
  | "hook"
  | "server"
  | "plugin"
  | "script"
  | "skill"
  | "command"
  | "editor";

export interface Part {
  path: string;
  kind: PartKind;
  runs: string[];
  hidden: boolean;
  hash: string;
}

export interface OpenPart extends Part {
  changed: boolean;
}

export interface TrustReport {
  project: string;
  open: OpenPart[];
  approved: Part[];
}

export interface TrustDetail {
  hash: string;
  text: string | null;
  diff: string | null;
}

export const trustApi = {
  report: (project: string) => invoke<TrustReport>("trust_report", { project }),
  detail: (project: string, path: string) => invoke<TrustDetail>("trust_detail", { project, path }),
  approve: (project: string, parts: Part[]) =>
    invoke<TrustReport>("trust_approve", {
      project,
      seen: parts.map(({ path, hash }) => ({ path, hash })),
    }),
};

/** Skills und Befehle sind Anleitungen; alles andere läuft ohne Zutun. */
export const isGuide = (part: Part) => part.kind === "skill" || part.kind === "command";

/** Die offene Frage, die `TrustDialog` zeigt. */
class Question {
  project = $state<string | null>(null);
  report = $state<TrustReport | null>(null);
  /** Zählt Freigaben, damit Hinweise sich auffrischen. */
  approvals = $state(0);
  #answer: ((yes: boolean) => void) | null = null;

  ask(project: string, report: TrustReport): Promise<boolean> {
    // Eine neue Frage ersetzt die alte, die dann als abgelehnt gilt.
    this.answer(false);
    this.project = project;
    this.report = report;
    return new Promise((resolve) => (this.#answer = resolve));
  }

  /** Gibt frei, was gezeigt wurde. Kam inzwischen Neues dazu, bleibt die Frage offen. */
  async approve(): Promise<void> {
    if (!this.project || !this.report) return;
    const project = this.project;
    const left = await trustApi.approve(project, $state.snapshot(this.report.open));
    this.approvals += 1;
    if (this.project !== project) return;
    if (left.open.length) this.report = left;
    else this.answer(true);
  }

  answer(yes: boolean) {
    const answer = this.#answer;
    this.#answer = null;
    this.project = null;
    this.report = null;
    answer?.(yes);
  }
}

export const trustQuestion = new Question();

/**
 * Vor einem Start von Hand: Gibt es Neues, das von selbst laufen könnte, sieht
 * der Mensch es sich erst an. Lehnt er ab, wirft die Funktion. Das Backend prüft
 * selbst noch einmal, eine gescheiterte Vorabfrage hält deshalb nichts auf.
 */
export async function ensureTrusted(project: string | null): Promise<void> {
  if (!project) return;
  const report = await trustApi.report(project).catch(() => null);
  if (!report?.open?.length) return;
  if (!(await trustQuestion.ask(project, report))) throw t("trust.declined");
}
