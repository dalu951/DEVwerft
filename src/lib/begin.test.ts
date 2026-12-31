import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), Channel: class {} }));

import { MAX_PHOTOS, NewProduct } from "#lib/begin.svelte";
import { Refused } from "#lib/companion";
import { byteLength, fitted } from "#lib/photo";
import type { Ask, Asker } from "#lib/talk.svelte";

type Begin = Extract<Ask, { what: "begin" }>;
type Piece = Extract<Ask, { what: "begin-photo" }>;

const lost = () => {
  throw new Error("Die Verbindung ist unterbrochen.");
};

/** Ein Rechner, der wie der echte je Kennung ein Projekt anlegt. */
function desktop() {
  const state = { asked: [] as Ask[], photos: new Map<string, number>(), projects: new Map<string, string>(), before: () => {}, after: () => {} };
  const ask: Asker = async <T>(a: Ask) => {
    state.asked.push(a);
    state.before();
    let answer: unknown = null;
    if (a.what === "begin-photo") {
      const have = a.from === 0 ? 0 : (state.photos.get(a.photo) ?? 0);
      expect(a.from).toBe(have);
      state.photos.set(a.photo, have + atob(a.data).length);
    } else if (a.what === "begin") {
      const missing = a.photos.filter((p) => !state.photos.has(p));
      if (state.projects.has(a.key) || !missing.length) {
        if (!state.projects.has(a.key)) state.projects.set(a.key, `p${state.projects.size + 1}`);
        answer = { project: state.projects.get(a.key) };
      } else answer = { missing };
    }
    state.after();
    return answer as T;
  };
  return { state, ask, begins: () => state.asked.filter((a): a is Begin => a.what === "begin") };
}

const small = async () => btoa("x".repeat(300_000));
const shot = [new Blob(["x"])];

beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => void kept.set(k, v),
    removeItem: (k: string) => void kept.delete(k),
  });
});

describe("Neues Produkt vom Handy", () => {
  it("schlägt einen Namen vor und beginnt danach von vorn", async () => {
    const { ask, begins } = desktop();
    const p = new NewProduct(ask);
    expect(await p.send()).toBeNull();
    p.idea = "Ein Rezeptbuch für die Familie";
    expect(p.name).toBe("Rezeptbuch");
    expect(await p.send()).toBe("p1");
    expect(p.idea).toBe("");
    expect(p.sent).toBe(false);
    p.idea = "Ein Kalender";
    p.typedName = "Termine";
    expect(await p.send()).toBe("p2");
    expect(begins().map((b) => b.name)).toEqual(["Rezeptbuch", "Termine"]);
  });

  it("schickt Fotos in Stücken und nur, was fehlt", async () => {
    const { state, ask } = desktop();
    const p = new NewProduct(ask, true, small);
    p.idea = "Zähler";
    await p.attach(shot);
    expect(await p.send()).toBe("p1");
    const pieces = state.asked.filter((a): a is Piece => a.what === "begin-photo");
    expect(pieces.map((a) => [a.from, a.total])).toEqual([[0, 300_000], [120_000, 300_000], [240_000, 300_000]]);
    expect([...state.photos.values()]).toEqual([300_000]);
  });

  it("legt nach einem Funkloch kein zweites Projekt an", async () => {
    const { state, ask, begins } = desktop();
    const p = new NewProduct(ask);
    p.idea = "Zähler";
    // Angelegt, aber die Antwort geht verloren.
    state.after = lost;
    expect(await p.send()).toBeNull();
    expect(p.sent).toBe(true);
    expect(p.error).toContain("unterbrochen");

    // Auch nach einem Neustart der App.
    state.after = () => {};
    const again = new NewProduct(ask);
    expect([again.idea, again.sent]).toEqual(["Zähler", true]);
    expect(await again.send()).toBe("p1");
    expect(state.projects.size).toBe(1);
    expect(begins()[0]).toEqual(begins()[1]);
    expect(new NewProduct(ask).idea).toBe("");
  });

  it("lässt sich nach einer Absage ändern", async () => {
    const { state, ask } = desktop();
    const p = new NewProduct(ask);
    p.idea = "Zähler";
    state.before = () => {
      throw new Refused("Nicht freigegeben.");
    };
    expect(await p.send()).toBeNull();
    expect([p.sent, p.error]).toEqual([false, "Nicht freigegeben."]);
  });

  it("sagt, wenn Fotos nach einem Neustart fehlen", async () => {
    const { state, ask } = desktop();
    const p = new NewProduct(ask, true, small);
    p.idea = "Zähler";
    await p.attach(shot);
    state.before = lost;
    await p.send();
    state.before = () => {};
    const again = new NewProduct(ask, true, small);
    expect(await again.send()).toBeNull();
    expect(again.sent).toBe(false);
    expect(again.error).toBeTruthy();
    expect(state.projects.size).toBe(0);
    // Ohne Fotos oder mit neuen geht es weiter.
    expect(await again.send()).toBe("p1");
  });

  it("nimmt höchstens drei lesbare Fotos", async () => {
    const p = new NewProduct(desktop().ask, false, small);
    await p.attach([...shot, ...shot, ...shot, ...shot]);
    expect(p.photos).toHaveLength(MAX_PHOTOS);
    expect(p.error).toBeTruthy();
    p.detach(p.photos[0].id);
    expect(p.photos).toHaveLength(2);
    const broken = new NewProduct(desktop().ask, false, () => Promise.reject(new Error("kaputt")));
    await broken.attach(shot);
    expect([broken.photos.length, broken.busy]).toEqual([0, false]);
    expect(broken.error).toBeTruthy();
  });

  it("merkt sich in der Vorführung nichts und übersteht Beschädigtes", () => {
    const { ask } = desktop();
    const demo = new NewProduct(ask, false);
    demo.idea = "Zähler";
    demo.save();
    expect(new NewProduct(ask).idea).toBe("");
    localStorage.setItem("devwerft.companion.new-product", "{kaputt");
    expect(new NewProduct(ask).idea).toBe("");
  });
});

describe("Fotos", () => {
  it("werden nur kleiner", () => {
    expect(fitted(4000, 3000)).toEqual([1600, 1200]);
    expect(fitted(800, 600)).toEqual([800, 600]);
    expect(fitted(1, 9000)).toEqual([1, 1600]);
  });

  it("zählt Bytes hinter Base64", () => {
    for (const n of [1, 2, 3, 4]) expect(byteLength(btoa("x".repeat(n)))).toBe(n);
  });
});
