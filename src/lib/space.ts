// Speicherplatz (ADR-0148). Spiegel von crates/devwerft-core/src/space/mod.rs.
import { listen } from "@tauri-apps/api/event";
import { invoke } from "#lib/tauri";

export type SpaceKind =
  | "copies"
  | "product-data"
  | "backups"
  | "models"
  | "speech"
  | "tools"
  | "browser"
  | "agent-cache"
  | "history"
  | "other";

export interface Room {
  free: number;
  tight: boolean;
}

export interface SpacePart {
  name: string;
  project: string;
  bytes: number;
  spare: number;
}

export interface SpaceArea {
  kind: SpaceKind;
  bytes: number;
  spare: number;
  parts: SpacePart[];
}

export interface SpaceOverview {
  room: Room | null;
  areas: SpaceArea[];
  auto: boolean;
  last: { at: number; freed: number } | null;
}

/** Bereiche, die sich hier aufräumen lassen. */
export type Freeable = "copies" | "product-data" | "browser" | "agent-cache";
const FREEABLE: readonly SpaceKind[] = ["copies", "product-data", "browser", "agent-cache"] satisfies Freeable[];

/** Kleineres lohnt keinen Knopf. */
const WORTH = 1_000_000;

/** Der Bereich, wenn ein Knopf zum Löschen lohnt. */
export function freeable(area: SpaceArea): Freeable | null {
  return FREEABLE.includes(area.kind) && area.spare >= WORTH ? (area.kind as Freeable) : null;
}

export const totalOf = (areas: SpaceArea[]) => areas.reduce((sum, area) => sum + area.bytes, 0);

export const spaceApi = {
  room: (project?: string | null) => invoke<Room | null>("space_room", { project: project ?? null }),
  overview: () => invoke<SpaceOverview>("space_overview"),
  auto: (enabled: boolean) => invoke<void>("space_auto", { enabled }),
  free: (kind: Freeable) => invoke<void>("space_free", { kind }),
  onChanged: (changed: () => void) => listen("space-changed", changed),
};
