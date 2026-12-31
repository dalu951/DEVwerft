// Wann von selbst gebaut wird (ADR-0149). Spiegel von crates/devwerft-core/src/journey/hours.rs.

export interface TimeOfDay {
  hour: number;
  minute: number;
}

/** Feste Arbeitszeiten, auch über Mitternacht. */
export interface Hours {
  from: TimeOfDay;
  to: TimeOfDay;
}

/** Vorschlag, solange noch keine Arbeitszeiten gelten. */
export const NIGHT: Hours = { from: { hour: 22, minute: 0 }, to: { hour: 6, minute: 0 } };

const pad = (n: number) => String(n).padStart(2, "0");

/** So steht eine Uhrzeit in einem Zeitfeld. */
export function shownTime({ hour, minute }: TimeOfDay): string {
  return `${pad(hour)}:${pad(minute)}`;
}

/** Manche Zeitfelder liefern auch Sekunden. `null`, solange nichts Ganzes dasteht. */
export function readTime(text: string): TimeOfDay | null {
  const [, hour, minute] = /^(\d{1,2}):(\d{2})(?::\d{2})?$/.exec(text) ?? [];
  const time = { hour: Number(hour), minute: Number(minute) };
  return time.hour < 24 && time.minute < 60 ? time : null;
}

/** Vorschlag für heute Nacht: 23 Uhr. Ist es dafür zu spät, die übernächste volle Stunde. */
export function nightTime(now = new Date()): TimeOfDay {
  const hour = now.getHours();
  return { hour: hour >= 22 || hour < 4 ? (hour + 2) % 24 : 23, minute: 0 };
}

/** Wann die Uhr das nächste Mal so steht (Unix-Sekunden), für die Anzeige. Es gilt, was der Rechner beim Vormerken ausrechnet. */
export function nextTime({ hour, minute }: TimeOfDay, now = new Date()): number {
  const at = new Date(now);
  at.setHours(hour, minute, 0, 0);
  if (at <= now) at.setDate(at.getDate() + 1);
  return Math.floor(at.getTime() / 1000);
}
