import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { choice, RemoteProduct, type RemoteJourney } from "#lib/afar.svelte";
import type { ProductPicture } from "#lib/journey";
import type { Ask, Asker } from "#lib/talk.svelte";

const picture: ProductPicture = {
  title: "Rezeptbuch",
  summary: "Sammelt Rezepte.",
  audience: "",
  features: [
    { title: "Anlegen", detail: "" },
    { title: "Suchen", detail: "" },
  ],
  later: [],
  technology: "",
  questions: [{ question: "Nur für dich?", options: ["Ja", "Nein"], recommended: 0, answer: null }],
};

const view = (running = false, at = 1): RemoteJourney => ({
  journey: {
    name: "Rezeptbuch",
    stage: "confirm",
    status: { state: "needs-you", need: "confirm" },
    picture,
    wishes: [],
    inbox: [],
    released: false,
    trial: { at, commit: "", unseen: null, faults: [], pictures: ["start.png"], features: [] },
    log: [],
  },
  running,
  live: { task: null, phase: null, tool: "", detail: "" },
  steps: [],
  seen: "abc",
});

/** Ein Rechner, der antwortet, was der Test vorgibt. */
function desktop(answer: (ask: Ask) => unknown) {
  const asked: Ask[] = [];
  const ask: Asker = async <T>(a: Ask) => {
    asked.push(a);
    return (await answer(a)) as T;
  };
  return { asked, product: new RemoteProduct(ask) };
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("Auswahl am Bild", () => {
  it("nennt nur Nummern, ohne Wahl gilt die Empfehlung", () => {
    expect(choice(picture, picture)).toEqual({ keep: [0, 1], answers: [0] });
    const chosen = { ...picture, features: [picture.features[1]], questions: [{ ...picture.questions[0], answer: "Nein" }] };
    expect(choice(picture, chosen)).toEqual({ keep: [1], answers: [1] });
  });
});

describe("Mein Produkt am Handy", () => {
  it("sieht beim Bauen öfter nach und hört beim Schließen auf", async () => {
    let running = true;
    const { asked, product } = desktop(() => view(running));
    await product.open("p");
    await vi.advanceTimersByTimeAsync(4_000);
    expect(asked).toHaveLength(2);
    running = false;
    await vi.advanceTimersByTimeAsync(4_000);
    await vi.advanceTimersByTimeAsync(4_000);
    expect(asked).toHaveLength(3);
    await product.open(null);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(asked).toHaveLength(3);
    expect(product.view).toBeNull();
  });

  it("bestätigt genau das gezeigte Bild", async () => {
    const { asked, product } = desktop(() => view());
    await product.open("p");
    expect(await product.confirm(picture)).toBe(true);
    expect(asked.at(-1)).toEqual({
      what: "product-step",
      project: "p",
      step: { do: "confirm", seen: "abc", keep: [0, 1], answers: [0] },
    });
  });

  it("zeigt nach einer Absage den neuen Stand und den Grund", async () => {
    const { product } = desktop((a) => {
      if (a.what === "product-step") throw new Error("Das hat sich inzwischen geändert.");
      return view(true);
    });
    await product.open("p");
    expect(await product.act({ do: "skip" })).toBe(false);
    expect(product.error).toBe("Das hat sich inzwischen geändert.");
    expect(product.view?.running).toBe(true);
    expect(product.busy).toBe(false);
  });

  it("lässt eine späte Antwort keine neuere überschreiben", async () => {
    let late: (v: RemoteJourney) => void = () => {};
    let first = true;
    const { product } = desktop((a) => {
      if (a.what === "product-step") return view(true);
      if (!first) return new Promise<RemoteJourney>((done) => (late = done));
      first = false;
      return view();
    });
    await product.open("p");
    const slow = product.refresh();
    await product.act({ do: "continue" });
    late(view(false));
    await slow;
    expect(product.view?.running).toBe(true);
  });

  it("setzt Bilder aus Stücken zusammen und holt jedes nur einmal", async () => {
    const { asked, product } = desktop((a) => {
      if (a.what !== "product-picture") return view();
      return { data: a.from === 0 ? "AAAA" : "BBBB", total: 130_000, mark: "m" };
    });
    await product.open("p");
    expect(await product.picture("start.png")).toBe("data:image/png;base64,AAAABBBB");
    await product.picture("start.png");
    expect(asked.filter((a) => a.what === "product-picture")).toHaveLength(2);
  });

  it("beginnt neu, wenn das Bild mittendrin ersetzt wird", async () => {
    let n = 0;
    const { product } = desktop((a) => {
      if (a.what !== "product-picture") return view();
      n += 1;
      return { data: n < 3 ? "ALT_" : "NEU_", total: 130_000, mark: n === 1 ? "alt" : "neu" };
    });
    await product.open("p");
    expect(await product.picture("start.png")).toBe("data:image/png;base64,NEU_NEU_");
  });

  it("lässt nur Fragen zum gezeigten Bild erklären", async () => {
    const { asked, product } = desktop(() => ({ ...view(false), seen: "m1" }));
    expect(product.explainer).toBeNull();
    await product.open("p");
    const by = product.explainer!;
    if (!("ask" in by)) throw new Error("kein Handy");
    await by.ask(1, "en");
    expect(asked.at(-1)).toEqual({ what: "explain-picture", project: "p", seen: "m1", question: 1, language: "en" });
  });
});
