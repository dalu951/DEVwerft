import { invoke } from "@tauri-apps/api/core";

// Spiegel der Rust-Typen aus src-tauri/src/commands/link.rs
export interface PairedDevice {
  id: string;
  name: string;
  paired_at: number;
}

export interface LinkStatus {
  running: boolean;
  pairing: boolean;
  desktop: string;
  devices: PairedDevice[];
  remote_control: boolean;
  relay_url: string | null;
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
  saveSettings: (remoteControl: boolean, relayUrl: string | null) =>
    invoke<LinkStatus>("link_settings_save", {
      remoteControl,
      relayUrl: relayUrl && relayUrl.trim() ? relayUrl.trim() : null,
    }),
};
