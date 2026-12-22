import { t } from "$lib/i18n/index.svelte";
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Answer, SessionEvent } from "$lib/harness";
import type { FlowEvent } from "$lib/flow";

// Spiegel der Rust-Typen aus mobile/src-tauri und crates/devwerft-link
export interface SessionSummary {
  id: number;
  task: string;
  running: boolean;
  /** Geführter Feature-Ablauf statt freier Sitzung. */
  flow: boolean;
  /** Offene Freigaben und Fragen (ADR-0026). */
  open: SessionEvent[];
}

export type RemoteStartKind = "session" | "flow";

export interface ProjectBrief {
  id: string;
  name: string;
  branch: string | null;
  dirty: number;
  running: number;
}

/** Ereignis einer Sitzung oder, eingepackt, eines Feature-Ablaufs. */
export type FeedEvent = SessionEvent | { kind: "flow"; event: FlowEvent };

export type ToCompanion =
  | { type: "welcome"; desktop: string }
  | { type: "rejected"; reason: string }
  | { type: "status"; desktop: string; sessions: SessionSummary[] }
  | { type: "event"; session: number; event: FeedEvent }
  | { type: "projects"; projects: ProjectBrief[]; remote_control: boolean }
  | { type: "action-result"; ok: boolean; session: number | null; message: string }
  | { type: "error"; message: string };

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
  projects: () => invoke<void>("companion_projects"),
  start: (projectId: string, kind: RemoteStartKind, task: string, harness: string | null) =>
    invoke<void>("companion_start", { projectId, kind, task, harness }),
  stop: (session: number) => invoke<void>("companion_stop", { session }),
  answer: (session: number, request: string, answer: Answer) =>
    invoke<void>("companion_answer", { session, request, answer }),
  disconnect: () => invoke<void>("companion_disconnect"),
  forget: () => invoke<void>("companion_forget"),
};

/** Öffnet die Kamera und liefert den gescannten Text (nur iOS/Android). */
export async function scanTicket(): Promise<string | null> {
  const scanner = await import("@tauri-apps/plugin-barcode-scanner");
  let permission = await scanner.checkPermissions();
  if (permission !== "granted") permission = await scanner.requestPermissions();
  if (permission !== "granted") throw new Error(t("companion.noCamera"));
  const result = await scanner.scan({ formats: [scanner.Format.QRCode], windowed: false });
  return result?.content ?? null;
}

let notifyAllowed: boolean | null = null;

/**
 * Mitteilung auf dem Handy, z. B. bei einer Rückfrage oder wenn ein
 * Feature-Ablauf fertig ist. Ohne Erlaubnis oder außerhalb von iOS/Android
 * passiert nichts; die App zeigt es dann nur selbst an.
 */
export async function notify(title: string, body: string): Promise<void> {
  if (!isMobile()) return;
  try {
    const n = await import("@tauri-apps/plugin-notification");
    if (notifyAllowed === null) {
      notifyAllowed = await n.isPermissionGranted();
      if (!notifyAllowed) notifyAllowed = (await n.requestPermission()) === "granted";
    }
    if (notifyAllowed) n.sendNotification({ title, body });
  } catch {
    notifyAllowed = false;
  }
}
