// Verträglichkeitswächter (ADR-0059): lädt Agenten von npm und lässt sie gegen
// ein nachgebautes Modell so arbeiten, wie die App sie startet. Braucht Linux
// oder macOS, Node.js ab 24 (Kimi Code) und Rust. Kostet nichts.
//
//   node scripts/agent-watch.mjs                      neueste Versionen prüfen
//   node scripts/agent-watch.mjs --add                … und bei Erfolg eintragen
//   node scripts/agent-watch.mjs --checked            Grenzen der Spannen prüfen
//   node scripts/agent-watch.mjs --agent codex --version 0.150.0
//
// Agenten sehen weder deine Anmeldung noch das Netz: eigener Benutzerordner,
// leere Umgebung, alle fremden Adressen führen ins Leere.
import { execFile, spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SPANS = join(root, "crates/devwerft-core/src/harness/checked-versions.json");
const WORK = join(root, "target/agent-watch");
const PARALLEL = 3;

/** Vergleicht zwei Versionen der Form 1.2.3. */
export function compareVersions(a, b) {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
}

/** Welche Pakete in welcher Version zu prüfen sind. */
export function targets(spans, { agent, version, checked }) {
  const wanted = spans.filter((s) => !agent || [s.agent, s.package].includes(agent));
  return wanted.flatMap((span) => {
    const versions = checked ? [...new Set([span.from, span.to])] : [version ?? "latest"];
    return versions.map((v) => ({ agent: span.agent, package: span.package, version: v }));
  });
}

/** Erweitert die Spannen um neuere, bestandene Versionen. */
export function widen(spans, results) {
  return spans.map((span) => {
    const passed = results
      .filter((r) => r.package === span.package && !r.faults.length && /^\d+\.\d+\.\d+$/.test(r.version))
      .map((r) => r.version);
    const to = [span.to, ...passed].sort(compareVersions).at(-1);
    return { ...span, to };
  });
}

/** Eine Zeile je Paket, damit Änderungen gut zu lesen sind. */
export function formatSpans(spans) {
  const line = ({ agent, package: name, from, to }) =>
    `  { "agent": "${agent}", "package": "${name}", "from": "${from}", "to": "${to}" }`;
  return `[\n${spans.map(line).join(",\n")}\n]\n`;
}

/** Umgebung ohne Anmeldungen, eigene Einstellungen und Netz. */
export function cleanEnv(env, home, bin) {
  const nowhere = "http://127.0.0.1:9";
  return {
    PATH: [bin, env.PATH].join(delimiter),
    HOME: home,
    LANG: "C.UTF-8",
    TERM: "dumb",
    HTTP_PROXY: nowhere,
    HTTPS_PROXY: nowhere,
    NO_PROXY: "127.0.0.1",
    no_proxy: "127.0.0.1",
  };
}

/** Ergebnis aus der letzten Zeile des Prüfprogramms. */
export function readResult(stdout) {
  try {
    const { label, faults } = JSON.parse(stdout.trim().split("\n").at(-1));
    return Array.isArray(faults) ? { label, faults } : null;
  } catch {
    return null;
  }
}

export function summary(results) {
  const rows = results.map((r) => {
    const verdict = r.broken ? "nicht geprüft" : r.faults.length ? "bricht" : "verträglich";
    return `| ${r.label} | ${r.version} | ${verdict} |`;
  });
  const faults = results
    .filter((r) => r.faults.length)
    .map((r) => `\n${r.label} ${r.version}:\n\n~~~text\n${r.faults.join("\n").replaceAll("~~~", "")}\n~~~`);
  return ["| Agent | Version | Ergebnis |", "|---|---|---|", ...rows, ...faults].join("\n") + "\n";
}

const run = (program, args, options) =>
  new Promise((done) => {
    const limits = { maxBuffer: 64 * 1024 * 1024, timeout: 15 * 60_000 };
    execFile(program, args, { ...limits, ...options }, (error, stdout, stderr) => done({ error, stdout, stderr }));
  });

async function watch(target, program) {
  const dir = join(WORK, `${target.package}@${target.version}`.replaceAll(/[^\w.-]+/g, "_"));
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "npm"), { recursive: true });
  const spec = `${target.package}@${target.version}`;
  // Claude Code und OpenCode legen ihr Programm erst in einem Installationsskript ab.
  const allowed = { private: true, allowScripts: { [target.package]: true } };
  writeFileSync(join(dir, "npm/package.json"), JSON.stringify(allowed));
  const flags = ["--no-fund", "--no-audit", "--min-release-age=0"];
  const installed = await run("npm", ["install", ...flags, "--prefix", join(dir, "npm"), spec]);
  if (installed.error) {
    const faults = [`Laden scheitert: ${installed.stderr.trim().slice(-600)}`];
    return { ...target, label: target.agent, faults, broken: true };
  }
  const modules = join(dir, "npm/node_modules");
  const { version } = JSON.parse(readFileSync(join(modules, target.package, "package.json"), "utf8"));
  const probe = async (round, confined) => {
    const place = join(dir, `${round}${confined ? "-abgeschottet" : ""}`);
    const home = join(place, "home");
    mkdirSync(home, { recursive: true });
    const args = [target.agent, join(place, "lauf"), ...(confined ? ["--abgeschottet"] : [])];
    const out = await run(program, args, { cwd: place, env: cleanEnv(process.env, home, join(modules, ".bin")) });
    writeFileSync(join(place, "ausgabe.txt"), out.stdout + out.stderr);
    return readResult(out.stdout) ?? { label: target.agent, faults: [`Prüfung bricht ab: ${out.stderr.slice(-600)}`] };
  };
  const both = async (round) => {
    const [plain, confined] = [await probe(round, false), await probe(round, true)];
    const extra = confined.faults.filter((f) => !plain.faults.includes(f)).map((f) => `Abgeschottet: ${f}`);
    return { ...target, version, label: plain.label, faults: [...plain.faults, ...extra] };
  };
  const first = await both(1);
  if (!first.faults.length) return first;
  // Ein Bruch zeigt sich jedes Mal, ein überlasteter Rechner nicht.
  console.log(`${first.label} ${version}: zweiter Anlauf nach: ${first.faults[0]}`);
  return both(2);
}

async function main() {
  const { values } = parseArgs({
    options: {
      agent: { type: "string" },
      version: { type: "string" },
      checked: { type: "boolean" },
      add: { type: "boolean" },
      program: { type: "string" },
      results: { type: "string" },
    },
  });
  const spans = JSON.parse(readFileSync(SPANS, "utf8"));
  const list = targets(spans, values);
  if (!list.length) throw new Error(`Unbekannter Agent: ${values.agent}`);
  let program = values.program && resolve(values.program);
  if (!program) {
    const args = ["build", "-q", "-p", "devwerft-core", "--example", "agentenwaechter"];
    if (spawnSync("cargo", args, { cwd: root, stdio: "inherit" }).status !== 0) process.exit(1);
    program = join(root, "target/debug/examples/agentenwaechter");
  }
  if (!existsSync(program)) throw new Error(`Prüfprogramm fehlt: ${program}`);

  const results = [];
  const queue = [...list.entries()];
  const worker = async () => {
    for (let next = queue.shift(); next; next = queue.shift()) results[next[0]] = await watch(next[1], program);
  };
  await Promise.all(Array.from({ length: PARALLEL }, worker));

  const text = summary(results);
  console.log(`\n${text}`);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, text);
  if (values.results) writeFileSync(values.results, JSON.stringify(results, null, 2));
  if (values.add) writeFileSync(SPANS, formatSpans(widen(spans, results)));
  if (results.some((r) => r.faults.length)) process.exitCode = 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main();
