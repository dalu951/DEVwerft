// Verträglichkeitswächter (ADR-0059): lädt Agenten von ihrem Anbieter und lässt sie gegen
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
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SPANS = join(root, "crates/devwerft-core/src/harness/checked-versions.json");
const WORK = join(root, "target/agent-watch");
const PARALLEL = 3;
/** Nicht auf npm. Google bietet hier nur die neueste Version an (ADR-0093). */
const ANTIGRAVITY = "antigravity-cli";
const ANTIGRAVITY_RELEASES = "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests";

/** Vergleicht zwei Versionen der Form 1.2.3. */
export function compareVersions(a, b) {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
}

/** Welche Pakete in welcher Version zu prüfen sind. */
export function targets(spans, { agent, version, checked }) {
  const wanted = spans.filter((s) => !agent || [s.agent, s.package].includes(agent));
  return wanted.flatMap((span) => {
    const only = span.package === ANTIGRAVITY;
    const versions = checked ? (only ? ["latest"] : [...new Set([span.from, span.to])]) : [version ?? "latest"];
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

/** Was Google als neueste Version anbietet, geprüft auf Form und Herkunft. */
export function readRelease(text, wanted) {
  const { version, url, sha512 } = JSON.parse(text);
  if (!/^\d+\.\d+\.\d+$/.test(version) || !/^[0-9a-f]{128}$/.test(sha512)) throw new Error("unbekannte Form");
  if (!url.startsWith("https://storage.googleapis.com/antigravity-public/")) throw new Error(`fremde Adresse: ${url}`);
  if (wanted !== "latest" && wanted !== version) throw new Error(`Google bietet nur noch ${version} an`);
  return { version, url, sha512 };
}

/** Lädt Antigravity CLI wie Googles Installationsskript, ohne es auszuführen. */
async function loadAntigravity(dir, wanted) {
  const curl = async (...args) => {
    const { error, stdout, stderr } = await run("curl", ["-fsSL", "--retry", "3", ...args]);
    if (error) throw new Error(stderr.trim() || error.message);
    return stdout;
  };
  const platform = `${process.platform}_${process.arch === "x64" ? "amd64" : process.arch}`;
  const release = readRelease(await curl(`${ANTIGRAVITY_RELEASES}/${platform}.json`), wanted);
  const bin = join(dir, "bin");
  const archive = join(dir, "agy.tar.gz");
  mkdirSync(bin, { recursive: true });
  await curl("-o", archive, release.url);
  const hash = createHash("sha512").update(readFileSync(archive)).digest("hex");
  if (hash !== release.sha512) throw new Error("Prüfsumme stimmt nicht");
  const unpacked = await run("tar", ["-xzf", archive, "-C", bin, "antigravity"]);
  if (unpacked.error) throw new Error(unpacked.stderr);
  renameSync(join(bin, "antigravity"), join(bin, "agy"));
  return { version: release.version, bin };
}

async function loadFromNpm(dir, target) {
  mkdirSync(join(dir, "npm"), { recursive: true });
  // Claude Code und OpenCode legen ihr Programm erst in einem Installationsskript ab.
  const allowed = { private: true, allowScripts: { [target.package]: true } };
  writeFileSync(join(dir, "npm/package.json"), JSON.stringify(allowed));
  const flags = ["--no-fund", "--no-audit", "--min-release-age=0"];
  const spec = `${target.package}@${target.version}`;
  const installed = await run("npm", ["install", ...flags, "--prefix", join(dir, "npm"), spec]);
  if (installed.error) throw new Error(installed.stderr.trim());
  const modules = join(dir, "npm/node_modules");
  const { version } = JSON.parse(readFileSync(join(modules, target.package, "package.json"), "utf8"));
  return { version, bin: join(modules, ".bin") };
}

async function watch(target, program) {
  const dir = join(WORK, `${target.package}@${target.version}`.replaceAll(/[^\w.-]+/g, "_"));
  rmSync(dir, { recursive: true, force: true });
  let loaded;
  try {
    const antigravity = target.package === ANTIGRAVITY;
    loaded = await (antigravity ? loadAntigravity(dir, target.version) : loadFromNpm(dir, target));
  } catch (error) {
    const faults = [`Laden scheitert: ${error.message.slice(-600)}`];
    return { ...target, label: target.agent, faults, broken: true };
  }
  const { version, bin } = loaded;
  const probe = async (round, confined) => {
    const place = join(dir, `${round}${confined ? "-abgeschottet" : ""}`);
    const home = join(place, "home");
    mkdirSync(home, { recursive: true });
    const args = [target.agent, join(place, "lauf"), ...(confined ? ["--abgeschottet"] : [])];
    const out = await run(program, args, { cwd: place, env: cleanEnv(process.env, home, bin) });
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
