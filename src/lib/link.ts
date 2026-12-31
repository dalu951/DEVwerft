import { invoke } from "#lib/tauri";

// Spiegel der Rust-Typen aus src-tauri/src/commands/link.rs
export interface PairedDevice {
  id: string;
  name: string;
  paired_at: number;
}

/** Was ein gekoppeltes Handy darf (ADR-0078), und ein eigenes Relay. */
export interface LinkSettings {
  remote_control: boolean;
  history: boolean;
  /** Wirkt nur zusammen mit den beiden darüber. */
  follow_up: boolean;
  product: boolean;
  /** Wirkt nur mit `product` und `remote_control`. */
  decide: boolean;
  /** Wirkt nur, wenn auch `decide` wirkt (ADR-0126). */
  begin: boolean;
  /** Ordner für neue Produkte. `null`: am üblichen Ort. */
  folder: string | null;
  changes: boolean;
  /** Pins der Projektleitung zeigen (ADR-0144). */
  pins: boolean;
  /** Wirkt nur mit `pins` und `remote_control`. */
  steer: boolean;
  relay_url: string | null;
}

export interface LinkStatus {
  running: boolean;
  pairing: boolean;
  desktop: string;
  devices: PairedDevice[];
  settings: LinkSettings;
}

export interface PairingInfo {
  ticket: string;
  qr_svg: string;
  code: string;
  valid_seconds: number;
}

export const link = {
  status: () => invoke<LinkStatus>("link_status"),
  pair: () => invoke<PairingInfo>("link_pair"),
  cancel: () => invoke<void>("link_cancel_pairing"),
  removeDevice: (id: string) => invoke<void>("link_remove_device", { id }),
  saveSettings: (settings: LinkSettings) =>
    invoke<LinkStatus>("link_settings_save", {
      settings: { ...settings, folder: settings.folder?.trim() || null, relay_url: settings.relay_url?.trim() || null },
    }),
};
