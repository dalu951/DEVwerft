// Spiegel der Rust-Typen aus crates/devwerft-core/src/ecc/skills.rs
export interface Skill {
  id: string;
  name: string;
  description: string;
  origin: string | null;
  module_ids: string[];
  installed: boolean;
  bundled_with: string[];
}

export interface SkillDetail {
  id: string;
  name: string;
  description: string;
  origin: string | null;
  module_ids: string[];
  bundled_with: string[];
  installed: boolean;
  body: string;
}

export interface SkillOverview {
  target: string;
  ecc_version: string | null;
  skills: Skill[];
}

export interface RemovalPlan {
  target: string;
  skill: string;
  removed_modules: string[];
  also_removed: string[];
  remaining_modules: string[];
  hooks_enabled: boolean;
}

/** Agenten mit Installation im Benutzerverzeichnis (`HOME_TARGETS`). */
export const homeTargets = [
  { id: "claude", label: "Claude Code" },
  { id: "codex", label: "Codex" },
  { id: "opencode", label: "OpenCode" },
  { id: "qwen", label: "Qwen Code" },
  { id: "hermes", label: "Hermes" },
  { id: "openclaw", label: "OpenClaw" },
] as const;

/** Projektbezogene Ziele (`PROJECT_TARGETS`). */
export const projectTargets = [
  { id: "claude-project", label: "Claude Code (Projekt)" },
  { id: "gemini", label: "Gemini CLI" },
  { id: "kimi", label: "Kimi Code" },
  { id: "cursor", label: "Cursor" },
  { id: "antigravity", label: "Antigravity CLI" },
  { id: "zed", label: "Zed" },
] as const;

export type SkillFilter = "all" | "installed" | "available";

export function skillOrigins(skills: Skill[]): string[] {
  return [...new Set(skills.map((s) => s.origin).filter((o): o is string => !!o))].sort();
}

export function filterSkills(
  skills: Skill[],
  query: string,
  filter: SkillFilter,
  origin = "all",
): Skill[] {
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  return skills.filter((skill) => {
    if (filter === "installed" && !skill.installed) return false;
    if (filter === "available" && skill.installed) return false;
    if (origin !== "all" && (skill.origin ?? "") !== origin) return false;
    const haystack = `${skill.name} ${skill.description}`.toLowerCase();
    return terms.every((term) => haystack.includes(term));
  });
}
