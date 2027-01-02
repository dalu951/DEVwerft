// Plattformübergreifende Ausführung der CI- und PR-Prüfungen aus AGENTS.md
// und .github/workflows/ci.yml (Windows, macOS, Linux — ohne bash und ohne Shell).
//
//   node scripts/verify.mjs [--frontend] [--rust] [--secrets] [--list]

import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { win32 } from "node:path";
import { pathToFileURL } from "node:url";

/** Muster für den Secret-Grep, identisch mit `.github/workflows/ci.yml`. */
export const SECRET_PATTERN =
  "(gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{40,}|sk-(proj-|ant-)?[A-Za-z0-9_-]{32,}|AKIA[0-9A-Z]{16}|AGE-SECRET-KEY-1[0-9A-Z]{58}|-----BEGIN (RSA |EC |OPENSSH )?PRIVATE KEY-----)";

/** Ausnahmen für den Secret-Grep, identisch mit `.github/workflows/ci.yml`. */
export const SECRET_EXCLUDES = [
  ":!*.test.*",
  ":!crates/devwerft-core/tests/**",
  ":!crates/devwerft-core/src/evals/fixtures/**",
  ":!crates/devwerft-core/src/care/security.rs",
];

const USAGE = [
  "Verwendung: node scripts/verify.mjs [--frontend] [--rust] [--secrets] [--list]",
  "",
  "Optionen:",
  "  --frontend  Nur Frontend-Prüfungen (check, lint, coverage, build, audit, secrets)",
  "  --rust      Nur Rust-Prüfungen (fmt, clippy, test)",
  "  --secrets   Nur Secret-Grep ausführen",
  "  --list      Geplante Schritte nur anzeigen, nicht ausführen",
  "  -h, --help  Diese Hilfe anzeigen",
].join("\n");

/**
 * Löst den npm-Aufruf plattformübergreifend so auf, dass `spawnSync` ohne Shell läuft.
 * Unter Windows vermeidet der direkte Start von `npm-cli.js` über `node` sowohl
 * `cmd.exe`-Probleme als auch `EINVAL` bei `.cmd`-Dateien in Node 22.
 */
export function resolveNpm({
  platform = process.platform,
  env = process.env,
  execPath = process.execPath,
  exists = existsSync,
} = {}) {
  if (platform !== "win32") return { command: "npm", prefixArgs: [] };
  if (env.npm_execpath && /\.[cm]?js$/i.test(env.npm_execpath)) {
    return { command: execPath, prefixArgs: [env.npm_execpath] };
  }
  const bundledCli = win32.join(win32.dirname(execPath), "node_modules", "npm", "bin", "npm-cli.js");
  if (exists(bundledCli)) {
    return { command: execPath, prefixArgs: [bundledCli] };
  }
  return { command: "npm.cmd", prefixArgs: [] };
}

/** Erstellt die vollständige Liste aller Prüfschritte in fester Ausführungsreihenfolge. */
export function buildSteps({ npm = resolveNpm() } = {}) {
  const npmStep = (id, label, args) => ({
    id,
    group: "frontend",
    label,
    command: npm.command,
    args: [...npm.prefixArgs, ...args],
  });

  return [
    npmStep("check", "Typen & Svelte prüfen", ["run", "check"]),
    npmStep("lint", "ESLint prüfen", ["run", "lint"]),
    npmStep("coverage", "Frontend-Tests & Abdeckung", ["run", "coverage"]),
    npmStep("build", "Frontend bauen", ["run", "build"]),
    npmStep("audit", "Abhängigkeiten prüfen", ["audit", "--omit=dev"]),
    {
      id: "secrets",
      group: "frontend",
      label: "Secret-Grep",
      command: "git",
      args: ["grep", "-nE", SECRET_PATTERN, "--", ...SECRET_EXCLUDES],
    },
    {
      id: "fmt",
      group: "rust",
      label: "Rust-Formatierung prüfen",
      command: "cargo",
      args: ["fmt", "--all", "--", "--check"],
    },
    {
      id: "clippy",
      group: "rust",
      label: "Clippy prüfen",
      command: "cargo",
      args: ["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
    },
    {
      id: "test",
      group: "rust",
      label: "Rust-Tests ausführen",
      command: "cargo",
      args: ["test", "--workspace", "--features", "tauri/custom-protocol"],
    },
  ];
}

/** Wählt Schritte anhand der CLI-Flags ohne Duplikate und in stabiler Reihenfolge. */
export function selectSteps(steps, flags = {}) {
  const { frontend = false, rust = false, secrets = false } = flags;
  if (!frontend && !rust && !secrets) return [...steps];
  return steps.filter((step) => {
    if (frontend && step.group === "frontend") return true;
    if (rust && step.group === "rust") return true;
    if (secrets && step.id === "secrets") return true;
    return false;
  });
}

/** Parst die Kommandozeilenargumente und lehnt unbekannte Optionen ab. */
export function parseArgs(argv) {
  const flags = {
    frontend: false,
    rust: false,
    secrets: false,
    list: false,
    help: false,
  };
  for (const arg of argv) {
    if (arg === "--frontend") flags.frontend = true;
    else if (arg === "--rust") flags.rust = true;
    else if (arg === "--secrets") flags.secrets = true;
    else if (arg === "--list") flags.list = true;
    else if (arg === "--help" || arg === "-h") flags.help = true;
    else throw new Error(`Unbekannte Option: ${arg}`);
  }
  return flags;
}

/** Bewertet das Ergebnis von `git grep` (Exit-Code 1 bedeutet: keine Treffer). */
export function evaluateSecretResult(status, stdout, stderr, error) {
  if (error) return { ok: false, detail: error.message };
  if (status === 1) return { ok: true };
  if (status === 0) return { ok: false, detail: "Mögliche Zugangsdaten im Code gefunden." };
  const reason = (stderr || stdout || "").trim();
  return { ok: false, detail: reason ? `git grep fehlgeschlagen: ${reason}` : `git grep Exit-Code ${status}` };
}

/** Formatiert eine Dauer in Millisekunden lesbar auf Deutsch. */
export function formatDuration(ms) {
  const rounded = Math.max(0, Math.round(ms));
  if (rounded < 1000) return `${rounded} ms`;
  const seconds = rounded / 1000;
  if (seconds < 60) return `${seconds.toFixed(1).replace(".", ",")} s`;
  const minutes = Math.floor(seconds / 60);
  const restSeconds = String(Math.floor(seconds % 60)).padStart(2, "0");
  return `${minutes} min ${restSeconds} s`;
}

/** Formatiert eine knappe deutsche Zusammenfassung aller ausgeführten Schritte. */
export function formatSummary(results) {
  if (!results.length) return "Keine Prüfungen ausgewählt.";
  const lines = ["", "Zusammenfassung:"];
  let passed = 0;
  for (const entry of results) {
    const statusText = entry.ok ? "bestanden" : "fehlgeschlagen";
    if (entry.ok) passed += 1;
    const detail = !entry.ok && entry.detail ? ` — ${entry.detail}` : "";
    lines.push(`  [${statusText}] ${entry.step.label} (${entry.step.id}) — ${formatDuration(entry.durationMs)}${detail}`);
  }
  const failed = results.length - passed;
  const suffix = failed ? `, ${failed} fehlgeschlagen` : "";
  lines.push(`Ergebnis: ${passed} von ${results.length} Prüfungen bestanden${suffix}.`);
  return lines.join("\n");
}

/** Formatiert einen Schrittbefehl für die Anzeige bei `--list` und im Ablaufprotokoll. */
function displayCommand(step) {
  if (step.id === "secrets") return "git grep -nE <SECRET_PATTERN> -- <SECRET_EXCLUDES>";
  return [step.command, ...step.args].join(" ");
}

/** Führt einen einzelnen Prüfschritt ohne Shell aus und misst die Laufzeit. */
export function runStep(
  step,
  {
    spawn = spawnSync,
    now = () => performance.now(),
    cwd = process.cwd(),
    write = (text) => process.stdout.write(text),
    writeErr = (text) => process.stderr.write(text),
  } = {},
) {
  write(`\n==> ${step.label} (${step.id})\n`);
  const start = now();
  const isSecret = step.id === "secrets";
  const result = spawn(step.command, step.args, {
    cwd,
    shell: false,
    stdio: isSecret ? "pipe" : "inherit",
    encoding: "utf8",
  });
  const durationMs = Math.max(0, now() - start);

  if (isSecret) {
    const verdict = evaluateSecretResult(result.status, result.stdout, result.stderr, result.error);
    if (!verdict.ok) {
      if (result.stdout) writeErr(result.stdout);
      if (result.stderr) writeErr(result.stderr);
    }
    return { step, ok: verdict.ok, durationMs, ...(verdict.detail ? { detail: verdict.detail } : {}) };
  }

  if (result.error) {
    return { step, ok: false, durationMs, detail: result.error.message };
  }
  if (result.status === 0) {
    return { step, ok: true, durationMs };
  }
  return { step, ok: false, durationMs, detail: `Exit-Code ${result.status}` };
}

/** Einstiegspunkt für die Kommandozeile; gibt den Exit-Code zurück. */
export function main(
  argv = process.argv.slice(2),
  {
    spawn = spawnSync,
    now = () => performance.now(),
    cwd = process.cwd(),
    write = (text) => process.stdout.write(text),
    writeErr = (text) => process.stderr.write(text),
    npm = resolveNpm(),
  } = {},
) {
  let flags;
  try {
    flags = parseArgs(argv);
  } catch (error) {
    writeErr(`${error.message}\n\n${USAGE}\n`);
    return 2;
  }

  if (flags.help) {
    write(`${USAGE}\n`);
    return 0;
  }

  const steps = selectSteps(buildSteps({ npm }), flags);
  if (flags.list) {
    for (const step of steps) {
      write(`${step.id} [${step.group}]: ${step.label} — ${displayCommand(step)}\n`);
    }
    return 0;
  }

  const results = steps.map((step) => runStep(step, { spawn, now, cwd, write, writeErr }));
  write(`${formatSummary(results)}\n`);
  return results.every((entry) => entry.ok) ? 0 : 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.exitCode = main();
}
