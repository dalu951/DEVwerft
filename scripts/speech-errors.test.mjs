// Jeder Fehlercode der Spracherkennung (ADR-0074) braucht einen Satz in der Oberfläche.
import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import speech from "../src/lib/i18n/messages/speech";

it("zu jedem Fehlercode aus dem Kern gibt es einen Satz", () => {
  const rust = readFileSync("crates/devwerft-speech/src/error.rs", "utf8");
  // Selbst angehalten braucht keine Meldung.
  const codes = [...rust.matchAll(/=> "([a-z_]+)"/g)].map((m) => m[1]).filter((code) => code !== "stopped");
  expect(codes.length).toBeGreaterThan(10);
  expect(codes.filter((code) => !(`speech.error.${code}` in speech.de))).toEqual([]);
});
