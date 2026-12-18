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
  healthy: "Alles in Ordnung",
  "needs-setup": "Einrichtung nötig",
  warnings: "Hinweise",
  errors: "Fehler",
  blocked: "Blockiert",
};

export function nextStep(status: EccStatus): string {
  if (status.node.state === "missing") return "Installiere Node.js 18 oder neuer.";
  if (status.node.state === "too-old")
    return `Node.js ${status.node.version} ist zu alt. ECC braucht Version 18 oder neuer.`;
  switch (status.ecc.state) {
    case "not-installed":
      return "Installiere ECC mit: npx ecc-universal@latest install --guided";
    case "unreadable":
      return "Die Ausgabe von ecc doctor war nicht lesbar. Führe ecc doctor im Terminal aus.";
    case "installed":
      if (status.ecc.targets.length === 0)
        return "ECC ist da, aber noch in keinem Harness eingerichtet. Starte: npx ecc-universal@latest install --guided";
      if (status.health === "errors") return "Mindestens ein Harness hat Fehler. Repariere mit: ecc repair";
      if (status.health === "warnings") return "Es gibt Hinweise. Prüfe die Details unten.";
      return "Alles bereit.";
    default:
      return "";
  }
}
