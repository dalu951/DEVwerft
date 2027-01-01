// Sicherheitslücken in der Fassung, die online steht (ADR-0162). Spiegel der
// Rust-Typen aus crates/devwerft-core/src/publish/shield.rs und
// src-tauri/src/commands/shield.rs.
import type { Gap } from "#lib/careReport";
import { said, t } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

export type Refused =
  | { why: "open" | "conflicts" | "blocked" | "setback" }
  | { why: "failed"; message: string };

/** Warum DEVwerft trotz eingeschalteter Automatik fragt. */
export type Hold = { hold: "changes" | "checks" | "look" } | { hold: "refused"; refused: Refused };

export type Standing =
  | { state: "unknown" }
  | { state: "fine"; blocks: number; unchecked: boolean }
  | { state: "ready"; commit: string; closes: Gap[]; left: Gap[] }
  | { state: "open"; gaps: Gap[] };

export type ShieldState = Standing & {
  /** Läuft auf dem eigenen Server. Dorthin geht nichts ohne den Menschen. */
  server: boolean;
  /** DEVwerft bringt es auf Knopfdruck dorthin (ADR-0163). */
  direct: boolean;
  alone: boolean;
  hold: Hold | null;
  checked_at: number | null;
  /** Zuletzt kam keine Auskunft. */
  missed: boolean;
  /** Die Pflege kümmert sich von selbst um Korrekturen. */
  cares: boolean;
  /** Am Produkt wird gerade gearbeitet. */
  working: boolean;
};

export const shieldApi = {
  /** `null`, solange nichts online steht. */
  get: (project: string) => invoke<ShieldState | null>("shield_get", { project }),
  check: (project: string) => invoke<ShieldState | null>("shield_check", { project }),
  /** Baut reparierte Bausteine gleich ein und prüft das Produkt. */
  mend: (project: string) => invoke<ShieldState | null>("shield_mend", { project }),
  alone: (project: string, alone: boolean) => invoke<ShieldState | null>("shield_alone", { project, alone }),
};

export const names = (gaps: Gap[]) => gaps.map((gap) => gap.block).join(", ");

export const link = (id: string) => `https://osv.dev/vulnerability/${encodeURIComponent(id)}`;

/** Welche Lücken die Karte zeigt. */
export function gapsOf(view: Standing): Gap[] {
  if (view.state === "ready") return [...view.closes, ...view.left];
  return view.state === "open" ? view.gaps : [];
}

/** Muss der Mensch die Fassung selbst auf den Server bringen? */
export const handOver = (view: Pick<ShieldState, "server" | "direct">) => view.server && !view.direct;

/** Lohnt sich der Knopf, der die Korrektur gleich einbaut? */
export const canMend = (view: ShieldState) => view.state === "open" && !view.working && view.gaps.some((gap) => gap.fixable && !gap.harmful);

/** Was als Nächstes geschieht, Satz für Satz. */
export function nextSteps(view: ShieldState): string[] {
  if (view.state === "ready") {
    const alone = view.alone && !view.server && !view.hold;
    return [
      t(alone ? "shield.ready.alone" : handOver(view) ? "shield.ready.server" : "shield.ready"),
      ...(view.hold ? [holdText(view.hold)] : []),
      ...(view.left.length ? [t("shield.left", { names: names(view.left) })] : []),
    ];
  }
  if (view.state !== "open") return [];
  if (view.gaps.some((gap) => gap.harmful)) return [t(handOver(view) ? "shield.harmful.server" : "shield.harmful")];
  if (!view.gaps.some((gap) => gap.fixable)) return [t("shield.waiting")];
  return [t(view.working ? "shield.working" : view.cares ? "shield.cares" : "shield.attended")];
}

export function holdText(hold: Hold): string {
  if (hold.hold !== "refused") return t(`shield.hold.${hold.hold}`);
  if (hold.refused.why === "failed") return t("shield.hold.failed", { reason: said(hold.refused.message) });
  return t(`shield.hold.${hold.refused.why}`);
}

/** Der ruhige Satz, wenn nichts zu tun ist. */
export function calmText(view: ShieldState): string {
  if (view.state === "fine") {
    const fine = view.blocks ? t("shield.fine", { count: view.blocks }) : t("shield.fine.none");
    return view.unchecked ? `${fine} ${t("shield.unchecked")}` : fine;
  }
  return t(view.missed ? "shield.missed" : "shield.soon");
}
