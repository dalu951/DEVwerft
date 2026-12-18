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

/** Harnesses mit ECC-Installation im Benutzerverzeichnis (HOME_TARGETS). */
export const homeTargets = [
  { id: "claude", label: "Claude Code" },
  { id: "codex", label: "Codex" },
  { id: "opencode", label: "OpenCode" },
  { id: "qwen", label: "Qwen Code" },
  { id: "hermes", label: "Hermes" },
  { id: "openclaw", label: "OpenClaw" },
] as const;

export type SkillFilter = "all" | "installed" | "available";

export function filterSkills(skills: Skill[], query: string, filter: SkillFilter): Skill[] {
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  return skills.filter((skill) => {
    if (filter === "installed" && !skill.installed) return false;
    if (filter === "available" && skill.installed) return false;
    const haystack = `${skill.name} ${skill.description}`.toLowerCase();
    return terms.every((term) => haystack.includes(term));
  });
}
