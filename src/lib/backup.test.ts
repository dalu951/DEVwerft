import { beforeAll, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

import {
  applyUi,
  backup,
  collectUi,
  formatBytes,
  formatStand,
  health,
  mirrorHealth,
  orphans,
  parentOf,
  passwordProblem,
  savedOf,
  type ProjectState,
  type SavedProject,
} from "./backup";
import { i18n } from "#lib/i18n/index.svelte";

beforeAll(() => i18n.set("de"));

const NOW = 1_000_000;
const DAY = 86_400;

describe("Zustand der Sicherung", () => {
  const fine = { excluded: false, error: null, last_ok: NOW - 60 };

  it("nennt das Wichtigste zuerst", () => {
    expect(health(fine, true, NOW)).toBe("ok");
    expect(health({ ...fine, error: "voll" }, true, NOW)).toBe("error");
    expect(health({ ...fine, error: "voll", excluded: true }, true, NOW)).toBe("excluded");
    expect(health({ ...fine, last_ok: null }, true, NOW)).toBe("never");
    expect(health({ ...fine, last_ok: NOW - 4 * DAY }, true, NOW)).toBe("old");
  });

  it("verspricht nichts, wenn die Automatik aus ist", () => {
    expect(health(fine, false, NOW)).toBe("off");
    expect(health({ ...fine, last_ok: null }, false, NOW)).toBe("off");
    expect(health({ ...fine, last_ok: NOW - 4 * DAY }, false, NOW)).toBe("old");
  });

  it("kennt den Zustand eines Spiegels", () => {
    const m = { enabled: true, error: null, conflicts: [], last_ok: 1 };
    expect(mirrorHealth(m)).toBe("ok");
    expect(mirrorHealth({ ...m, last_ok: null })).toBe("waiting");
    expect(mirrorHealth({ ...m, conflicts: ["main"] })).toBe("conflict");
    expect(mirrorHealth({ ...m, error: "x", conflicts: ["main"] })).toBe("error");
    expect(mirrorHealth({ ...m, enabled: false, error: "x" })).toBe("paused");
  });
});

describe("Schutz mit Passwort", () => {
  it("nimmt nur ein langes, wiederholtes und notiertes Passwort", () => {
    expect(passwordProblem("kurz", "kurz", true)).toBe("short");
    expect(passwordProblem("lang genug!", "lang genug?", true)).toBe("different");
    expect(passwordProblem("lang genug!", "lang genug!", false)).toBe("unconfirmed");
    expect(passwordProblem("lang genug!", "lang genug!", true)).toBeNull();
    expect(passwordProblem("🔑".repeat(9), "🔑".repeat(9), true)).toBe("short");
  });

  it("zeigt die laufende Sicherung vor älteren und beschädigten", () => {
    const saved = (dir: string, encrypted: boolean, damaged = false, path = "/p") =>
      ({ dir, encrypted, damaged, path }) as unknown as SavedProject;
    const all = [saved("kaputt", true, true), saved("offen", false), saved("zu", true), saved("fremd", true, false, "/q")];
    expect(savedOf({ saved: all, protected: true }, "/p").map((s) => s.dir)).toEqual(["zu", "offen", "kaputt"]);
    expect(savedOf({ saved: all, protected: false }, "/p").map((s) => s.dir)).toEqual(["offen", "zu", "kaputt"]);
  });

  it("ruft die passenden Befehle", async () => {
    await backup.protect("geheim");
    expect(invoke).toHaveBeenLastCalledWith("backup_protect", { password: "geheim" });
    await backup.changePassword("neu");
    expect(invoke).toHaveBeenLastCalledWith("backup_password", { password: "neu" });
    await backup.unlock("geheim");
    expect(invoke).toHaveBeenLastCalledWith("backup_unlock", { password: "geheim" });
    await backup.rehearse("/p");
    expect(invoke).toHaveBeenLastCalledWith("backup_rehearse", { path: "/p" });
    for (const [call, name] of [
      [backup.offer, "backup_offer"],
      [backup.answerOffer, "backup_offer_answer"],
      [backup.unprotect, "backup_unprotect"],
      [backup.seal, "backup_seal"],
    ] as const) {
      await call();
      expect(invoke).toHaveBeenLastCalledWith(name);
    }
  });
});

describe("Hilfen", () => {
  it("findet Sicherungen ohne Projekt", () => {
    const saved = (path: string, count = 1) =>
      ({ path, stands: Array.from({ length: count }, () => ({})) }) as unknown as SavedProject;
    const project = (path: string, missing = false) => ({ path, missing }) as ProjectState;
    const found = orphans({
      saved: [saved("/da"), saved("/weg"), saved("/verschoben"), saved("/leer", 0)],
      projects: [project("/da"), project("/verschoben", true)],
    });
    expect(found.map((s) => s.path)).toEqual(["/weg", "/verschoben"]);
  });

  it("bestimmt den übergeordneten Ordner", () => {
    expect(parentOf("/home/ada/app")).toBe("/home/ada");
    expect(parentOf("/app/")).toBe("/");
    expect(parentOf("C:\\Projekte\\app")).toBe("C:\\Projekte");
    expect(parentOf("C:\\app")).toBe("C:\\");
  });

  it("zeigt Größen und Zeiten lesbar", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1_500_000)).toBe("1,5 MB");
    expect(formatBytes(25_400_000_000)).toBe("25 GB");
    expect(formatStand(1_766_000_000)).toContain("2025");
  });

  it("nimmt nur bekannte Einstellungen mit, keine Zustimmungen", () => {
    const store = new Map([
      ["devwerft.theme", "dark"],
      ["devwerft.hooks", "true"],
      ["fremd", "x"],
    ]);
    expect(collectUi({ getItem: (k) => store.get(k) ?? null })).toEqual({ "devwerft.theme": "dark" });
    const written: Record<string, string> = {};
    applyUi(
      { setItem: (k, v) => void (written[k] = v) },
      { "devwerft.locale": "en", "devwerft.hooks": "true", fremd: "x" },
    );
    expect(written).toEqual({ "devwerft.locale": "en" });
  });
});

describe("Aufrufe", () => {
  it("nennen die Parameter so, wie der Kern sie erwartet", async () => {
    await backup.run();
    expect(invoke).toHaveBeenLastCalledWith("backup_run", { path: null });
    await backup.addMirror("/p", "k", null);
    expect(invoke).toHaveBeenLastCalledWith("mirror_add", { path: "/p", accountId: "k", repo: null });
    await backup.exportApp("/f", true, {});
    expect(invoke).toHaveBeenLastCalledWith("app_data_export", { file: "/f", withHistory: true, ui: {} });
  });
});

describe("Aufrufe", () => {
  it("nennt dem Kern Projekt, Spiegel und Datei", async () => {
    const ui = { a: "b" };
    const calls: [() => Promise<unknown>, string, unknown?][] = [
      [() => backup.overview(), "backup_overview"],
      [() => backup.save(true, "hourly"), "backup_settings_save", { enabled: true, interval: "hourly" }],
      [() => backup.setFolder(null), "backup_set_folder", { path: null }],
      [() => backup.exclude("/p", true), "backup_exclude", { path: "/p", excluded: true }],
      [() => backup.run(), "backup_run", { path: null }],
      [() => backup.restore("/s", 7, "/ziel"), "backup_restore", { dir: "/s", time: 7, parent: "/ziel" }],
      [() => backup.addMirror("/p", "konto", null), "mirror_add", { path: "/p", accountId: "konto", repo: null }],
      [() => backup.setMirrorEnabled("/p", "m", false), "mirror_set_enabled", { path: "/p", id: "m", enabled: false }],
      [() => backup.removeMirror("/p", "m"), "mirror_remove", { path: "/p", id: "m" }],
      [() => backup.runMirror("/p", "m"), "mirror_run", { path: "/p", id: "m" }],
      [() => backup.exportApp("/f", false, ui), "app_data_export", { file: "/f", withHistory: false, ui }],
      [() => backup.importApp("/f"), "app_data_import", { file: "/f" }],
      [() => backup.restart(), "app_restart"],
    ];
    for (const [call, command, args] of calls) {
      invoke.mockClear();
      await call();
      expect(invoke.mock.calls).toEqual([args === undefined ? [command] : [command, args]]);
    }
  });
});
