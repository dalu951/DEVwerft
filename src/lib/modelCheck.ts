import { Channel, invoke } from "@tauri-apps/api/core";
import { formatNumber, t } from "#lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/models/check
export type StepKind = "streaming" | "tools" | "context" | "speed";
export type Grade = "good" | "weak" | "bad";
export type ServerKind = "ollama" | "llama-cpp" | "lm-studio" | "vllm" | "unknown";
export type Finding =
  | "fine"
  | "not-streamed"
  | "buffered"
  | "tools-rejected"
  | "tool-as-text"
  | "tool-ignored"
  | "tool-name-wrong"
  | "tool-arguments-wrong"
  | "tool-endless"
  | "tool-gave-up"
  | "context-tight"
  | "context-small"
  | "context-unknown"
  | "context-timeout"
  | "slow";

export interface CheckStep {
  kind: StepKind;
  grade: Grade;
  finding: Finding;
}

export interface ModelCheck {
  checked_at: string;
  server: ServerKind;
  steps: CheckStep[];
  context: number;
  declared: number | null;
  first_ms: number;
  speed: number;
}

export type CheckEvent = { type: "started"; kind: StepKind } | { type: "step"; step: CheckStep };

export const stepKinds: StepKind[] = ["streaming", "tools", "context", "speed"];

export const gradeBadge: Record<Grade, string> = { good: "ui-ok", weak: "ui-warn", bad: "ui-err" };

/** Der schlechteste Teil bestimmt das Ergebnis. */
export function gradeOf(check: ModelCheck): Grade {
  const grades = check.steps.map((s) => s.grade);
  return grades.includes("bad") ? "bad" : grades.includes("weak") ? "weak" : "good";
}

/** Was die Probe gemessen hat, in einem Satz. */
export function stepResult(step: CheckStep, check?: ModelCheck): string {
  if (step.kind === "speed" && check) {
    return t("modelCheck.speedResult", {
      speed: formatNumber(check.speed),
      seconds: formatNumber(check.first_ms / 1000, { maximumFractionDigits: 1 }),
    });
  }
  if (step.kind === "context" && check && check.context > 0) {
    return t(step.grade === "good" ? "modelCheck.contextFine" : "modelCheck.contextResult", { tokens: formatNumber(check.context) });
  }
  return t(`modelCheck.found.${step.finding}`);
}

/** Der nächste Schritt für den Nutzer, `null`, wenn nichts zu tun ist. */
export function nextStep(step: CheckStep, server: ServerKind): string | null {
  switch (step.finding) {
    case "fine":
      return null;
    case "context-tight":
    case "context-small":
    case "context-unknown":
      return t(`modelCheck.fix.context.${server}`);
    case "tool-as-text":
    case "tools-rejected":
      return server === "llama-cpp" || server === "vllm"
        ? t(`modelCheck.fix.tools.${server}`)
        : t("modelCheck.fix.tools.other");
    case "tool-ignored":
    case "tool-name-wrong":
    case "tool-arguments-wrong":
    case "tool-endless":
    case "tool-gave-up":
      return t("modelCheck.fix.model");
    case "not-streamed":
    case "buffered":
      return t("modelCheck.fix.streaming");
    case "context-timeout":
    case "slow":
      return t("modelCheck.fix.slow");
  }
}

export const modelChecks = {
  start(id: string, onEvent: (event: CheckEvent) => void): Promise<ModelCheck> {
    const channel = new Channel<CheckEvent>();
    channel.onmessage = onEvent;
    return invoke<ModelCheck>("models_check", { id, onEvent: channel });
  },
  running: () => invoke<string | null>("models_check_running"),
  stop: () => invoke<void>("models_check_stop"),
};
