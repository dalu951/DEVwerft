import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import { i18n } from "#lib/i18n/index.svelte";
import { agentName, barredText, loginLabel, logins, maybeRetired, maySuspend, ruleText, type Login, type Stance } from "#lib/logins";

const LOGINS: Login[] = [
  "claude-plan",
  "chat-gpt",
  "kimi-plan",
  "alibaba-plan",
  "qwen-account",
  "google-account",
  "api-key",
  "cloud",
  "own-server",
  "unknown",
];
const STANCES: Stance[] = ["allowed", "attended-only", "unclear", "unknown"];

describe("Konten und Regeln", () => {
  beforeEach(() => {
    invoke.mockReset();
    i18n.locale = "de";
  });

  it("nennt jedes Konto und jede Regel in beiden Sprachen", () => {
    for (const locale of ["de", "en"] as const) {
      i18n.locale = locale;
      for (const login of LOGINS) expect(loginLabel(login)).not.toContain("logins.");
      for (const stance of STANCES)
        for (const alone of [true, false]) expect(ruleText({ login: "api-key", stance, alone })).not.toContain("logins.");
    }
  });

  it("erklärt, warum der Agent nicht von selbst startet und was hilft", () => {
    const kimi = barredText("kimi", { login: "kimi-plan", stance: "attended-only" });
    expect(kimi).toContain("Kimi Code");
    expect(kimi).toContain("Kimi-Abo");
    expect(kimi).toContain("„Modelle“");
    // Gemini CLI nimmt keine anderen Modelle an.
    const gemini = barredText("gemini", { login: "google-account", stance: "unclear" });
    expect(gemini).toContain("nicht klar");
    expect(gemini).toContain("API-Schlüssel");
    expect(gemini).not.toContain("„Modelle“");
    expect(barredText("qwen", { login: "unknown", stance: "unknown" })).toContain("erkennt nicht");
  });

  it("unterscheidet unbekannte Anmeldungen mit und ohne Risiko", () => {
    expect(ruleText({ login: "unknown", stance: "allowed", alone: true })).toContain("bleiben möglich");
    expect(ruleText({ login: "unknown", stance: "unknown", alone: false })).toContain("nichts ohne dich");
    expect(agentName("opencode")).toBe("OpenCode");
  });

  it("ruft die Befehle des Backends auf", async () => {
    invoke.mockResolvedValue(null);
    await logins.view();
    await logins.alone("kimi", "/projekt");
    await logins.useAlone("kimi", null);
    expect(invoke.mock.calls).toEqual([
      ["logins_view", { project: null }],
      ["logins_alone", { harness: "kimi", project: "/projekt" }],
      ["models_use_alone", { harness: "kimi", id: null }],
    ]);
  });

  it("erkennt, wessen Google-Konto mit Gemini CLI nicht mehr geht", () => {
    expect(maybeRetired({ kind: "gemini", login: "google-account" })).toBe(true);
    // Nicht angemeldet: Der Mensch soll es gar nicht erst mit dem Konto versuchen.
    expect(maybeRetired({ kind: "gemini", login: "unknown" })).toBe(true);
    for (const login of ["api-key", "cloud"] as const) expect(maybeRetired({ kind: "gemini", login })).toBe(false);
    expect(maybeRetired({ kind: "antigravity", login: "google-account" })).toBe(false);
  });

  it("nennt das Risiko nur bei Antigravity CLI mit Google-Konto", () => {
    expect(maySuspend({ kind: "antigravity", login: "google-account" })).toBe(true);
    expect(maySuspend({ kind: "antigravity", login: "api-key" })).toBe(false);
    expect(maySuspend({ kind: "gemini", login: "google-account" })).toBe(false);
  });
});
