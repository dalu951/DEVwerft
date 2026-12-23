// Bedienbarkeit gebauter Produkte (ADR-0072). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/trial/usable.rs.
import { t } from "#lib/i18n/index.svelte";

export type BarrierKind =
  | "contrast"
  | "names"
  | "pictures"
  | "keyboard"
  | "focus"
  | "touch"
  | "zoom"
  | "language"
  | "structure";

export interface BarrierPlace {
  /** Leer bei Elementen ohne Text. */
  label: string;
  element: "picture" | "button" | "link" | "field" | "page" | "part";
  selector: string;
  /** Die Funktion, auf deren Seite es auffiel, sonst die Startseite. */
  feature: string | null;
  dark: boolean;
  phone: boolean;
  detail: string;
}

export interface Usability {
  barriers: { kind: BarrierKind; rule: string; help: string; places: BarrierPlace[] }[];
  /** Texte, deren Kontrast sich nicht messen ließ. */
  unsure: string[];
  partial: boolean;
}

/** Was keine Maschine beurteilen kann. */
export const HUMAN_CHECKS = ["words", "order", "names", "reader", "media"] as const;

export function barrierPlaces(u: Usability): number {
  return u.barriers.reduce((sum, b) => sum + b.places.length, 0);
}

/** Alle Stellen je Art. Mehrere Regeln können dieselbe Art betreffen. */
export function barrierGroups(u: Usability): { kind: BarrierKind; places: BarrierPlace[] }[] {
  const groups = new Map<BarrierKind, BarrierPlace[]>();
  for (const { kind, places } of u.barriers) groups.set(kind, [...(groups.get(kind) ?? []), ...places]);
  return [...groups].map(([kind, places]) => ({ kind, places }));
}

export function usableSummary(u: Usability): string {
  const count = barrierPlaces(u);
  if (count > 0) return t("usable.open", { count });
  return t(u.partial ? "usable.partial" : "usable.fine");
}

/** Eine Stelle so, wie der Mensch sie auf der Seite wiederfindet. */
export function placeText(place: BarrierPlace): string {
  const what = t(`usable.element.${place.element}`);
  const notes = [
    place.feature ? t("usable.where.feature", { name: place.feature }) : t("usable.where.start"),
    ...(place.dark ? [t("usable.where.dark")] : []),
    ...(place.phone ? [t("usable.where.phone")] : []),
  ].join(", ");
  if (place.element === "page") return `${what} (${notes})`;
  return `${place.label ? t("usable.named", { what, label: place.label }) : t("usable.nameless", { what })} (${notes})`;
}
