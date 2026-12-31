// Rechner wach halten. Spiegel von crates/devwerft-core/src/awake/mod.rs.
import { listen } from "@tauri-apps/api/event";
import { invoke } from "#lib/tauri";

export type AwakeState = "idle" | "off" | "awake" | "battery" | "failed";

export interface AwakeStatus {
  enabled: boolean;
  state: AwakeState;
}

export const awakeApi = {
  status: () => invoke<AwakeStatus>("awake_status"),
  save: (enabled: boolean) => invoke<void>("awake_save", { enabled }),
  onChanged: (changed: () => void) => listen("awake-changed", changed),
};

/** Was neben dem Schalter steht. Solange nichts läuft, genügt der Schalter. */
export function awakeNote(status: AwakeStatus | null) {
  if (!status?.enabled) return null;
  switch (status.state) {
    case "awake":
      return { key: "awake.on", tone: "ui-ok" } as const;
    case "battery":
      return { key: "awake.battery", tone: "ui-warn" } as const;
    case "failed":
      return { key: "awake.failed", tone: "ui-warn" } as const;
    default:
      return null;
  }
}
