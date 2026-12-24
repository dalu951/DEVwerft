import { invoke } from "#lib/tauri";
import { type HarnessKind } from "#lib/harness";
import { t } from "#lib/i18n/index.svelte";
import { harnessApis, harnessLabels } from "#lib/models";

// Konten und Abo-Regeln je Agent (ADR-0081). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/logins und src-tauri/src/commands/logins.rs.
export type Login =
  | "claude-plan"
  | "chat-gpt"
  | "kimi-plan"
  | "alibaba-plan"
  | "qwen-account"
  | "google-account"
  | "api-key"
  | "cloud"
  | "own-server"
  | "unknown";

/** Was der Anbieter zu Läufen ohne Aufsicht sagt. */
export type Stance = "allowed" | "attended-only" | "unclear" | "unknown";

export interface Rule {
  login: Login;
  stance: Stance;
  /** Seite des Anbieters, auf der es steht. */
  source: string | null;
  /** Tag der letzten Prüfung (JJJJ-MM-TT). */
  checked: string | null;
}

export interface Standing extends Rule {
  kind: HarnessKind;
  /** Startet DEVwerft den Agenten mit dieser Anmeldung ohne Aufsicht? */
  alone: boolean;
  /** Name des Modells, das sonst einspringt. */
  instead: string | null;
  /** Modelle, die dafür in Frage kommen. */
  choices: { id: string; name: string }[];
}

export interface Alone {
  /** Gesetzt, wenn der Agent hier nicht von selbst startet. */
  barred: Rule | null;
  instead: string | null;
}

export const logins = {
  view: () => invoke<Standing[]>("logins_view", { project: null }),
  alone: (harness: HarnessKind, project: string) => invoke<Alone>("logins_alone", { harness, project }),
  useAlone: (harness: HarnessKind, id: string | null) => invoke<void>("models_use_alone", { harness, id }),
};

export const agentName = (kind: HarnessKind) => harnessLabels.find((h) => h.kind === kind)?.label ?? kind;

export const loginLabel = (login: Login) => t(`logins.login.${login}`);

/** Ob hinter der Anmeldung ein privates Google-Konto stecken kann. Damit
 * arbeitet Gemini CLI seit dem 18. Juni 2026 nicht mehr (ADR-0093). */
export const maybeRetired = ({ kind, login }: Pick<Standing, "kind" | "login">) =>
  kind === "gemini" && (login === "google-account" || login === "unknown");

/** Google erlaubt die Läufe, ein Sperrfall ist aber ungeklärt (ADR-0093). */
export const maySuspend = ({ kind, login }: Pick<Standing, "kind" | "login">) =>
  kind === "antigravity" && login === "google-account";

/** Was die Regel für Läufe ohne Aufsicht bedeutet. */
export function ruleText(rule: Pick<Standing, "login" | "stance" | "alone">): string {
  if (rule.login === "unknown" || rule.stance === "unknown") return t(rule.alone ? "logins.rule.unknownFree" : "logins.rule.unknown");
  return t(`logins.rule.${rule.stance}`);
}

/** Warum der Agent hier nicht von selbst startet, und was dann hilft. */
export function barredText(kind: HarnessKind, rule: Pick<Rule, "login" | "stance">): string {
  const values = { agent: agentName(kind), login: loginLabel(rule.login) };
  const why =
    rule.stance === "unknown"
      ? t("logins.barred.unknown", values)
      : t(rule.stance === "unclear" ? "logins.barred.unclear" : "logins.barred.attended", values);
  return `${why} ${t(harnessApis[kind].length ? "logins.barred.model" : "logins.barred.key")}`;
}
