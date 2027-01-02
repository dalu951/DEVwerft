import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";
import {
  SECRET_EXCLUDES,
  SECRET_PATTERN,
  buildSteps,
  evaluateSecretResult,
  formatDuration,
  formatSummary,
  main,
  parseArgs,
  resolveNpm,
  runStep,
  selectSteps,
} from "./verify.mjs";

/** Liest das Secret-Grep-Kommando aus `.github/workflows/ci.yml`. */
function readCiSecretGrep() {
  const workflow = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8");
  const match = workflow.match(/git grep -nE '([^']+)' -- (.+)/);
  if (!match) throw new Error("Secret-Grep in .github/workflows/ci.yml nicht gefunden.");
  const pattern = match[1];
  const excludes = [...match[2].matchAll(/'([^']+)'/g)].map((entry) => entry[1]);
  return { pattern, excludes };
}

describe("verify-Skript: Secret-Grep-Konfiguration", () => {
  it("stimmt exakt mit Pattern und Excludes in .github/workflows/ci.yml überein", () => {
    const ci = readCiSecretGrep();
    expect(SECRET_PATTERN).toBe(ci.pattern);
    expect(SECRET_EXCLUDES).toEqual(ci.excludes);
  });

  it("erkennt typische Zugangsdaten-Muster ohne echte Secrets im Test", () => {
    const regex = new RegExp(SECRET_PATTERN);
    // Zusammengesetzt, damit im Testcode kein zusammenhängendes Secret-Muster steht.
    const samples = [
      "ghp" + "_" + "a".repeat(36),
      "gho" + "_" + "b".repeat(36),
      "github_pat" + "_" + "A".repeat(40),
      "sk" + "-" + "B".repeat(32),
      "sk-proj" + "-" + "c".repeat(32),
      "AKIA" + "0".repeat(16),
      "AGE-SECRET-KEY-1" + "Q".repeat(58),
      "-----BEGIN " + "OPENSSH PRIVATE KEY-----",
      "-----BEGIN " + "RSA PRIVATE KEY-----",
      "-----BEGIN " + "EC PRIVATE KEY-----",
      "-----BEGIN " + "PRIVATE KEY-----",
    ];
    for (const sample of samples) {
      expect(regex.test(sample)).toBe(true);
    }
    expect(regex.test("normaler Quelltext ohne Schlüssel")).toBe(false);
  });

  it("bewertet die Exit-Codes von git grep korrekt", () => {
    expect(evaluateSecretResult(1, "", "", undefined)).toEqual({ ok: true });
    expect(evaluateSecretResult(0, "src/a.ts:1:treffer\n", "", undefined)).toMatchObject({
      ok: false,
      detail: expect.stringContaining("Zugangsdaten"),
    });
    expect(evaluateSecretResult(2, "", "fatal: bad regex", undefined)).toMatchObject({
      ok: false,
      detail: expect.stringContaining("git grep"),
    });
    expect(evaluateSecretResult(null, "", "", new Error("ENOENT"))).toMatchObject({
      ok: false,
      detail: expect.stringContaining("ENOENT"),
    });
  });
});

describe("verify-Skript: npm-Auflösung und Schrittplan", () => {
  it("löst npm plattformübergreifend ohne Shell auf", () => {
    expect(resolveNpm({ platform: "linux", env: {} })).toEqual({ command: "npm", prefixArgs: [] });
    expect(resolveNpm({ platform: "darwin", env: {} })).toEqual({ command: "npm", prefixArgs: [] });

    expect(
      resolveNpm({
        platform: "win32",
        env: { npm_execpath: "C:\\Program Files\\nodejs\\npm-cli.js" },
        execPath: "C:\\Program Files\\nodejs\\node.exe",
      }),
    ).toEqual({
      command: "C:\\Program Files\\nodejs\\node.exe",
      prefixArgs: ["C:\\Program Files\\nodejs\\npm-cli.js"],
    });

    expect(
      resolveNpm({
        platform: "win32",
        env: {},
        execPath: "C:\\Program Files\\nodejs\\node.exe",
        exists: (file) => file === "C:\\Program Files\\nodejs\\node_modules\\npm\\bin\\npm-cli.js",
      }),
    ).toEqual({
      command: "C:\\Program Files\\nodejs\\node.exe",
      prefixArgs: ["C:\\Program Files\\nodejs\\node_modules\\npm\\bin\\npm-cli.js"],
    });

    expect(
      resolveNpm({
        platform: "win32",
        env: { npm_execpath: "C:\\irgendwo\\npm.exe" },
        execPath: "C:\\Program Files\\nodejs\\node.exe",
        exists: () => false,
      }),
    ).toEqual({ command: "npm.cmd", prefixArgs: [] });
  });

  it("erzeugt alle Frontend-, Secret- und Rust-Schritte aus AGENTS.md und ci.yml", () => {
    const steps = buildSteps({ npm: { command: "npm", prefixArgs: [] } });
    expect(steps.map((step) => step.id)).toEqual([
      "check",
      "lint",
      "coverage",
      "build",
      "audit",
      "secrets",
      "fmt",
      "clippy",
      "test",
    ]);

    const byId = Object.fromEntries(steps.map((step) => [step.id, step]));
    expect(byId.check.args).toEqual(["run", "check"]);
    expect(byId.lint.args).toEqual(["run", "lint"]);
    expect(byId.coverage.args).toEqual(["run", "coverage"]);
    expect(byId.build.args).toEqual(["run", "build"]);
    expect(byId.audit.args).toEqual(["audit", "--omit=dev"]);
    expect(byId.secrets.command).toBe("git");
    expect(byId.secrets.args).toEqual(["grep", "-nE", SECRET_PATTERN, "--", ...SECRET_EXCLUDES]);
    expect(byId.fmt.args).toEqual(["fmt", "--all", "--", "--check"]);
    expect(byId.clippy.args).toEqual(["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]);
    expect(byId.test.args).toEqual(["test", "--workspace", "--features", "tauri/custom-protocol"]);
  });

  it("wählt Schritte anhand der Flags ohne Duplikate und in stabiler Reihenfolge", () => {
    const steps = buildSteps({ npm: { command: "npm", prefixArgs: [] } });
    expect(selectSteps(steps, {}).map((step) => step.id)).toEqual(steps.map((step) => step.id));
    expect(selectSteps(steps, { frontend: true }).map((step) => step.id)).toEqual([
      "check",
      "lint",
      "coverage",
      "build",
      "audit",
      "secrets",
    ]);
    expect(selectSteps(steps, { rust: true }).map((step) => step.id)).toEqual(["fmt", "clippy", "test"]);
    expect(selectSteps(steps, { secrets: true }).map((step) => step.id)).toEqual(["secrets"]);
    expect(selectSteps(steps, { rust: true, secrets: true }).map((step) => step.id)).toEqual([
      "secrets",
      "fmt",
      "clippy",
      "test",
    ]);
    expect(selectSteps(steps, { frontend: true, secrets: true }).map((step) => step.id)).toEqual([
      "check",
      "lint",
      "coverage",
      "build",
      "audit",
      "secrets",
    ]);
  });
});

describe("verify-Skript: Flags, Ausführung und Zusammenfassung", () => {
  it("parst alle unterstützten Flags und lehnt unbekannte Optionen ab", () => {
    expect(parseArgs([])).toEqual({
      frontend: false,
      rust: false,
      secrets: false,
      list: false,
      help: false,
    });
    expect(parseArgs(["--frontend", "--rust", "--secrets", "--list"])).toEqual({
      frontend: true,
      rust: true,
      secrets: true,
      list: true,
      help: false,
    });
    expect(parseArgs(["-h"]).help).toBe(true);
    expect(parseArgs(["--help"]).help).toBe(true);
    expect(() => parseArgs(["--unbekannt"])).toThrow("Unbekannte Option: --unbekannt");
  });

  it("startet Schritte ohne Shell und gibt Status samt Laufzeit zurück", () => {
    const steps = buildSteps({ npm: { command: "npm", prefixArgs: [] } });
    const check = steps[0];
    const secrets = steps.find((step) => step.id === "secrets");
    let clock = 0;
    const now = () => {
      clock += 250;
      return clock;
    };

    const spawnOk = vi.fn(() => ({ status: 0 }));
    const okResult = runStep(check, { spawn: spawnOk, now, cwd: "/repo", write: () => {}, writeErr: () => {} });
    expect(okResult).toMatchObject({ step: check, ok: true, durationMs: 250 });
    expect(spawnOk).toHaveBeenCalledWith("npm", ["run", "check"], expect.objectContaining({ shell: false, cwd: "/repo" }));

    const spawnFail = vi.fn(() => ({ status: 1 }));
    expect(runStep(check, { spawn: spawnFail, now, cwd: "/repo", write: () => {}, writeErr: () => {} })).toMatchObject({
      ok: false,
      detail: "Exit-Code 1",
    });

    const spawnError = vi.fn(() => ({ status: null, error: new Error("cargo fehlt") }));
    expect(runStep(check, { spawn: spawnError, now, cwd: "/repo", write: () => {}, writeErr: () => {} })).toMatchObject({
      ok: false,
      detail: "cargo fehlt",
    });

    const errOut = [];
    const spawnSecretHit = vi.fn(() => ({ status: 0, stdout: "a.ts:1:hit\n", stderr: "" }));
    expect(
      runStep(secrets, {
        spawn: spawnSecretHit,
        now,
        cwd: "/repo",
        write: () => {},
        writeErr: (chunk) => errOut.push(chunk),
      }),
    ).toMatchObject({ ok: false });
    expect(errOut.join("")).toContain("a.ts:1:hit");

    const spawnSecretClean = vi.fn(() => ({ status: 1, stdout: "", stderr: "" }));
    expect(
      runStep(secrets, { spawn: spawnSecretClean, now, cwd: "/repo", write: () => {}, writeErr: () => {} }),
    ).toMatchObject({ ok: true });
  });

  it("formatiert Laufzeiten und deutsche Zusammenfassungen", () => {
    expect(formatDuration(45)).toBe("45 ms");
    expect(formatDuration(1400)).toBe("1,4 s");
    expect(formatDuration(65000)).toBe("1 min 05 s");

    expect(formatSummary([])).toBe("Keine Prüfungen ausgewählt.");

    const steps = buildSteps({ npm: { command: "npm", prefixArgs: [] } });
    const summary = formatSummary([
      { step: steps[0], ok: true, durationMs: 1200 },
      { step: steps[1], ok: false, durationMs: 800, detail: "Exit-Code 1" },
    ]);
    expect(summary).toContain("bestanden");
    expect(summary).toContain("fehlgeschlagen");
    expect(summary).toContain("1,2 s");
    expect(summary).toContain("800 ms");
    expect(summary).toContain("Exit-Code 1");
    expect(summary).toContain("1 von 2 Prüfungen bestanden");
  });

  it("steuert --list, --help, Fehlerfälle und Exit-Codes über main()", () => {
    const out = [];
    const err = [];
    const io = {
      write: (text) => out.push(text),
      writeErr: (text) => err.push(text),
      now: () => 100,
    };

    const spawnUnused = vi.fn();
    expect(main(["--help"], { ...io, spawn: spawnUnused })).toBe(0);
    expect(out.join("")).toContain("--frontend");
    expect(spawnUnused).not.toHaveBeenCalled();

    out.length = 0;
    expect(main(["--rust", "--list"], { ...io, spawn: spawnUnused })).toBe(0);
    expect(out.join("")).toContain("cargo fmt --all -- --check");
    expect(out.join("")).not.toContain("npm run check");
    expect(spawnUnused).not.toHaveBeenCalled();

    err.length = 0;
    expect(main(["--falsch"], { ...io, spawn: spawnUnused })).toBe(2);
    expect(err.join("")).toContain("Unbekannte Option: --falsch");

    out.length = 0;
    const spawnClean = vi.fn(() => ({ status: 1, stdout: "", stderr: "" }));
    expect(main(["--secrets"], { ...io, spawn: spawnClean })).toBe(0);
    expect(out.join("")).toContain("1 von 1 Prüfungen bestanden");

    out.length = 0;
    const spawnFail = vi.fn(() => ({ status: 1 }));
    expect(main(["--rust"], { ...io, spawn: spawnFail })).toBe(1);
    expect(out.join("")).toContain("0 von 3 Prüfungen bestanden");
  });
});
