import { t } from "#lib/i18n/index.svelte";
// Spiegel der Rust-Typen aus crates/devwerft-core/src/ecc/manager.rs
export type Health = "healthy" | "needs-setup" | "warnings" | "errors" | "blocked";

export type NodeState =
  | { state: "missing" }
  | { state: "too-old"; version: string }
  | { state: "ok"; version: string };

export interface DoctorIssue {
  severity: string;
  code: string;
  message: string;
}

export interface TargetStatus {
  target: string;
  adapter_id: string;
  health: Health;
  issues: DoctorIssue[];
}

export type EccState =
  | { state: "unknown" }
  | { state: "not-installed" }
  | { state: "installed"; version: string; targets: TargetStatus[] }
  | { state: "unreadable"; reason: string };

export interface EccStatus {
  node: NodeState;
  ecc: EccState;
  health: Health;
}

export const healthLabel: Record<Health, string> = {
  get healthy() {
    return t("health.healthy");
  },
  get "needs-setup"() {
    return t("health.needs-setup");
  },
  get warnings() {
    return t("health.warnings");
  },
  get errors() {
    return t("health.errors");
  },
  get blocked() {
    return t("health.blocked");
  },
};
