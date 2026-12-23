// Protokoll und Absturzbericht (ADR-0055).
// Spiegel von crates/devwerft-core/src/diagnostics und src-tauri/src/commands/diagnostics.rs.
import { invoke } from "@tauri-apps/api/core";
import { t } from "#lib/i18n/index.svelte";

export interface Crash {
  at: string;
  version: string;
  kind: "panic" | "signal";
  message: string;
  place: string | null;
}

export interface Report {
  crash: Crash | null;
  /** Neu seit dem letzten Start, noch nicht gezeigt. */
  pending: boolean;
  log: string[];
  version: string;
  system: string;
  webview: string | null;
}

export const diagnosticsApi = {
  report: () => invoke<Report>("diagnostics_report"),
  seen: () => invoke<void>("diagnostics_seen"),
  openIssue: () => invoke<void>("diagnostics_open_issue"),
  reportContent: () => invoke<void>("diagnostics_report_content"),
  uiError: (detail: string) => invoke<void>("diagnostics_ui_error", { detail }),
};

/** Der Bericht als Text, wie er in ein Issue kommt. */
export function reportText(report: Report): string {
  const { crash } = report;
  const lines = [
    `DEVwerft ${report.version} · ${report.system}`,
    ...(report.webview ? [`WebView ${report.webview}`] : []),
    "",
  ];
  if (crash) {
    lines.push(
      `${t("diagnostics.text.crash")}: ${crash.at}, DEVwerft ${crash.version}`,
      `${t("diagnostics.text.message")}: ${crash.message}`,
      ...(crash.place ? [`${t("diagnostics.text.place")}: ${crash.place}`] : []),
      "",
    );
  }
  lines.push(`${t("diagnostics.text.log")}:`, ...(report.log.length ? report.log : [t("diagnostics.text.empty")]));
  return lines.join("\n");
}

const BUILT_IN = ["TypeError", "ReferenceError", "RangeError", "SyntaxError"];
const MAX_UI_ERRORS = 20;

/**
 * Beschreibt einen Fehler der Oberfläche. Nur Meldungen der Laufzeit selbst
 * kommen mit, in allen anderen könnten Eingaben stehen. `null`: kein Fehler im Code.
 */
export function describeUiError(error: unknown): string | null {
  if (!(error instanceof Error)) return null;
  const at = /([\w.-]+\.(?:js|ts|svelte))[^\s:]*:(\d+)/.exec(error.stack ?? "");
  const place = at ? `${at[1]}:${at[2]}, ` : "";
  return BUILT_IN.includes(error.name) ? `${place}${error.name}: ${error.message}` : `${place}${error.name}`;
}

/** Schreibt nicht abgefangene Fehler der Oberfläche ins Protokoll. Gibt das Abmelden zurück. */
export function watchUiErrors(target: Window): () => void {
  let left = MAX_UI_ERRORS;
  const report = (error: unknown) => {
    const detail = describeUiError(error);
    if (detail === null || left <= 0) return;
    left -= 1;
    diagnosticsApi.uiError(detail).catch(() => {});
  };
  const onError = (event: ErrorEvent) => report(event.error);
  const onRejection = (event: PromiseRejectionEvent) => report(event.reason);
  target.addEventListener("error", onError);
  target.addEventListener("unhandledrejection", onRejection);
  return () => {
    target.removeEventListener("error", onError);
    target.removeEventListener("unhandledrejection", onRejection);
  };
}
