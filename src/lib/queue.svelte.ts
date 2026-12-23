import { invoke, type Channel } from "@tauri-apps/api/core";
import type { Selection } from "#lib/attachments.svelte";
import type { SessionEvent, SessionRequest } from "#lib/harness";

// Nachsteuern, während der Agent arbeitet (ADR-0070). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/history/queue.rs und src-tauri/src/commands/sessions.rs.

export interface Queued {
  id: string;
  text: string;
  files?: string[];
  /** Schon gesagt, vom Agenten aber noch nicht gelesen. */
  said: boolean;
}

/** Was die App selbst zu einer laufenden Sitzung meldet. */
export type QueueUpdate =
  /** `goes_on`: Nach dem Ende, das gleich folgt, startet der nächste Auftrag. */
  | { kind: "queue"; items: Queued[]; goes_on: boolean }
  /** Eine Nachricht ist beim Agenten, mit `process_id` in einem neuen Lauf. */
  | { kind: "task"; text: string; files: string[]; process_id: number | null }
  /** Der Agent ist mit der letzten Nachricht nicht gestartet, sie wartet wieder. */
  | { kind: "returned" }
  /** Der Stand vor dem letzten Auftrag (ADR-0075). */
  | { kind: "checkpoint"; id: string };

export type SessionUpdate = SessionEvent | QueueUpdate;

export const queueApi = {
  /** ID der Nachricht, `null`: Der Agent ist gerade fertig geworden. */
  add: (historyId: string, text: string, attachments: Selection | null) =>
    invoke<string | null>("session_queue_add", { historyId, text, attachments }),
  move: (historyId: string, id: string, to: number) => invoke<Queued[]>("session_queue_move", { historyId, id, to }),
  remove: (historyId: string, id: string) => invoke<Queued[]>("session_queue_remove", { historyId, id }),
  /** Sagt es dem Agenten mitten in der Arbeit. */
  say: (historyId: string, id: string) => invoke<void>("session_queue_say", { historyId, id }),
  /** Macht nach einer Pause mit der vordersten Nachricht weiter. */
  send: (
    historyId: string,
    request: SessionRequest,
    hooks: boolean,
    onEvent: Channel<SessionUpdate>,
    overBudget: boolean,
  ) => invoke<void>("session_queue_send", { historyId, request, hooks, onEvent, overBudget }),
};

/** Zurückgeholter Text kommt vor das, was inzwischen im Feld steht. */
export function joinDrafts(back: string, draft: string): string {
  return draft.trim() ? `${back}\n\n${draft}` : back;
}

/**
 * Ob in der Sitzung gerade gearbeitet wird. Zwischen zwei Aufträgen aus der
 * Warteschlange endet ein Lauf, die Sitzung aber nicht.
 */
export class Turns {
  running = $state(false);
  processId = $state<number | null>(null);
  /** Der letzte Lauf ist zu Ende, der nächste hat noch nicht begonnen. */
  between = $state(false);
  #goesOn = false;

  /** `true`, wenn die Sitzung damit zu Ende ist. */
  queue(goesOn: boolean): boolean {
    this.#goesOn = goesOn;
    if (goesOn || !this.between) return false;
    this.stop();
    return true;
  }

  /** Der nächste Auftrag aus der Warteschlange wird vorbereitet. */
  expect() {
    this.running = true;
    this.between = true;
    this.processId = null;
  }

  start(processId: number) {
    this.running = true;
    this.between = false;
    this.processId = processId;
  }

  /** `true`, wenn die Sitzung damit zu Ende ist. */
  finished(): boolean {
    if (this.#goesOn) {
      this.between = true;
      return false;
    }
    this.stop();
    return true;
  }

  stop() {
    this.running = false;
    this.between = false;
    this.processId = null;
    this.#goesOn = false;
  }
}
