import { formatNumber, t } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";
import type { HarnessKind } from "#lib/harness";
import type { ModelCheck } from "#lib/modelCheck";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/models
export type ApiKind = "openai" | "anthropic";

export interface ModelProfile {
  id: string;
  name: string;
  api: ApiKind;
  base_url: string;
  model: string;
  subscription: boolean;
  /** Letzte Probe, fehlt vor der ersten. */
  check?: ModelCheck;
  /** Ob das Modell Bilder versteht, fehlt vor der ersten Probe. */
  images?: boolean;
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
  /** Springt ein, wenn die Anmeldung keine Läufe ohne Aufsicht erlaubt (ADR-0081). */
  alone?: Partial<Record<HarnessKind, string>>;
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
  antigravity: [],
  qwen: ["openai"],
};

/** Alle Agenten in der Reihenfolge der Oberfläche. */
export const harnessLabels: { kind: HarnessKind; label: string }[] = [
  { kind: "claude", label: "Claude Code" },
  { kind: "codex", label: "Codex" },
  { kind: "kimi", label: "Kimi Code" },
  { kind: "opencode", label: "OpenCode" },
  { kind: "gemini", label: "Gemini CLI" },
  { kind: "antigravity", label: "Antigravity CLI" },
  { kind: "qwen", label: "Qwen Code" },
];

/** Hinweis, wenn kein gespeichertes Modell zum Agenten passt. */
export function fitHint(kind: HarnessKind): string {
  const apis = harnessApis[kind];
  if (apis.length === 0) return t("models.fit.ownOnly");
  const names = apis.map((a) => (a === "anthropic" ? "Anthropic" : "OpenAI")).join(t("models.fit.or"));
  return t(kind === "codex" ? "models.fit.codex" : "models.fit.needs", { names });
}

export const apiName: Record<ApiKind, string> = {
  get openai() {
    return t("models.api.openai");
  },
  get anthropic() {
    return t("models.api.anthropic");
  },
};

/** Vorlagen für das Formular. */
export interface Template {
  id: "abo" | "openai" | "anthropic";
  label: string;
  hint: string;
  api: ApiKind;
  name: string;
  base_url: string;
  subscription: boolean;
}

/** Adresse des Abos. Erst wenn sie beim Bauen gesetzt ist, bietet die App das Abo an. */
const aboUrl = (import.meta.env.VITE_DEVWERFT_ABO_URL as string | undefined) ?? "";

export const templates: Template[] = [
  {
    id: "abo",
    get label() {
      return t("models.tpl.abo");
    },
    get hint() {
      return t("models.tpl.aboHint");
    },
    api: "openai",
    get name() {
      return t("models.tpl.abo");
    },
    base_url: aboUrl,
    subscription: true,
  },
  {
    id: "openai",
    get label() {
      return t("models.tpl.openai");
    },
    get hint() {
      return t("models.tpl.openaiHint");
    },
    api: "openai",
    name: "",
    base_url: "",
    subscription: false,
  },
  {
    id: "anthropic",
    get label() {
      return t("models.tpl.anthropic");
    },
    get hint() {
      return t("models.tpl.anthropicHint");
    },
    api: "anthropic",
    name: "",
    base_url: "",
    subscription: false,
  },
];

/**
 * Vorlagen, die das Formular anbietet. Das Abo fehlt, solange keine Adresse dafür
 * eingebaut ist. Beim Bearbeiten eines vorhandenen Abo-Profils bleibt es sichtbar.
 */
export function offeredTemplates(editingAbo = false, url = aboUrl): Template[] {
  return templates.filter((tpl) => tpl.id !== "abo" || editingAbo || url !== "");
}

export function formatTokens(n: number): string {
  const one = { maximumFractionDigits: 1 };
  if (n >= 1_000_000) return t("models.million", { n: formatNumber(n / 1_000_000, one) });
  if (n >= 1_000) return t("models.thousand", { n: formatNumber(n / 1_000, one) });
  return formatNumber(n);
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
