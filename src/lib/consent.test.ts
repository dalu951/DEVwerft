import { beforeEach, describe, expect, it, vi } from "vitest";

const store = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
  removeItem: (k: string) => void store.delete(k),
});

const { consent } = await import("#lib/consent.svelte");

beforeEach(() => {
  consent.rehearse(false);
  consent.revoke();
});

describe("Zustimmung vor der ersten Nachricht an eine KI", () => {
  it("fragt einmal und merkt sich ein Ja", async () => {
    const both = Promise.all([consent.ask(), consent.ask()]);
    expect(consent.asking).toBe(true);
    consent.answer(true);
    expect(await both).toEqual([true, true]);
    expect(await consent.ask()).toBe(true);
    expect(consent.asking).toBe(false);
    expect(store.size).toBe(1);
  });

  it("fragt nach einem Nein beim nächsten Mal wieder", async () => {
    const first = consent.ask();
    consent.answer(false);
    expect(await first).toBe(false);
    void consent.ask();
    expect(consent.asking).toBe(true);
    consent.answer(false);
  });

  it("lässt sich zurücknehmen", () => {
    consent.answer(true);
    consent.revoke();
    expect(consent.given).toBe(false);
    expect(store.size).toBe(0);
  });

  it("nimmt aus der Vorführung nichts mit, weder hinein noch hinaus", async () => {
    consent.rehearse(true);
    const shown = consent.ask();
    consent.answer(true);
    expect(await shown).toBe(true);
    expect(store.size).toBe(0);
    consent.rehearse(false);
    expect(consent.given).toBe(false);

    consent.answer(true);
    consent.rehearse(true);
    expect(consent.given).toBe(false);
    consent.rehearse(false);
    expect(consent.given).toBe(true);
  });

  it("schließt eine offene Frage mit dem Ende der Vorführung als Nein", async () => {
    consent.rehearse(true);
    const open = consent.ask();
    consent.rehearse(false);
    expect(await open).toBe(false);
  });
});
