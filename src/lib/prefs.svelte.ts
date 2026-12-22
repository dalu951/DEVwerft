import type { HarnessKind } from "$lib/harness";

export const PARENT_KEY = "devwerft.projectParent";
export const DEFAULT_AGENT_KEY = "devwerft.prefs.agent";
export const DEFAULT_AUTONOMY_KEY = "devwerft.prefs.autonomy";

export type DefaultAutonomy = "careful" | "autonomous";

const AGENTS: readonly HarnessKind[] = ["claude", "codex", "kimi", "opencode", "gemini", "qwen"];

export function parseDefaultAgent(raw: string | null | undefined): HarnessKind | "" {
  if (raw && (AGENTS as readonly string[]).includes(raw)) return raw as HarnessKind;
  return "";
}

export function parseDefaultAutonomy(raw: string | null | undefined): DefaultAutonomy {
  return raw === "autonomous" ? "autonomous" : "careful";
}

class PrefsState {
  defaultAgent = $state<HarnessKind | "">(parseDefaultAgent(globalThis.localStorage?.getItem(DEFAULT_AGENT_KEY)));
  defaultAutonomy = $state<DefaultAutonomy>(
    parseDefaultAutonomy(globalThis.localStorage?.getItem(DEFAULT_AUTONOMY_KEY)),
  );
  projectParent = $state<string>(globalThis.localStorage?.getItem(PARENT_KEY) ?? "");

  setDefaultAgent(agent: HarnessKind | ""): void {
    this.defaultAgent = agent;
    if (agent) globalThis.localStorage?.setItem(DEFAULT_AGENT_KEY, agent);
    else globalThis.localStorage?.removeItem(DEFAULT_AGENT_KEY);
  }

  setDefaultAutonomy(autonomy: DefaultAutonomy): void {
    this.defaultAutonomy = autonomy;
    globalThis.localStorage?.setItem(DEFAULT_AUTONOMY_KEY, autonomy);
  }

  setProjectParent(path: string): void {
    this.projectParent = path;
    if (path.trim()) globalThis.localStorage?.setItem(PARENT_KEY, path.trim());
    else globalThis.localStorage?.removeItem(PARENT_KEY);
  }
}

export const prefs = new PrefsState();
