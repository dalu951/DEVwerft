import { invoke } from "@tauri-apps/api/core";
import { formatNumber, t, type MessageKey } from "#lib/i18n/index.svelte";
import type { HarnessKind } from "#lib/harness";
import type { CheckStep, Grade, ServerKind, StepKind } from "#lib/modelCheck";
import type { ModelProfile } from "#lib/models";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/models/local
export type Fit = "good" | "slow" | "too-big";
export type Phase = "engine" | "unpack" | "start" | "model" | "check";

export interface Hardware {
  ram: number;
  gpus: { name: string; memory: number }[];
  shared_memory: boolean;
}

export interface Offer {
  id: string;
  name: string;
  maker: string;
  license: string;
  policy_url: string | null;
  fit: Fit;
  context: number;
  /** Größe des Modells in Byte. */
  size: number;
  /** Speicherbedarf in Byte. */
  needs: number;
  /** Was noch zu laden ist, in Byte. */
  download: number;
  missing_space: number;
  installed: boolean;
}

export interface FoundServer {
  server: ServerKind;
  address: string;
  version: string | null;
  models: string[];
}

export interface Overview {
  hardware: Hardware;
  free_space: number;
  offers: Offer[];
  recommended: string | null;
  servers: FoundServer[];
  uses: string | null;
  used_space: number;
}

export interface SetupStatus {
  model: string;
  harness: HarnessKind;
  running: boolean;
  phase: Phase | null;
  done: number;
  total: number;
  checking: StepKind | null;
  steps: CheckStep[];
  outcome: { profile: ModelProfile; grade: Grade; assigned: boolean } | null;
  error: string | null;
  stopped: boolean;
}

export const phases: Phase[] = ["engine", "unpack", "start", "model", "check"];

export const fitBadge: Record<Fit, string> = { good: "ui-ok", slow: "ui-warn", "too-big": "ui-neutral" };

/** Downloads und Festplatten: 1 GB sind eine Milliarde Byte. */
export function gigabytes(bytes: number): string {
  const n = bytes / 1e9;
  return `${formatNumber(n, { maximumFractionDigits: n < 10 ? 1 : 0 })} GB`;
}

/** Speicher, wie er auf der Verpackung steht: eine 24-GB-Karte meldet 23,99 GiB. */
export function memory(bytes: number): string {
  return `${formatNumber(Math.round(bytes / 2 ** 30))} GB`;
}

export function hardwareText(overview: Overview): string {
  const { hardware } = overview;
  const parts: string[] = [];
  if (hardware.shared_memory) {
    parts.push(t("localModel.hw.shared", { ram: memory(hardware.ram) }));
  } else {
    if (hardware.gpus.length === 0) parts.push(t("localModel.hw.noGpu"));
    for (const gpu of hardware.gpus) {
      parts.push(t("localModel.hw.gpu", { name: gpu.name, memory: memory(gpu.memory) }));
    }
    if (hardware.ram > 0) parts.push(t("localModel.hw.ram", { ram: memory(hardware.ram) }));
  }
  parts.push(t("localModel.hw.free", { free: gigabytes(overview.free_space) }));
  return parts.join(" · ");
}

/** Warum die App abrät, in Worten. `null`, wenn sie ein Modell empfiehlt. */
export function adviceAgainst(overview: Overview): string | null {
  if (overview.recommended) return null;
  const fitting = overview.offers.filter((o) => o.fit === "good");
  if (fitting.length > 0) {
    const least = fitting.reduce((a, b) => (b.missing_space < a.missing_space ? b : a));
    if (least.missing_space === 0) return t("localModel.no.system");
    return t("localModel.no.space", { name: least.name, missing: gigabytes(least.missing_space) });
  }
  const { hardware } = overview;
  const needs = memory(Math.min(...overview.offers.map((o) => o.needs)));
  if (hardware.shared_memory) return t("localModel.no.mac", { ram: memory(hardware.ram) });
  if (hardware.gpus.length === 0) return t("localModel.no.gpu", { needs });
  const has = memory(hardware.gpus.reduce((sum, gpu) => sum + gpu.memory, 0));
  return t("localModel.no.small", { has, needs });
}

/** Warum sich dieses Angebot nicht starten lässt, `null`: es geht. */
export function blocked(offer: Offer): string | null {
  if (offer.fit === "too-big") return t("localModel.tooBig", { needs: memory(offer.needs) });
  if (offer.missing_space > 0) return t("localModel.noSpace", { missing: gigabytes(offer.missing_space) });
  return null;
}

/** Beschreibung des Modells. Zu jedem Eintrag der Liste gibt es eine, ein Test prüft das. */
export function note(offer: Offer): string {
  return t(`localModel.note.${offer.id}` as MessageKey);
}

export function serverName(server: ServerKind): string {
  return { ollama: "Ollama", "llama-cpp": "llama.cpp", "lm-studio": "LM Studio", vllm: "vLLM", unknown: "Server" }[server];
}

/** Schätzt die Restzeit aus dem Tempo der letzten Messungen. */
export class Remaining {
  private samples: { at: number; done: number }[] = [];

  add(done: number, at: number) {
    // Neue Phase oder neuer Anlauf.
    if (this.samples.length && done < this.samples[this.samples.length - 1].done) this.samples = [];
    this.samples.push({ at, done });
    while (this.samples.length > 2 && at - this.samples[0].at > 20_000) this.samples.shift();
  }

  /** Minuten, aufgerundet. `null`, solange es nichts Verlässliches gibt. */
  minutes(total: number): number | null {
    const first = this.samples[0];
    const last = this.samples[this.samples.length - 1];
    if (!first || last.at - first.at < 3000 || last.done <= first.done) return null;
    const speed = (last.done - first.done) / (last.at - first.at);
    return Math.max(1, Math.ceil((total - last.done) / speed / 60_000));
  }
}

export const localModels = {
  overview: () => invoke<Overview>("local_models_overview"),
  setup: (model: string, harness: HarnessKind, acceptSlow: boolean) =>
    invoke<void>("local_models_setup", { request: { model, harness, accept_slow: acceptSlow } }),
  status: () => invoke<SetupStatus | null>("local_models_status"),
  stop: () => invoke<void>("local_models_stop"),
  remove: (id: string) => invoke<void>("local_models_remove", { id }),
  discard: () => invoke<void>("local_models_discard"),
  open: (id: string, policy: boolean) => invoke<void>("local_models_open", { id, policy }),
};

/** Zum Modell kommt noch das Programm, in dem es läuft. */
export const bringsEngine = (offer: Offer) => offer.download > offer.size;
