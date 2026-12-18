import { Channel, invoke } from "@tauri-apps/api/core";
import type { SessionEvent } from "$lib/harness";

// Spiegel der Rust-Typen aus mobile/src-tauri und crates/devwerft-link
export interface SessionSummary {
  id: number;
  task: string;
  running: boolean;
}

export type ToCompanion =
  | { type: "welcome"; desktop: string }
  | { type: "rejected"; reason: string }
  | { type: "status"; desktop: string; sessions: SessionSummary[] }
  | { type: "event"; session: number; event: SessionEvent };

export type Update =
  | { kind: "connected"; desktop: string }
  | { kind: "message"; message: ToCompanion }
  | { kind: "disconnected"; reason: string };

export interface Info {
  desktop: string | null;
}

/** Name, unter dem das Handy auf dem Desktop erscheint. */
export function deviceName(): string {
  const ua = globalThis.navigator?.userAgent ?? "";
  if (/iPad/.test(ua)) return "iPad";
  if (/iPhone/.test(ua)) return "iPhone";
  if (/Android/.test(ua)) return "Android-Handy";
  return "Begleiter";
}

export const isMobile = () => /Android|iPhone|iPad/.test(globalThis.navigator?.userAgent ?? "");

export const companion = {
  info: () => invoke<Info>("companion_info"),
  pair: (ticket: string) => invoke<Info>("companion_pair", { ticket, device: deviceName() }),
  connect: (onUpdate: (u: Update) => void) => {
    const updates = new Channel<Update>();
    updates.onmessage = onUpdate;
    return invoke<void>("companion_connect", { device: deviceName(), updates });
  },
  refresh: () => invoke<void>("companion_refresh"),
  disconnect: () => invoke<void>("companion_disconnect"),
  forget: () => invoke<void>("companion_forget"),
};

/** Öffnet die Kamera und liefert den gescannten Text (nur iOS/Android). */
export async function scanTicket(): Promise<string | null> {
  const scanner = await import("@tauri-apps/plugin-barcode-scanner");
  let permission = await scanner.checkPermissions();
  if (permission !== "granted") permission = await scanner.requestPermissions();
  if (permission !== "granted") throw new Error("Ohne Kamerazugriff kannst du den Kopplungstext einfügen.");
  const result = await scanner.scan({ formats: [scanner.Format.QRCode], windowed: false });
  return result?.content ?? null;
}
