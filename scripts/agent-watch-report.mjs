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

function stripControls(value, keepNewlines) {
  const normalized = String(value ?? "").replace(/\r\n?/g, "\n");
  // eslint-disable-next-line no-control-regex
  const pattern = keepNewlines ? /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f\u200b-\u200f\u202a-\u202e\u2066-\u2069]/g : /[\u0000-\u001f\u007f\u200b-\u200f\u202a-\u202e\u2066-\u2069]/g;
  return normalized.replace(pattern, keepNewlines ? "" : " ");
}

function cleanInline(value, max = 120) {
  return stripControls(value, false)
    .replaceAll("<!--", "")
    .replaceAll("-->", "")
    .replaceAll("~~~", "")
    .replace(/[`<>]/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, max);
}

const cleanPackage = (value) =>
  stripControls(value, false)
    .replace(/[^A-Za-z0-9@/_.-]/g, "")
    .slice(0, 120) || "unbekannt";

const cleanVersion = (value) =>
  stripControls(value, false)
    .replace(/[^A-Za-z0-9._+-]/g, "")
    .slice(0, 64) || "unbekannt";

function cleanRunUrl(value) {
  try {
    const parsed = new URL(stripControls(value, false).trim());
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return "";
    return parsed.href.replace(/[\s<>]/g, "");
  } catch {
    return "";
  }
}

function cleanFaults(faults) {
  const list = Array.isArray(faults) ? faults : [];
  return list
    .map((entry) => stripControls(entry, true))
    .join("\n")
    .replaceAll("~~~", "")
    .slice(0, 6000);
}

const marker = (result) => `<!-- waechter:${cleanPackage(result.package)} -->`;

function details(result, runUrl) {
  const label = cleanInline(result.label) || "unbekannt";
  const version = cleanVersion(result.version);
  const pkg = cleanPackage(result.package);
  const safeUrl = cleanRunUrl(runUrl);
  // Ausgaben fremder Programme: nur als Text, ohne Steuerzeichen oder Ausbruch aus dem Block.
  const faults = cleanFaults(result.faults);
  return [
    `DEVwerft und ${label} ${version} (\`${pkg}\`) passen nicht zusammen:`,
    `~~~text\n${faults}\n~~~`,
    `Nachstellen: \`node scripts/agent-watch.mjs --agent ${pkg} --version ${version}\``,
    safeUrl ? `Lauf: ${safeUrl}` : "Lauf: (unbekannt)",
  ].join("\n\n");
}

/** Was zu tun ist. `issues` sind die offenen Issues mit unserem Label. */
export function plan(results, issues, runUrl) {
  const safeUrl = cleanRunUrl(runUrl);
  return results.flatMap((result) => {
    // Ließ sich das Paket nicht laden, sagt das nichts über den Agenten.
    if (result.broken) return [];
    const label = cleanInline(result.label) || "unbekannt";
    const version = cleanVersion(result.version);
    const faults = Array.isArray(result.faults) ? result.faults : [];
    const open = issues.find((issue) => issue.body?.includes(marker(result)));
    const title = `${label} ${version} bricht die Anbindung`;
    if (faults.length) {
      const text = details(result, safeUrl);
      if (!open) return [{ kind: "create", title, body: `${marker(result)}\n${text}${FOOTER}` }];
      // Dieselbe Version nicht jeden Tag neu melden.
      if (open.title === title) return [];
      return [{ kind: "update", number: open.number, title, body: text + FOOTER }];
    }
    if (!open) return [];
    const runNote = safeUrl ? ` Lauf: ${safeUrl}` : "";
    const body = `Mit ${label} ${version} läuft wieder alles.${runNote}${FOOTER}`;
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
