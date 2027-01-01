// Wächter für veröffentlichte Produkte (ADR-0073). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/uptime und src-tauri/src/commands/uptime.rs.
import { invoke } from "#lib/tauri";
import type { Hidden } from "#lib/foreign";
import { ago } from "#lib/ideas";
import { i18n, said, t } from "#lib/i18n/index.svelte";
import type { JourneyState } from "#lib/journey";
import type { Guarding } from "#lib/serverGuard";

export interface Fault {
  name: string;
  code: string | null;
  place: string | null;
  route: string | null;
  count: number;
  first: number;
  last: number;
}

/** Woran es liegt, wenn es nicht das Programm ist (ADR-0150). Fehlt, wenn das unklar ist. */
export type Cause = "address" | "provider" | "files";

export type Trouble =
  | { trouble: "down"; code: number | null; cause?: Cause | null; since: number }
  | { trouble: "elsewhere"; cause?: Cause | null; since: number }
  | { trouble: "untrusted"; until: number | null; since: number }
  | { trouble: "certificate-soon"; until: number }
  | { trouble: "domain-soon"; name: string; until: number }
  | { trouble: "faults"; faults: Fault[] };

/** Wie es um die gemeldeten Fehler steht. */
export type MendReport =
  | { state: "underway"; waits: boolean }
  | { state: "ready"; at: number; left: number }
  | { state: "given-up"; reason: string };

export interface UptimeState {
  /** `null`, solange DEVwerft keine Adresse kennt. */
  url: string | null;
  own_address: boolean;
  /** Läuft auf dem eigenen Server, dort kann ein kleiner Wächter aufpassen (ADR-0164). */
  can_guard: boolean;
  guard: Guarding | null;
  enabled: boolean;
  domain: boolean;
  can_ask_domain: boolean;
  checked_at: number | null;
  /** Zuletzt klappte es nicht, der nächste Blick entscheidet. */
  unsure: boolean;
  certificate: { from: number; until: number } | null;
  /** `until` fehlt, wenn die Vergabestelle kein Datum nennt. */
  registration: { name: string; until: number | null } | null;
  tells_faults: boolean;
  troubles: Trouble[];
  /** Fehlt bei älteren Rechnern (ADR-0150). */
  repair?: { alone: boolean; report: MendReport | null } | null;
  /** Was Menschen im Produkt melden, Gleiches zusammen (ADR-0154). */
  reports: Topic[];
}

export interface Report {
  id: string;
  text: string;
  page: string | null;
  at: number;
  hidden: Hidden[];
}

/** Meldungen zur selben Sache, die neueste zuerst. */
export interface Topic {
  page: string | null;
  reports: Report[];
}

export interface UptimeChoice {
  enabled: boolean;
  domain: boolean;
  address: string | null;
}

export const uptimeApi = {
  get: (project: string) => invoke<UptimeState>("uptime_get", { project }),
  check: (project: string) => invoke<UptimeState>("uptime_check", { project }),
  save: (project: string, choice: UptimeChoice) => invoke<UptimeState>("uptime_save", { project, ...choice }),
  repair: (project: string) => invoke<UptimeState>("uptime_repair", { project }),
  repairAlone: (project: string, alone: boolean) => invoke<UptimeState>("uptime_repair_alone", { project, alone }),
  wishReports: (project: string, ids: string[], note: string) =>
    invoke<JourneyState | null>("uptime_reports_wish", { project, ids, note }),
  settleReports: (project: string, ids: string[]) => invoke<UptimeState>("uptime_reports_settle", { project, ids }),
};

export function day(seconds: number): string {
  return new Date(seconds * 1000).toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" });
}

/** Wann der Wächter zuletzt nachsah. „Min.“ bringt seinen Punkt schon mit. */
export function checkedText(at: number): string {
  return t("uptime.checked", { time: ago(at) }).replace(/\.\.$/, ".");
}

/** Was los ist, in einem Satz. */
export function troubleTitle(trouble: Trouble): string {
  switch (trouble.trouble) {
    case "down":
      return trouble.code === null ? t("uptime.down") : t("uptime.downCode", { code: trouble.code });
    case "untrusted":
      return trouble.until === null ? t("uptime.untrusted") : t("uptime.expired", { date: day(trouble.until) });
    case "certificate-soon":
      return t("uptime.certificateSoon", { date: day(trouble.until) });
    case "domain-soon":
      return t("uptime.domainSoon", { name: trouble.name, date: day(trouble.until) });
    default:
      return t(`uptime.${trouble.trouble}`);
  }
}

/** Was hilft. Beim eigenen Server kann nur der Mensch selbst etwas tun. */
export function troubleHelp(trouble: Trouble, server: boolean): string {
  if ("cause" in trouble && trouble.cause) return t(`uptime.cause.${trouble.cause}`);
  switch (trouble.trouble) {
    case "down":
    case "elsewhere":
      return t(server ? "uptime.help.server" : `uptime.help.${trouble.trouble}`);
    case "untrusted":
    case "certificate-soon":
      return t(server ? "uptime.help.certificateServer" : "uptime.help.certificate");
    default:
      return t(`uptime.help.${trouble.trouble}`);
  }
}

/** Hilft es, die Seite noch einmal zu übertragen? Bei Störungen an Adresse oder Anbieter nicht. */
export function republishHelps(trouble: Trouble): boolean {
  if (trouble.trouble !== "down" && trouble.trouble !== "elsewhere") return false;
  return !trouble.cause || trouble.cause === "files";
}

/** Hilft auf dem eigenen Server ein Neustart? Bei einer verlorenen Adresse nicht. */
export function restartHelps(trouble: Trouble): boolean {
  if (trouble.trouble === "faults" || trouble.trouble === "domain-soon") return false;
  return !("cause" in trouble && trouble.cause);
}

/** Wie weit die Reparatur ist, in ganzen Sätzen. */
export function repairText(report: MendReport): string {
  if (report.state === "underway") return t(report.waits ? "uptime.repair.waits" : "uptime.repair.works");
  if (report.state === "given-up") return t("uptime.repair.givenUp", { reason: said(report.reason) });
  const left = report.left ? ` ${t("uptime.repair.left", { count: report.left })}` : "";
  return `${t("uptime.repair.ready")}${left}`;
}

/** Kümmert sich der Agent gerade um alles, was gestört ist? Dann braucht es den Menschen nicht. */
export function beingRepaired(view: Pick<UptimeState, "troubles" | "repair">): boolean {
  const only = view.troubles.length === 1 && view.troubles[0].trouble === "faults";
  return only && view.repair?.report?.state === "underway";
}

/** Lohnt sich der Knopf „Fehler reparieren lassen“? */
export function canRepair(report: MendReport | null | undefined): boolean {
  return !report || report.state === "given-up";
}

/** Startet ein Paket auf dem eigenen Server neu. Ohne `DOMAIN` lehnt Docker ab. */
export function restartCommand(url: string): string {
  return `DOMAIN=${new URL(url).hostname} docker compose up -d --force-recreate`;
}

/** Wie oft, wo und wann zuletzt etwas gemeldet wurde. */
export function topicText({ page, reports }: Topic): string {
  return [
    t("uptime.report.count", { count: reports.length }),
    page && t("uptime.report.page", { page }),
    ago(reports[0].at),
  ]
    .filter(Boolean)
    .join(", ");
}

export function faultText(fault: Fault): string {
  const name = fault.code ? `${fault.name} (${fault.code})` : fault.name;
  return [
    name,
    fault.place && t("uptime.fault.place", { place: fault.place }),
    fault.route && t("uptime.fault.route", { route: fault.route }),
    t("uptime.fault.count", { count: fault.count }),
  ]
    .filter(Boolean)
    .join(", ");
}

/**
 * Der Wunsch, aus dem der Agent die Reparatur baut. Die Angaben kommen aus dem
 * Netz; der Kern lässt nur durch, was es im Projekt wirklich gibt.
 */
export function faultWish(faults: Fault[]): string {
  return `${t("uptime.wish")}\n${faults.map((f) => `- ${faultText(f)}`).join("\n")}`;
}
