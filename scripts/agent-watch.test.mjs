import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { cleanEnv, compareVersions, formatSpans, readRelease, readResult, summary, targets, widen } from "./agent-watch.mjs";
import { plan } from "./agent-watch-report.mjs";

const spans = [
  { agent: "codex", package: "@openai/codex", from: "0.9.0", to: "0.180.0" },
  { agent: "opencode", package: "opencode-ai", from: "1.19.1", to: "1.19.6" },
  { agent: "opencode", package: "@opencode/cli", from: "2.6.7", to: "2.6.7" },
];
const result = (version, faults = [], more = {}) => ({
  agent: "codex",
  package: "@openai/codex",
  label: "Codex",
  version,
  faults,
  ...more,
});

describe("Verträglichkeitswächter", () => {
  it("wählt neueste Versionen, eine bestimmte oder die Grenzen der Spannen", () => {
    expect(targets(spans, {}).map((t) => t.version)).toEqual(["latest", "latest", "latest"]);
    expect(targets(spans, { agent: "opencode" })).toHaveLength(2);
    expect(targets(spans, { agent: "@openai/codex", version: "0.150.0" })).toEqual([
      { agent: "codex", package: "@openai/codex", version: "0.150.0" },
    ]);
    expect(targets(spans, { checked: true }).map((t) => t.version)).toEqual([
      "0.9.0",
      "0.180.0",
      "1.19.1",
      "1.19.6",
      "2.6.7",
    ]);
  });

  it("nimmt Antigravity CLI nur aus Googles Ablage und nur in der neuesten Version", () => {
    const span = { agent: "antigravity", package: "antigravity-cli", from: "1.6.4", to: "1.7.0" };
    expect(targets([span], { checked: true }).map((t) => t.version)).toEqual(["latest"]);
    const release = {
      version: "1.7.0",
      url: "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.7.0/linux-x64/cli.tar.gz",
      sha512: "a".repeat(128),
    };
    const read = (more, wanted = "latest") => readRelease(JSON.stringify({ ...release, ...more }), wanted);
    expect(read({})).toEqual(release);
    expect(read({}, "1.7.0")).toEqual(release);
    expect(() => read({}, "1.6.4")).toThrow("nur noch 1.7.0");
    expect(() => read({ url: "https://example.org/cli.tar.gz" })).toThrow("fremde Adresse");
    expect(() => read({ sha512: "" })).toThrow("unbekannte Form");
  });

  it("erweitert Spannen nur um bestandene, neuere, fertige Versionen", () => {
    expect(compareVersions("0.10.0", "0.9.9")).toBeGreaterThan(0);
    const to = (...results) => widen(spans, results)[0].to;
    expect(to(result("0.181.0"))).toBe("0.181.0");
    expect(to(result("0.181.0", ["kaputt"]))).toBe("0.180.0");
    expect(to(result("0.150.0"))).toBe("0.180.0");
    expect(to(result("0.181.0-alpha.1"))).toBe("0.180.0");
    expect(widen(spans, [result("0.181.0")]).slice(1)).toEqual(spans.slice(1));
  });

  it("schreibt die Spannen in derselben Form, in der sie im Repo liegen", () => {
    const file = readFileSync("crates/devwerft-core/src/harness/checked-versions.json", "utf8");
    expect(formatSpans(JSON.parse(file))).toBe(file);
  });

  it("gibt Agenten weder Anmeldungen noch Netz", () => {
    const env = cleanEnv({ PATH: "/usr/bin", HOME: "/home/ich", ANTHROPIC_API_KEY: "geheim" }, "/leer", "/bin-agent");
    expect(JSON.stringify(env)).not.toMatch(/geheim|\/home\/ich/);
    expect(env.PATH.startsWith("/bin-agent")).toBe(true);
    expect(env.HTTPS_PROXY).toContain("127.0.0.1");
  });

  it("nennt Agent und Version, wenn etwas bricht", () => {
    expect(readResult('Hinweis\n{"label":"Codex","faults":["x"]}\n')).toEqual({ label: "Codex", faults: ["x"] });
    expect(readResult("Absturz")).toBeNull();
    const text = summary([result("0.181.0", ["Vorsichtig: ~~~ kaputt"]), result("1.0.0", ["Netz"], { broken: true })]);
    expect(text).toContain("| Codex | 0.181.0 | bricht |");
    expect(text).toContain("Codex 0.181.0:\n\n~~~text\nVorsichtig:  kaputt\n~~~");
    expect(text).toContain("| Codex | 1.0.0 | nicht geprüft |");
  });
});

describe("Meldung als Issue", () => {
  const url = "https://example.org/lauf";
  const first = plan([result("0.181.0", ["Vorsichtig: ~~~ kaputt"])], [], url);
  const open = { number: 7, title: first[0].title, body: first[0].body };

  it("legt ein Issue mit Agent, Version und Fehler an", () => {
    expect(first).toHaveLength(1);
    expect(first[0]).toMatchObject({ kind: "create", title: "Codex 0.181.0 bricht die Anbindung" });
    expect(first[0].body).toContain("~~~text\nVorsichtig:  kaputt\n~~~");
    expect(first[0].body).toContain("--agent @openai/codex --version 0.181.0");
  });

  it("meldet dieselbe Version nur einmal und eine neue im selben Issue", () => {
    expect(plan([result("0.181.0", ["kaputt"])], [open], url)).toEqual([]);
    const next = plan([result("0.182.0", ["kaputt"])], [open], url);
    expect(next).toMatchObject([{ kind: "update", number: 7, title: "Codex 0.182.0 bricht die Anbindung" }]);
  });

  it("schließt das Issue, sobald der Agent wieder besteht", () => {
    expect(plan([result("0.182.0")], [open], url)).toMatchObject([{ kind: "close", number: 7 }]);
    expect(plan([result("0.182.0")], [], url)).toEqual([]);
  });

  it("meldet nichts, wenn sich ein Paket nicht laden ließ", () => {
    expect(plan([result("latest", ["Netz"], { broken: true })], [open], url)).toEqual([]);
  });

  it("bereinigt Metadaten und prüft das Schema der Lauf-URL", () => {
    const dirty = {
      agent: "codex",
      package: "@openai/codex --> `rm -rf /`\n" + "x".repeat(200),
      label: "Codex\r\n<script>`bad`-->" + "y".repeat(200),
      version: "1.0.0\n`--evil`",
      faults: ["Zeile\u0000\u001b[31m\u202e\r\n~~~ende"],
    };
    const out = plan([dirty], [], "javascript:alert(1)");
    expect(out).toHaveLength(1);
    expect(out[0].title).not.toMatch(/[\r\n<>`]/);
    expect(out[0].title.length).toBeLessThanOrEqual(220);
    expect(out[0].body).not.toContain("javascript:");
    expect(out[0].body).toContain("Lauf: (unbekannt)");
    expect(out[0].body).not.toContain("--> `rm");
    // eslint-disable-next-line no-control-regex
    expect(out[0].body).not.toMatch(/[\u0000\u001b\u202e\r]/);
    expect(out[0].body).toContain("~~~text\nZeile[31m\nende\n~~~");
    expect(out[0].body).not.toContain("`--evil`");
  });
});
