import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { i18n } from "./i18n/index.svelte";
import speech from "./i18n/messages/speech";
import {
  SPEECH_LANGUAGE_KEY,
  clock,
  insertAt,
  megabytes,
  meter,
  rememberLanguage,
  speechApi,
  speechError,
  spokenLanguage,
} from "./speech";

beforeEach(() => {
  invoke.mockReset().mockResolvedValue(null);
  const saved = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => void saved.set(key, value),
  });
});

describe("Diktat einfügen", () => {
  it("ergänzt Leerzeichen nur, wo sie fehlen", () => {
    expect(insertAt("", "Baue eine Suche.", 0)).toEqual({ value: "Baue eine Suche.", caret: 16 });
    expect(insertAt("Bitte", "schnell", 5).value).toBe("Bitte schnell");
    expect(insertAt("Bitte ", "schnell", 6).value).toBe("Bitte schnell");
    expect(insertAt("Bitte.", "ganz schnell", 5).value).toBe("Bitte ganz schnell.");
    expect(insertAt("vorn hinten", "Mitte", 5)).toEqual({ value: "vorn Mitte hinten", caret: 10 });
  });

  it("hält eine veraltete Schreibmarke aus", () => {
    expect(insertAt("kurz", "Text", 99).value).toBe("kurz Text");
    expect(insertAt("kurz", "Text", -1).value).toBe("Text kurz");
  });
});

describe("Anzeige", () => {
  it("zeigt Zeit, Größe und Lautstärke", () => {
    expect(clock(0)).toBe("0:00");
    expect(clock(75.4)).toBe("1:15");
    expect(megabytes(264_464_607)).toBe("264");
    expect(meter(0)).toBe(0);
    expect(meter(1)).toBe(1);
    expect(meter(0.03)).toBeGreaterThan(0.3);
    expect(meter(0.0001)).toBe(0);
  });

  it("merkt sich die Sprache, sonst gilt die der Oberfläche", () => {
    expect(spokenLanguage()).toBe(i18n.locale);
    rememberLanguage("en");
    expect(localStorage.getItem(SPEECH_LANGUAGE_KEY)).toBe("en");
    expect(spokenLanguage()).toBe("en");
  });
});

describe("Fehler", () => {
  it("werden zu Sätzen, Abbrechen ist keiner", () => {
    expect(speechError("[mute] Vom Mikrofon kam kein Ton.")).toBe(speech[i18n.locale]["speech.error.mute"]);
    expect(speechError("[stopped] Angehalten.")).toBeNull();
    expect(speechError("[neu] Etwas anderes")).toBe("Etwas anderes");
    expect(speechError("ohne Code")).toBe("ohne Code");
  });
});

it("ruft die Befehle mit den richtigen Namen auf", async () => {
  await speechApi.status();
  await speechApi.install("small");
  await speechApi.stopInstall();
  await speechApi.choose("large");
  await speechApi.remove("large");
  await speechApi.openSource();
  await speechApi.start();
  await speechApi.progress(3);
  await speechApi.finish(3, "de");
  await speechApi.cancel(3);
  expect(invoke.mock.calls).toEqual([
    ["speech_status"],
    ["speech_install", { id: "small" }],
    ["speech_install_stop"],
    ["speech_choose", { id: "large" }],
    ["speech_remove", { id: "large" }],
    ["speech_open_source"],
    ["speech_start"],
    ["speech_progress", { id: 3 }],
    ["speech_finish", { id: 3, language: "de" }],
    ["speech_cancel", { id: 3 }],
  ]);
});
