import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { i18n } from "#lib/i18n/index.svelte";
import { certainty, learning, ruleText, type AdoptedRule, type Insight, type LearningOverview } from "#lib/learn";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("#lib/tauri", () => ({ invoke }));

const makeInsight = (overrides: Partial<Insight> = {}): Insight => ({
  id: "ins-1",
  trigger: "vor dem Commit",
  action: "Tests ausführen",
  confidence: 0.8,
  domain: "testing",
  scope: "project",
  ...overrides,
});

describe("learn", () => {
  beforeEach(() => {
    invoke.mockReset();
    i18n.set("de");
  });

  afterEach(() => i18n.set("de"));

  describe("ruleText", () => {
    it("gibt nur die Aktion zurück, wenn der Auslöser leer oder weißraumhaltig ist", () => {
      expect(ruleText(makeInsight({ trigger: "" }))).toBe("Tests ausführen");
      expect(ruleText(makeInsight({ trigger: "   \t  " }))).toBe("Tests ausführen");
    });

    it("schneidet Rand-Leerzeichen ab und schreibt den ersten Buchstaben groß", () => {
      expect(ruleText(makeInsight({ trigger: "  vor dem Commit  " }))).toBe("Vor dem Commit: Tests ausführen");
      expect(ruleText(makeInsight({ trigger: "x", action: "prüfen" }))).toBe("X: prüfen");
    });

    it("behält bereits großgeschriebene Auslöser bei", () => {
      expect(ruleText(makeInsight({ trigger: "Bei Fehlern", action: "Ursache prüfen" }))).toBe(
        "Bei Fehlern: Ursache prüfen",
      );
    });
  });

  describe("certainty", () => {
    it("ordnet Konfidenzwerte an allen Schwellenwerten korrekt zu", () => {
      expect(certainty(1.0)).toEqual({ label: "sicher", tone: "ok" });
      expect(certainty(0.7)).toEqual({ label: "sicher", tone: "ok" });
      expect(certainty(0.699)).toEqual({ label: "wahrscheinlich", tone: "warn" });
      expect(certainty(0.5)).toEqual({ label: "wahrscheinlich", tone: "warn" });
      expect(certainty(0.499)).toEqual({ label: "vorläufig", tone: "neutral" });
      expect(certainty(0)).toEqual({ label: "vorläufig", tone: "neutral" });
      expect(certainty(-0.2)).toEqual({ label: "vorläufig", tone: "neutral" });
    });

    it("übersetzt die Sicherheitsstufen ins Englische", () => {
      i18n.set("en");
      expect(certainty(0.9)).toEqual({ label: "certain", tone: "ok" });
      expect(certainty(0.6)).toEqual({ label: "likely", tone: "warn" });
      expect(certainty(0.2)).toEqual({ label: "tentative", tone: "neutral" });
    });
  });

  describe("learning API", () => {
    it("ruft overview, setEnabled und rawFile mit den erwarteten Parametern auf", async () => {
      const overview: LearningOverview = {
        enabled: true,
        problem: null,
        insights: [makeInsight()],
        rules: [{ id: "r1", text: "Vor dem Commit: Tests ausführen" }],
      };
      invoke.mockResolvedValueOnce(overview);
      expect(await learning.overview("/proj")).toEqual(overview);
      expect(invoke).toHaveBeenLastCalledWith("learning_overview", { project: "/proj" });

      invoke.mockResolvedValueOnce(undefined);
      await learning.setEnabled(false);
      expect(invoke).toHaveBeenLastCalledWith("learning_set_enabled", { enabled: false });

      invoke.mockResolvedValueOnce("# Regeln");
      expect(await learning.rawFile("/proj")).toBe("# Regeln");
      expect(invoke).toHaveBeenLastCalledWith("learning_raw_file", { project: "/proj" });
    });

    it("ruft adopt und updateRule sowohl mit als auch ohne Insight-ID auf", async () => {
      const rule: AdoptedRule = { id: "r2", text: "Kleinere PRs erstellen" };
      invoke.mockResolvedValueOnce(rule);
      expect(await learning.adopt("/proj", "ins-2", rule.text)).toEqual(rule);
      expect(invoke).toHaveBeenLastCalledWith("learning_adopt", {
        project: "/proj",
        id: "ins-2",
        text: rule.text,
      });

      invoke.mockResolvedValueOnce(rule);
      expect(await learning.adopt("/proj", null, rule.text)).toEqual(rule);
      expect(invoke).toHaveBeenLastCalledWith("learning_adopt", {
        project: "/proj",
        id: null,
        text: rule.text,
      });

      const updated: AdoptedRule = { id: "r2", text: "Sehr kleine PRs erstellen" };
      invoke.mockResolvedValueOnce(updated);
      expect(await learning.updateRule("/proj", "r2", updated.text)).toEqual(updated);
      expect(invoke).toHaveBeenLastCalledWith("learning_update_rule", {
        project: "/proj",
        id: "r2",
        text: updated.text,
      });
    });

    it("ruft removeRule, dismiss und share korrekt auf", async () => {
      invoke.mockResolvedValue(undefined);

      await learning.removeRule("/proj", "r1");
      expect(invoke).toHaveBeenLastCalledWith("learning_remove_rule", { project: "/proj", id: "r1" });

      await learning.dismiss("/proj", "ins-1");
      expect(invoke).toHaveBeenLastCalledWith("learning_dismiss", { project: "/proj", id: "ins-1" });

      await learning.share("/proj", "ins-1");
      expect(invoke).toHaveBeenLastCalledWith("learning_share", { project: "/proj", id: "ins-1" });
    });

    it("reicht Fehler aus invoke unverändert weiter", async () => {
      invoke.mockRejectedValueOnce("Lernmodul nicht verfügbar");
      await expect(learning.overview("/proj")).rejects.toBe("Lernmodul nicht verfügbar");
    });
  });
});
