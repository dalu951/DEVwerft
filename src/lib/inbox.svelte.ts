import { invoke } from "#lib/tauri";
import { listen } from "@tauri-apps/api/event";
import type { Answer, SessionEvent } from "#lib/harness";
import type { Week } from "#lib/week";
import { t, type MessageKey } from "#lib/i18n/index.svelte";

// Posteingang „Wartet auf dich“ (ADR-0062). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/inbox und src-tauri/src/commands/inbox.rs.

export type InboxKind = "question" | "approval" | "live" | "ci" | "review" | "paused" | "done" | "tip";
export type InboxReason =
  | "agent-asks"
  | "agent-wants-permission"
  | "confirm"
  | "stuck"
  | "agent"
  | "secrets"
  | "keys"
  | "overslept"
  | "problem"
  | "budget"
  | "damaged"
  | "trust"
  | "account"
  | "ci-red"
  | "review-ready"
  | "replies-ready"
  | "finished"
  | "tidy-ready"
  | "failed"
  | "limit-reached"
  | "cut-off"
  | "unanswered"
  | "product-ready"
  | "model-ready"
  | "model-failed"
  | "interrupted"
  | "site-down"
  | "site-elsewhere"
  | "certificate-invalid"
  | "certificate-soon"
  | "domain-soon"
  | "site-faults"
  | "fix-ready"
  | "gap-ready"
  | "gap-harmful"
  | "gap-closed"
  | "gap-shaky"
  | "site-reports"
  | "repeated";
export type InboxPlace = "session" | "flow" | "parallel" | "product" | "ci" | "reviews" | "trust" | "budget" | "models" | "live" | "automation" | "upgrade" | "health" | "lead" | "reports" | "shield";

export interface InboxItem {
  id: string;
  kind: InboxKind;
  reason: InboxReason;
  /** `null`, wenn es alle Projekte betrifft. */
  project: string | null;
  project_name: string;
  subject: string;
  detail: string;
  at: number;
  place: InboxPlace;
  record: string | null;
  ask: { session: number; request: SessionEvent } | null;
}

export interface InboxView {
  open: InboxItem[];
  later: (InboxItem & { until: number })[];
  /** Der Wochenüberblick, bis er gelesen ist (ADR-0147). */
  week?: Week | null;
}

export interface InboxSettings {
  desktop: boolean;
  week: boolean;
  /** Auf wiederholte Aufträge achten (ADR-0159). */
  repeats: boolean;
  push: { enabled: boolean; address: string };
  has_token: boolean;
  push_error: string | null;
}

export interface NewInboxSettings {
  desktop: boolean;
  week: boolean;
  /** Auf wiederholte Aufträge achten (ADR-0159). */
  repeats: boolean;
  push: boolean;
  address: string;
  /** `null` lässt den gespeicherten Schlüssel, leer entfernt ihn. */
  token: string | null;
}

export const inboxApi = {
  view: () => invoke<InboxView>("inbox_view"),
  snooze: (id: string, until: number | null) => invoke<InboxView>("inbox_snooze", { id, until }),
  dismiss: (ids: string[]) => invoke<InboxView>("inbox_dismiss", { ids }),
  readWeek: () => invoke<InboxView>("inbox_week_read"),
  settings: () => invoke<InboxSettings>("inbox_settings"),
  saveSettings: (settings: NewInboxSettings) => invoke<InboxSettings>("inbox_settings_save", { settings }),
  testPush: () => invoke("inbox_push_test"),
  language: (language: string) => invoke("inbox_language", { language }),
  answer: (session: number, request: string, answer: Answer) =>
    invoke("session_answer", { id: session, request, answer }),
};

/** Hier steht Arbeit still: Abhaken geht nicht, nur antworten oder verschieben. */
export const blocks = (item: InboxItem) => item.kind === "question" || item.kind === "approval";

/** Die Arbeit liegt halb fertig da und kann weitergehen. */
const PAUSED: InboxReason[] = ["limit-reached", "cut-off", "unanswered"];
export const paused = (item: InboxItem) => PAUSED.includes(item.reason);

export const reasonLabel = (reason: InboxReason) => t(`inbox.reason.${reason}` as MessageKey);
export const kindLabel = (kind: InboxKind) => t(`inbox.kind.${kind}`);

/** Der Bereich der App, in dem es weitergeht. */
export function sectionOf(place: InboxPlace) {
  switch (place) {
    case "product":
    case "live":
    case "reports":
    case "shield":
      return "Mein Produkt";
    case "ci":
    case "trust":
      return "Übersicht";
    case "reviews":
    case "upgrade":
    case "health":
      return "Repo-Pflege";
    case "automation":
      return "Automationen";
    case "lead":
      return "Projektleitung";
    case "budget":
    case "models":
      return "Modelle";
    default:
      return "Sitzungen";
  }
}

/** Wann Verschobenes wiederkommt (Unix-Sekunden). */
export function snoozeUntil(choice: "hour" | "tomorrow", now = new Date()): number {
  const until = new Date(now);
  if (choice === "hour") until.setHours(until.getHours() + 1);
  else {
    until.setDate(until.getDate() + 1);
    until.setHours(8, 0, 0, 0);
  }
  return Math.floor(until.getTime() / 1000);
}

/** Ein Thema, das niemand errät: Wer es kennt, kann die Hinweise mitlesen. */
export function suggestAddress(): string {
  const bytes = globalThis.crypto.getRandomValues(new Uint8Array(15));
  return `https://ntfy.sh/${[...bytes].map((b) => b.toString(16).padStart(2, "0")).join("")}`;
}

/** Was gerade auf dem Bildschirm ist. */
export interface Shown {
  place: InboxPlace;
  /** `null` bei Bereichen für alle Projekte. */
  project: string | null;
  record: string | null;
}

/** Fertiges, das der Mensch gerade vor sich hat. */
export function seenBy(items: InboxItem[], shown: Shown | null): string[] {
  if (!shown) return [];
  return items
    .filter(
      (i) => i.kind === "done" && i.place === shown.place && i.project === shown.project && i.record === shown.record,
    )
    .map((i) => i.id);
}

class Inbox {
  open = $state<InboxItem[]>([]);
  later = $state<InboxView["later"]>([]);
  week = $state<Week | null>(null);
  /** Eine bestimmte Sitzung, ein Ablauf oder ein Reiter, der sich öffnen soll. */
  target = $state<Shown | null>(null);
  #shown: Shown | null = null;

  set(view: InboxView | null) {
    if (!view) return;
    this.open = view.open;
    this.later = view.later;
    this.week = view.week ?? null;
    this.#clearSeen();
  }

  /** Hält sich aktuell. Gibt die Funktion zum Beenden zurück. */
  start(): () => void {
    let stopped = false;
    let unlisten: (() => void) | null = null;
    let news = false;
    const focus = () => this.#clearSeen();
    // Erst zuhören, dann lesen, damit dazwischen nichts verloren geht.
    listen<InboxView>("inbox-changed", (e) => {
      news = true;
      this.set(e.payload);
    })
      .then((stop) => {
        if (stopped) return stop();
        unlisten = stop;
        return inboxApi.view().then((view) => {
          // Kam inzwischen eine Meldung, ist die Antwort womöglich älter als sie.
          if (!stopped && !news) this.set(view);
        });
      })
      .catch(() => {
        // Ohne Backend (z. B. im Browser) bleibt der Posteingang leer.
      });
    globalThis.addEventListener?.("focus", focus);
    return () => {
      stopped = true;
      unlisten?.();
      globalThis.removeEventListener?.("focus", focus);
    };
  }

  /** Eine Ansicht sagt, was sie zeigt, und beim Verlassen `null`. */
  show(shown: Shown | null) {
    this.#shown = shown;
    this.#clearSeen();
  }

  take(project: string, places: InboxPlace[]): Shown | null {
    const target = this.target;
    if (!target || target.project !== project || !places.includes(target.place)) return null;
    this.target = null;
    return target;
  }

  async dismiss(ids: string[]) {
    this.set(await inboxApi.dismiss(ids));
  }

  async snooze(id: string, until: number | null) {
    this.set(await inboxApi.snooze(id, until));
  }

  async readWeek() {
    this.set(await inboxApi.readWeek());
  }

  #clearSeen() {
    if (globalThis.document && !globalThis.document.hasFocus()) return;
    const ids = seenBy(this.open, this.#shown);
    if (!ids.length) return;
    this.open = this.open.filter((i) => !ids.includes(i.id));
    inboxApi.dismiss(ids).catch(() => {});
  }
}

export const inbox = new Inbox();
