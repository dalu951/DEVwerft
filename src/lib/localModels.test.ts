import { beforeAll, describe, expect, it } from "vitest";
import catalog from "../../crates/devwerft-core/src/models/local/catalog.rs?raw";
import { i18n } from "#lib/i18n/index.svelte";
import localModelTexts from "#lib/i18n/messages/localModel";
import { Remaining, adviceAgainst, blocked, bringsEngine, gigabytes, hardwareText, memory, type Offer, type Overview } from "./localModels";

const GIB = 2 ** 30;

const offer = (change: Partial<Offer> = {}): Offer => ({
  id: "gemma4-12b",
  name: "Gemma 4 12B",
  maker: "Google",
  license: "Apache 2.0",
  policy_url: null,
  fit: "good",
  context: 65_536,
  size: 7.16e9,
  needs: 10.3e9,
  download: 9e9,
  missing_space: 0,
  installed: false,
  ...change,
});

const overview = (change: Partial<Overview> = {}): Overview => ({
  hardware: { ram: 32 * GIB, gpus: [{ name: "RTX 4090", memory: 24_564 * 2 ** 20 }], shared_memory: false },
  free_space: 500e9,
  offers: [offer()],
  recommended: null,
  servers: [],
  uses: null,
  used_space: 0,
  ...change,
});

beforeAll(() => i18n.set("de"));

describe("Lokales Modell", () => {
  it("nennt Speicher wie auf der Verpackung", () => {
    expect(memory(24_564 * 2 ** 20)).toBe("24 GB");
    expect(gigabytes(17.75e9)).toBe("18 GB");
    expect(gigabytes(1.757e9)).toBe("1,8 GB");
  });

  it("beschreibt den Rechner", () => {
    expect(hardwareText(overview())).toBe(
      "RTX 4090 mit 24 GB Grafikspeicher · 32 GB Arbeitsspeicher · 500 GB frei auf der Festplatte",
    );
    const mac = overview({ hardware: { ram: 64 * GIB, gpus: [], shared_memory: true } });
    expect(hardwareText(mac)).toContain("Apple-Chip mit 64 GB");
  });

  it("rät mit dem richtigen Grund ab", () => {
    expect(adviceAgainst(overview({ recommended: "gemma4-12b" }))).toBeNull();
    expect(adviceAgainst(overview({ offers: [offer({ missing_space: 5e9 })] }))).toContain("5 GB");
    expect(adviceAgainst(overview())).toContain("kein fertiges Ollama");

    const tooBig = [offer({ fit: "too-big" })];
    const small = { ram: 32 * GIB, gpus: [{ name: "GTX", memory: 8 * GIB }], shared_memory: false };
    expect(adviceAgainst(overview({ offers: tooBig, hardware: small }))).toMatch(/hat 8 GB .* etwa 10 GB/);
    const none = { ram: 32 * GIB, gpus: [], shared_memory: false };
    expect(adviceAgainst(overview({ offers: tooBig, hardware: none }))).toContain("Prozessor");
    const mac = { ram: 16 * GIB, gpus: [], shared_memory: true };
    expect(adviceAgainst(overview({ offers: tooBig, hardware: mac }))).toContain("Dein Mac hat 16 GB");
  });

  it("sperrt nur, was nicht geht", () => {
    expect(blocked(offer())).toBeNull();
    expect(blocked(offer({ fit: "slow" }))).toBeNull();
    expect(blocked(offer({ fit: "too-big" }))).toContain("10 GB");
    expect(blocked(offer({ missing_space: 12e9 }))).toContain("12 GB");
  });

  it("schätzt die Restzeit erst, wenn es etwas zu messen gibt", () => {
    const rest = new Remaining();
    expect(rest.minutes(100)).toBeNull();
    rest.add(0, 0);
    rest.add(10, 1000);
    expect(rest.minutes(100)).toBeNull();
    rest.add(100, 10_000);
    expect(rest.minutes(1300)).toBe(2);
    // Eine neue Phase beginnt von vorn.
    rest.add(5, 11_000);
    expect(rest.minutes(1300)).toBeNull();
  });

  it("nennt Ollama nur, wenn es wirklich mitgeladen wird", () => {
    expect(bringsEngine(offer())).toBe(true);
    expect(bringsEngine(offer({ download: 7.16e9 }))).toBe(false);
    expect(bringsEngine(offer({ download: 0 }))).toBe(false);
  });

  it("hat zu jedem Modell der Liste eine Beschreibung", () => {
    const ids = [...catalog.matchAll(/model\(\s*"([^"]+)"/g)].map((m) => m[1]);
    expect(ids).toHaveLength(5);
    for (const id of ids) expect(localModelTexts.de).toHaveProperty([`localModel.note.${id}`]);
  });
});
