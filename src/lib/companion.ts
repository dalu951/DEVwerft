import { i18n, t, said } from "#lib/i18n/index.svelte";
import { Channel, invoke } from "#lib/tauri";
import type { Answer, SessionEvent } from "#lib/harness";
import type { FlowEvent } from "#lib/flow";
import type { Ask } from "#lib/talk.svelte";
import { consent } from "#lib/consent.svelte";
import type { DemoDesktop } from "#lib/demo/desktop";

// Spiegel der Rust-Typen aus mobile/src-tauri und crates/devwerft-link
export interface SessionSummary {
  id: number;
  task: string;
  running: boolean;
  /** Geführter Feature-Ablauf statt freier Sitzung. */
  flow: boolean;
  /** Offene Freigaben und Fragen (ADR-0026). */
  open: SessionEvent[];
  /** Kennung im Verlauf, gleich für alle Aufträge einer Unterhaltung (ADR-0078). */
  conversation?: string | null;
  /** Stand eines Ablaufs für ein Handy, das kurz weg war (ADR-0101). */
  progress?: FlowEvent[];
}

/** Arbeit, die an einer Nutzungsgrenze steht (ADR-0103). Zeiten in Unix-Sekunden. */
export interface PausedWork {
  /** Verlaufs-ID, bei freien Sitzungen gleich `SessionSummary.conversation`. */
  id: string;
  session: number | null;
  task: string;
  project: string;
  agent: string;
  /** Bis dahin nimmt der Anbieter nichts an, falls bekannt. */
  until: number | null;
  /** Dann geht es von selbst weiter. */
  at: number | null;
}

export type RemoteStartKind = "session" | "flow";

export interface ProjectBrief {
  id: string;
  name: string;
  branch: string | null;
  dirty: number;
  running: number;
  /** „Mein Produkt“ gibt es hier und ist freigegeben. Fehlt bei älteren Rechnern. */
  product?: boolean;
  product_waits?: boolean;
  /** Dann geht „Mein Produkt“ nach einer Nutzungsgrenze von selbst weiter. */
  product_resumes?: number | null;
  /** Läuft das veröffentlichte Produkt noch (ADR-0144)? Fehlt bei älteren Rechnern. */
  online?: OnlineBrief | null;
  pins?: PinsBrief | null;
}

export interface OnlineBrief {
  /** Ein neuerer Rechner kennt vielleicht mehr. */
  state: "soon" | "good" | "unsure" | "bad" | (string & {});
  checked_at: number | null;
}

/** Offene Pins der Projektleitung. `waits` kommen ohne den Menschen nicht weiter. */
export interface PinsBrief {
  open: number;
  running: number;
  waits: number;
}

/** Ereignis einer Sitzung oder, eingepackt, eines Feature-Ablaufs. */
export type FeedEvent = SessionEvent | { kind: "flow"; event: FlowEvent };

/** Was der Rechner freigegeben hat. Was fehlt, kann er noch nicht. */
export type Abilities = Partial<Record<"history" | "follow-up" | "product" | "decide" | "changes" | "explain" | "begin" | "pins" | "steer", boolean>>;

export type ToCompanion =
  | { type: "welcome"; desktop: string }
  | { type: "rejected"; reason: string }
  | { type: "status"; desktop: string; sessions: SessionSummary[]; paused?: PausedWork[] }
  | { type: "event"; session: number; event: FeedEvent }
  | { type: "projects"; projects: ProjectBrief[]; remote_control: boolean; abilities?: Abilities }
  | { type: "reply"; id: number; data: unknown; error: string | null }
  | { type: "action-result"; ok: boolean; session: number | null; message: string }
  | { type: "error"; message: string }
  /** Von einem neueren Desktop. */
  | { type: "unknown" };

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

const ASK_TIMEOUT = 30_000;
/** So lange darf ein Agent an einer Erklärung schreiben. */
const EXPLAIN_TIMEOUT = 300_000;
const explains = (ask: Ask) => ask.what === "explain-request" || ask.what === "explain-picture";
const begins = (ask: Ask) => ask.what === "begin" || ask.what === "begin-photo";
let lastAsk = 0;
const asked = new Map<number, { done: (data: unknown) => void; fail: (err: Error) => void }>();

/** Der Rechner hat geantwortet, aber abgelehnt. Bei jedem anderen Fehler ist offen, was ankam. */
export class Refused extends Error {}

/** Stellt eine Antwort des Rechners zu. */
function settle(id: number, data: unknown, error: string | null) {
  const waiting = asked.get(id);
  if (error === null) waiting?.done(data);
  else waiting?.fail(new Refused(said(error)));
}

/** Statt des echten Rechners, solange die Vorführung läuft. */
let demo: DemoDesktop | null = null;

const call = <T>(...args: Parameters<typeof invoke>): Promise<T> =>
  demo ? (demo.call(args[0], args[1] as Record<string, unknown>) as Promise<T>) : invoke<T>(...args);

/** Führt diese Anfrage dazu, dass ein KI-Anbieter etwas vom Handy bekommt? */
function reachesAi(ask: Ask): boolean {
  if (ask.what === "product-step") return ask.step.do !== "pause";
  return explains(ask) || ask.what === "follow-up" || ask.what === "send-waiting" || ask.what === "resume" || ask.what === "pin-note" || ask.what === "pin-go-on" || begins(ask);
}

/** Ohne Zustimmung geht nichts an eine KI (ADR-0094). */
async function permit() {
  if (!(await consent.ask())) throw new Refused(t("consent.refused"));
}

export const companion = {
  info: () => call<Info>("companion_info"),
  pair: (ticket: string) => call<Info>("companion_pair", { ticket, device: deviceName() }),
  connect: (onUpdate: (u: Update) => void) => {
    const updates = new Channel<Update>();
    updates.onmessage = (u) => {
      if (u.kind === "message" && u.message.type === "reply") {
        settle(u.message.id, u.message.data, u.message.error);
        return;
      }
      if (u.kind === "disconnected") {
        for (const waiting of asked.values()) waiting.fail(new Error(t("mobile.lost")));
      }
      onUpdate(u);
    };
    return call<void>("companion_connect", { device: deviceName(), updates });
  },
  refresh: () => call<void>("companion_refresh"),
  projects: () => call<void>("companion_projects"),
  start: async (projectId: string, kind: RemoteStartKind, task: string, harness: string | null) => {
    await permit();
    return call<void>("companion_start", { projectId, kind, task, harness });
  },
  stop: (session: number) => call<void>("companion_stop", { session }),
  answer: async (session: number, request: string, answer: Answer) => {
    await permit();
    return call<void>("companion_answer", { session, request, answer });
  },
  /** Fragt den Rechner und wartet auf seine Antwort (ADR-0078). */
  ask: async <T>(ask: Ask): Promise<T> => {
    if (reachesAi(ask)) await permit();
    const id = ++lastAsk;
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const reply = new Promise<unknown>((done, fail) => {
        asked.set(id, { done, fail });
        timer = setTimeout(() => fail(new Error(t("mobile.noReply"))), explains(ask) ? EXPLAIN_TIMEOUT : ASK_TIMEOUT);
      });
      // Scheitert das Senden, soll die Antwort niemandem fehlen.
      reply.catch(() => {});
      await call<void>("companion_ask", { id, ask });
      return (await reply) as T;
    } finally {
      clearTimeout(timer);
      asked.delete(id);
    }
  },
  disconnect: () => call<void>("companion_disconnect"),
  forget: () => call<void>("companion_forget"),
  /** Öffnet Datenschutzerklärung oder Meldeformular, am Handy innerhalb der App. */
  open: (page: "privacy" | "report") => invoke<void>("companion_open", { page, locale: i18n.locale }),
  /** Vorführung ohne Rechner (ADR-0094). Sie endet auch mit der App. */
  rehearse: async (on: boolean) => {
    demo = on ? new (await import("#lib/demo/desktop")).DemoDesktop() : null;
    consent.rehearse(on);
  },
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
