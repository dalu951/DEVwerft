// Am eigenen Handy ansehen (ADR-0109). Spiegel der Rust-Typen aus
// src-tauri/src/commands/share.rs.
import { invoke } from "#lib/tauri";
import { t } from "#lib/i18n/index.svelte";
import type { Obstacle } from "#lib/publish";

export interface Network {
  address: string;
  name: string;
}

export interface OpenShare {
  url: string;
  qr_svg: string;
  /** Ende in Sekunden seit 1970. */
  until: number;
  visited: boolean;
  needs_server: boolean;
  address: string;
  networks: Network[];
}

export interface ShareState {
  preparing: boolean;
  open: OpenShare | null;
  obstacle: Obstacle | null;
}

export const shareApi = {
  get: (project: string) => invoke<ShareState>("share_get", { project }),
  open: (project: string, address: string | null = null) =>
    invoke<ShareState>("share_open", { project, address, text: t("share.refused") }),
  close: (project: string) => invoke<void>("share_close", { project }),
};

/** Restzeit wie „12:05“, nie unter null. */
export function restText(until: number, now: number): string {
  const left = Math.max(0, Math.ceil(until - now / 1000));
  return `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
}
