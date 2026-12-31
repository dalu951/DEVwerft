// Spielt `ecc doctor --json`: alles eingerichtet, auch ein zweiter Agent, wenn der Durchlauf ihn anlegt.
import { existsSync } from "node:fs";
import { join } from "node:path";

const agents = ["claude", "qwen"].filter((name) => existsSync(join(import.meta.dirname, `${name}.mjs`)));
console.log(
  JSON.stringify({
    packageVersion: "2.2.0",
    results: agents.map((target) => ({ adapter: { id: `${target}-home`, target }, status: "ok", issues: [] })),
  }),
);
