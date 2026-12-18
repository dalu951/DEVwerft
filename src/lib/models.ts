import { invoke } from "@tauri-apps/api/core";
import type { HarnessKind } from "$lib/harness";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/models
export type ApiKind = "openai" | "anthropic";

export interface ModelProfile {
  id: string;
  name: string;
  api: ApiKind;
  base_url: string;
  model: string;
  subscription: boolean;
}

export interface NewProfile {
  id: string | null;
  name: string;
  api: ApiKind;
  base_url: string;
  model: string;
  subscription: boolean;
}

export interface ModelSettings {
  profiles: ModelProfile[];
  use_for: Partial<Record<HarnessKind, string>>;
}

export interface ProbeResult {
  models: string[];
}

export interface Usage {
  plan: string | null;
  period_end: string | null;
  tokens_used: number;
  tokens_included: number | null;
}

/** Welche APIs ein Harness als eigenes Modell annimmt (leer: nur eigene Anmeldung). */
export const harnessApis: Record<HarnessKind, ApiKind[]> = {
  claude: ["anthropic"],
  codex: ["openai"],
  kimi: ["openai", "anthropic"],
  opencode: ["openai", "anthropic"],
  gemini: [],
  qwen: ["openai"],
};

/** Alle Agenten in der Reihenfolge der Oberfläche. */
export const harnessLabels: { kind: HarnessKind; label: string }[] = [
  { kind: "claude", label: "Claude Code" },
  { kind: "codex", label: "Codex" },
  { kind: "kimi", label: "Kimi Code" },
  { kind: "opencode", label: "OpenCode" },
  { kind: "gemini", label: "Gemini CLI" },
  { kind: "qwen", label: "Qwen Code" },
];

/** Hinweis, wenn kein gespeichertes Modell zum Agenten passt. */
export function fitHint(kind: HarnessKind): string {
  const apis = harnessApis[kind];
  if (apis.length === 0) return "nutzt nur die eigene Anmeldung";
  const names = apis.map((a) => (a === "anthropic" ? "Anthropic" : "OpenAI")).join(" oder ");
  const extra = kind === "codex" ? " (mit Responses-API)" : "";
  return `braucht ein Modell mit ${names}-kompatibler Adresse${extra}`;
}

export const apiName: Record<ApiKind, string> = {
  openai: "OpenAI-kompatibel",
  anthropic: "Anthropic-kompatibel",
};

/** Vorlagen für das Formular. Die Abo-Adresse kann beim Bauen gesetzt werden. */
export interface Template {
  id: "abo" | "openai" | "anthropic";
  label: string;
  hint: string;
  api: ApiKind;
  name: string;
  base_url: string;
  subscription: boolean;
}

const aboUrl = (import.meta.env.VITE_DEVWERFT_ABO_URL as string | undefined) ?? "";

export const templates: Template[] = [
  {
    id: "abo",
    label: "DEVwerft-Abo",
    hint: "Monatlicher Zugang zu gehosteten Modellen. Ohne Speicherung von Eingaben und Antworten.",
    api: "openai",
    name: "DEVwerft-Abo",
    base_url: aboUrl,
    subscription: true,
  },
  {
    id: "openai",
    label: "Eigener Server",
    hint: "vLLM, llama.cpp, Ollama, LM Studio, LiteLLM oder jeder andere OpenAI-kompatible Endpunkt.",
    api: "openai",
    name: "",
    base_url: "",
    subscription: false,
  },
  {
    id: "anthropic",
    label: "Anthropic-kompatibel",
    hint: "Für Claude Code: ein Gateway oder Server mit Anthropic-Messages-API.",
    api: "anthropic",
    name: "",
    base_url: "",
    subscription: false,
  },
];

export function formatTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toLocaleString("de-DE", { maximumFractionDigits: 1 })} Mio.`;
  if (n >= 1_000) return `${(n / 1_000).toLocaleString("de-DE", { maximumFractionDigits: 1 })} Tsd.`;
  return n.toLocaleString("de-DE");
}

export const models = {
  settings: () => invoke<ModelSettings>("models_settings"),
  save: (profile: NewProfile, key: string | null) => invoke<ModelProfile>("models_save", { profile, key }),
  remove: (id: string) => invoke<void>("models_remove", { id }),
  useFor: (harness: HarnessKind, id: string | null) => invoke<void>("models_use_for", { harness, id }),
  probe: (api: ApiKind, baseUrl: string, key: string | null, id: string | null) =>
    invoke<ProbeResult>("models_probe", { api, baseUrl, key, id }),
  usage: (id: string) => invoke<Usage | null>("models_usage", { id }),
};
