// Verratene Schlüssel geführt austauschen (ADR-0142).
import { i18n, t, type MessageKey } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

export interface LeakPlace {
  file: string;
  line: number;
}

export interface LeakOrigin extends LeakPlace {
  commit: string;
  at: number;
}

export type Verdict = "revoked" | "harmless";

export interface LeakProvider {
  id: string;
  name: string;
  /** Hier entsteht der neue Schlüssel. */
  create: string;
  /** Hier wird der alte gesperrt. */
  revoke: string;
}

/** Ein gefundener Schlüssel. Ihn selbst kennt die Oberfläche nie. */
export interface Leak {
  id: string;
  rule: string;
  /** Höchstens die letzten vier Zeichen. */
  tail: string;
  /** Der früheste Commit. Fehlt, solange der Schlüssel in keinem steht. */
  origin: LeakOrigin | null;
  /** Wo er heute noch steht. */
  current: LeakPlace[];
  settled: { verdict: Verdict; at: number } | null;
  provider: LeakProvider | null;
}

export interface Leaks {
  list: Leak[];
  /** Der Verlauf ist nicht vollständig hier. */
  shallow: boolean;
}

export const leaksApi = {
  scan: (project: string) => invoke<Leaks>("leaks_scan", { project }),
  /** Ohne `verdict` ist der Fund wieder offen. */
  settle: (project: string, id: string, verdict: Verdict | null) => invoke<Leaks>("leaks_settle", { project, id, verdict }),
};

export const openLeaks = (leaks: Leaks | null): Leak[] => leaks?.list.filter((leak) => !leak.settled) ?? [];

/** Wie der Schlüssel heißt, etwa „Schlüssel für GitHub, endet auf Zz9Q“. */
export function leakTitle(leak: Leak): string {
  const kind = leak.provider
    ? t("leaks.kind.provider", { provider: leak.provider.name })
    : t(leak.rule === "Privater Schlüssel" ? "leaks.kind.private" : "leaks.kind.plain");
  return leak.tail ? t("leaks.ends", { kind, tail: leak.tail }) : kind;
}

export function leakOrigin(origin: LeakOrigin): string {
  const date = new Date(origin.at * 1000).toLocaleDateString(i18n.locale, { day: "2-digit", month: "2-digit", year: "numeric" });
  return t("leaks.origin", { date, file: origin.file, line: origin.line, commit: origin.commit });
}

/** Schritte in Worten, für unbekannte Anbieter allgemein. */
export function leakStep(leak: Leak, step: "create" | "revoke"): string {
  return t(`leaks.${step}.${leak.provider?.id ?? "other"}` as MessageKey);
}

/** Auftrag an den Agenten, den Schlüssel aus dem Code zu nehmen. Nennt ihn nicht. */
export function leakWish(leak: Leak): string {
  const files = [...new Set(leak.current.map((place) => place.file))].join(", ");
  return leak.provider ? t("leaks.wish", { service: leak.provider.name, files }) : t("leaks.wishPlain", { files });
}
