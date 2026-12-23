// Meldet Brüche des Verträglichkeitswächters als Issue (ADR-0059), je Agent
// höchstens eines. Läuft in einem eigenen Job: Hier liegt das Schreibrecht für
// Issues, also wird hier nichts von den geprüften Agenten ausgeführt.
//
//   node scripts/agent-watch-report.mjs ergebnis.json
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const LABEL = "agentenversion";
const FOOTER = "\n\n---\n_Automatisch gemeldet vom Verträglichkeitswächter._";

const marker = (result) => `<!-- waechter:${result.package} -->`;

function details(result, runUrl) {
  // Ausgaben fremder Programme: nur als Text, ohne Ausbruch aus dem Block.
  const faults = result.faults.join("\n").replaceAll("~~~", "").slice(0, 6000);
  return [
    `DEVwerft und ${result.label} ${result.version} (\`${result.package}\`) passen nicht zusammen:`,
    `~~~text\n${faults}\n~~~`,
    `Nachstellen: \`node scripts/agent-watch.mjs --agent ${result.package} --version ${result.version}\``,
    `Lauf: ${runUrl}`,
  ].join("\n\n");
}

/** Was zu tun ist. `issues` sind die offenen Issues mit unserem Label. */
export function plan(results, issues, runUrl) {
  return results.flatMap((result) => {
    // Ließ sich das Paket nicht laden, sagt das nichts über den Agenten.
    if (result.broken) return [];
    const open = issues.find((issue) => issue.body?.includes(marker(result)));
    const title = `${result.label} ${result.version} bricht die Anbindung`;
    if (result.faults.length) {
      const text = details(result, runUrl);
      if (!open) return [{ kind: "create", title, body: `${marker(result)}\n${text}${FOOTER}` }];
      // Dieselbe Version nicht jeden Tag neu melden.
      if (open.title === title) return [];
      return [{ kind: "update", number: open.number, title, body: text + FOOTER }];
    }
    if (!open) return [];
    const body = `Mit ${result.label} ${result.version} läuft wieder alles. Lauf: ${runUrl}${FOOTER}`;
    return [{ kind: "close", number: open.number, body }];
  });
}

function api(path, method, fields) {
  const args = ["api", `repos/${process.env.GITHUB_REPOSITORY}/${path}`, "-X", method];
  const input = fields && JSON.stringify(fields);
  const out = execFileSync("gh", input ? [...args, "--input", "-"] : args, { input, encoding: "utf8" });
  return JSON.parse(out);
}

function main() {
  const results = JSON.parse(readFileSync(process.argv[2], "utf8"));
  const { GITHUB_SERVER_URL, GITHUB_REPOSITORY, GITHUB_RUN_ID } = process.env;
  const issues = api(`issues?state=open&labels=${LABEL}&per_page=100`, "GET");
  for (const step of plan(results, issues, `${GITHUB_SERVER_URL}/${GITHUB_REPOSITORY}/actions/runs/${GITHUB_RUN_ID}`)) {
    console.log(`${step.kind} ${step.number ?? step.title}`);
    if (step.kind === "create") {
      api("issues", "POST", { title: step.title, body: step.body, labels: [LABEL] });
      continue;
    }
    api(`issues/${step.number}/comments`, "POST", { body: step.body });
    const change = step.kind === "close" ? { state: "closed" } : { title: step.title };
    api(`issues/${step.number}`, "PATCH", change);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
