import type { AtWork, Message, Standing } from "#lib/lead";
import { Remote } from "#lib/remote.svelte";

// Die Pins am Handy (ADR-0144): ansehen, antworten, anhalten, fortsetzen. Spiegel
// der Rust-Typen aus crates/devwerft-core/src/lead/afar.rs.

export interface RemotePin extends Standing {
  title: string;
  report: string;
  /** Nachrichten, die er noch nicht gelesen hat. */
  unread: number;
  /** Kommt ohne den Menschen nicht weiter. */
  asks: boolean;
}

export interface RemoteBoard {
  /** Was die Leitung zuletzt sagte. */
  said: Omit<Message, "threads"> | null;
  threads: RemotePin[];
  /** So viele offene Pins zeigt nur der Rechner. */
  more: number;
  /** Die Leitung überlegt gerade. */
  busy: boolean;
  waits: Record<number, number[]>;
  at_work: Record<number, AtWork>;
}

export class RemotePins extends Remote<RemoteBoard> {
  protected look = (project: string) => ({ what: "pins", project }) as const;
  protected works = (view: RemoteBoard) => view.busy || view.threads.some((pin) => pin.state === "running");

  note(pin: number, text: string): Promise<boolean> {
    return this.decide((project) => ({ what: "pin-note", project, pin, text }));
  }

  /** Ohne `pin` hält alles an. */
  stop(pin: number | null = null): Promise<boolean> {
    return this.decide((project) => ({ what: "pin-stop", project, pin }));
  }

  /** Ohne `pin` geht alles Angehaltene weiter. */
  goOn(pin: number | null = null): Promise<boolean> {
    return this.decide((project) => ({ what: "pin-go-on", project, pin }));
  }
}
