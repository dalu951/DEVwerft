// Pflegebericht (ADR-0128): macht aus den Angaben des Kerns Sätze ohne
// Fachwörter. Spiegel der Rust-Typen aus crates/devwerft-core/src/journey/report.rs.
import { said, t } from "#lib/i18n/index.svelte";

export interface Gap {
  block: string;
  versions: string[];
  ids: string[];
  severity: "critical" | "high" | "moderate" | "low" | "unknown";
  /** Es gibt für alles davon eine reparierte Fassung. */
  fixable: boolean;
  /** Der Baustein selbst ist als Schadsoftware gemeldet. */
  harmful: boolean;
}

export interface Renewal {
  at: number;
  blocks: { block: string; from: string; to: string }[];
  closed: string[];
}

export interface CareReport {
  at: number;
  checks: number;
  blocks: number;
  access: boolean;
  /** Funktionen, die beim Probelauf klappten. */
  tried: number;
  offline: boolean;
  unchecked: string[];
  gaps: Gap[];
  open: string[];
  left_out: string | null;
  renewal: Renewal | null;
}

/** Ein offener Punkt: worum es geht, was es bedeutet und was damit geschieht. */
export interface OpenPoint {
  title: string;
  meaning: string[];
  /** Für alle, die es genau wissen wollen. */
  links: { label: string; url: string }[];
  detail: string | null;
}

export function checkedLines(r: CareReport): string[] {
  return [
    ...(r.checks ? [t("careReport.checked.tests", { count: r.checks })] : []),
    ...(r.tried ? [t("careReport.checked.tried", { count: r.tried })] : []),
    ...(r.blocks ? [t("careReport.checked.blocks", { count: r.blocks })] : []),
    t("careReport.checked.secrets"),
    ...(r.access ? [t("careReport.checked.access")] : []),
  ];
}

function gapPoint(gap: Gap, cares: boolean): OpenPoint {
  const urgent = gap.severity === "critical" || gap.severity === "high";
  const weight = gap.severity === "unknown" ? "unknown" : urgent ? "urgent" : "calm";
  const next = gap.fixable ? "stuck" : cares ? "waiting" : "attended";
  return {
    title: t(gap.harmful ? "careReport.harmful.title" : "careReport.gap.title", { block: gap.block }),
    meaning: gap.harmful
      ? [t("careReport.harmful.meaning"), t("careReport.harmful.next")]
      : [t("careReport.gap.meaning"), t(`careReport.gap.${weight}`), t(`careReport.gap.${next}`)],
    links: gap.ids.map((id) => ({ label: id, url: `https://osv.dev/vulnerability/${encodeURIComponent(id)}` })),
    detail: t("careReport.gap.version", { block: gap.block, version: gap.versions.join(", ") }),
  };
}

/** Alles Offene, das Wichtigste zuerst. Ohne `cares` sieht DEVwerft nicht von selbst nach (ADR-0081). */
export function openPoints(r: CareReport, cares: boolean): OpenPoint[] {
  const points = r.gaps.map((gap) => gapPoint(gap, cares));
  const plain = (title: string, meaning: string, detail: string | null = null) =>
    points.push({ title, meaning: [meaning], links: [], detail });
  for (const name of r.open) plain(said(name), t("careReport.open.meaning"));
  if (r.unchecked.length) {
    const how = r.offline ? "offline" : "unreadable";
    plain(t(`careReport.${how}.title`), t(`careReport.${how}.meaning`), r.unchecked.join(", "));
  }
  if (r.left_out !== null) plain(t("careReport.leftOut.title"), t("careReport.leftOut.meaning"), said(r.left_out));
  return points;
}

/** Das Ergebnis in einem Satz. */
export function reportSummary(r: CareReport): string {
  const open = openPoints(r, true).length;
  return open ? t("careReport.sum.open", { count: open }) : t("careReport.sum.fine");
}

export function renewalLines({ blocks, closed }: Renewal): string[] {
  return [
    ...(blocks.length ? [t("careReport.renewed.blocks", { count: blocks.length })] : []),
    ...(closed.length ? [t("careReport.renewed.closed", { count: closed.length, names: closed.join(", ") })] : []),
  ];
}
