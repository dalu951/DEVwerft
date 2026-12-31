import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("#lib/tauri", () => ({ invoke }));

import { looksSecret, mcp, mcpHarnesses, splitCommand, validName, type McpServer, type Placement } from "#lib/mcp";

beforeEach(() => {
  invoke.mockReset().mockResolvedValue(undefined);
});

describe("mcp-Hilfsfunktionen", () => {
  it("listet alle unterstützten MCP-Agenten auf", () => {
    expect(mcpHarnesses).toEqual(["claude", "codex", "gemini", "antigravity", "qwen", "opencode", "kimi"]);
  });

  it("zerlegt Befehlszeilen inklusive Anführungszeichen", () => {
    expect(splitCommand("npx -y @org/mcp-server")).toEqual(["npx", "-y", "@org/mcp-server"]);
    expect(splitCommand('node "mein ordner/server.js" --port 3000')).toEqual([
      "node",
      "mein ordner/server.js",
      "--port",
      "3000",
    ]);
    expect(splitCommand("python3 '/tmp/mein skript.py' -v")).toEqual(["python3", "/tmp/mein skript.py", "-v"]);
    expect(splitCommand('cmd "" \'\'')).toEqual(["cmd", "", ""]);
    expect(splitCommand("  \t  ")).toEqual([]);
    expect(splitCommand("")).toEqual([]);
  });

  it("prüft gültige Servernamen", () => {
    expect(validName("github")).toBe(true);
    expect(validName("my-server_01")).toBe(true);
    expect(validName("A".repeat(64))).toBe(true);

    expect(validName("")).toBe(false);
    expect(validName("A".repeat(65))).toBe(false);
    expect(validName("my server")).toBe(false);
    expect(validName("server.local")).toBe(false);
    expect(validName("org/server")).toBe(false);
    expect(validName("äöü")).toBe(false);
  });

  it("erkennt geheime Umgebungsvariablennamen unabhängig von Groß-/Kleinschreibung", () => {
    for (const key of ["API_TOKEN", "api_key", "CLIENT_SECRET", "GITHUB_PAT", "DB_PASSWORD", "AUTH_HEADER", "token"]) {
      expect(looksSecret(key)).toBe(true);
    }
    for (const key of ["PORT", "HOST", "LOG_LEVEL", "NODE_ENV", "BASE_URL"]) {
      expect(looksSecret(key)).toBe(false);
    }
  });
});

describe("mcp-Aufrufe", () => {
  it("ruft overview mit Projektpfad oder null auf", async () => {
    const overview = { servers: [], catalog: [] };
    invoke.mockResolvedValueOnce(overview);
    expect(await mcp.overview("/projekt")).toBe(overview);
    expect(invoke).toHaveBeenLastCalledWith("mcp_overview", { project: "/projekt" });

    await mcp.overview(null);
    expect(invoke).toHaveBeenLastCalledWith("mcp_overview", { project: null });
  });

  it("fügt Katalog-Server mit allen Parametern hinzu", async () => {
    await mcp.addCatalog("ludmanager", "lud", { URL: "https://example.test" }, ["claude", "codex"], "project", "/p");
    expect(invoke).toHaveBeenCalledWith("mcp_add_catalog", {
      id: "ludmanager",
      name: "lud",
      values: { URL: "https://example.test" },
      targets: ["claude", "codex"],
      scope: "project",
      project: "/p",
    });
  });

  it("fügt eigene stdio- und http-Server hinzu", async () => {
    const stdioServer: McpServer = {
      name: "lokal",
      transport: { kind: "stdio", command: "node", args: ["server.js"], env: { NODE_ENV: "production" } },
    };
    await mcp.addCustom(stdioServer, { API_KEY: "geheim" }, null, ["claude"], "user", null);
    expect(invoke).toHaveBeenLastCalledWith("mcp_add_custom", {
      server: stdioServer,
      secretEnv: { API_KEY: "geheim" },
      token: null,
      targets: ["claude"],
      scope: "user",
      project: null,
    });

    const httpServer: McpServer = {
      name: "fern",
      transport: { kind: "http", url: "https://mcp.example.test", headers: { "X-Team": "dev" } },
    };
    await mcp.addCustom(httpServer, {}, "tok-123", ["gemini", "opencode"], "project", "/p");
    expect(invoke).toHaveBeenLastCalledWith("mcp_add_custom", {
      server: httpServer,
      secretEnv: {},
      token: "tok-123",
      targets: ["gemini", "opencode"],
      scope: "project",
      project: "/p",
    });
  });

  it("entfernt Server anhand ihrer Platzierungen", async () => {
    const placements: Placement[] = [
      { harness: "claude", scope: "user" },
      { harness: "codex", scope: "project" },
    ];
    await mcp.remove("lokal", placements, "/p");
    expect(invoke).toHaveBeenCalledWith("mcp_remove", {
      name: "lokal",
      placements,
      project: "/p",
    });
  });
});
