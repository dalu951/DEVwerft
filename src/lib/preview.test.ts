import { beforeEach, describe, expect, it, vi } from "vitest";
import { i18n } from "./i18n/index.svelte";
import {
  MAX_PINS,
  PreviewSession,
  failureText,
  keyAction,
  layers,
  spotName,
  turn,
  wishText,
  type Action,
  type Knob,
  type Scene,
  type SceneElement,
  type Spot,
} from "./preview.svelte";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: class {} }));

const element = (id: number, selector: string, more: Partial<SceneElement> = {}): SceneElement => ({
  id, kind: "button", label: "Neu", selector, x: 0, y: 0, w: 10, h: 10, parent: null, ...more,
});
const scene = (more: Partial<Scene> = {}): Scene => ({
  picture: "data:1", width: 1280, height: 800, scroll: 0, full: 2000, page: "/", phone: false,
  elements: [element(0, "body", { kind: "page", w: 1280, h: 800 }), element(1, "#neu", { parent: 0 })], ...more,
});
const spot = (more: Partial<Spot> = {}): Spot => ({
  kind: "button", label: "Neu", selector: "#neu", html: "<button>", page: "/", phone: false, dark: false,
  clues: { text: "Neu" }, paints: [{ part: "background", token: "color-primary", value: "#2563eb" }], places: [], direct: "ready", ...more,
});

const calls = (command: string) => invoke.mock.calls.filter(([c]) => c === command).map(([, args]) => args);
let answers: Record<string, (args: Record<string, unknown>) => unknown>;

beforeEach(() => {
  i18n.set("de");
  answers = {
    preview_open: () => scene(),
    preview_act: ({ action }) => scene({ phone: (action as { phone?: boolean }).phone ?? false }),
    preview_inspect: () => spot(),
    preview_mark: ({ number }) => ({ name: `stelle-${number}.png`, kind: "image", bytes: 1 }),
    preview_send: () => null,
    preview_try: () => ({ scene: scene({ picture: "data:neu" }), problems: [{ text: "a" }] }),
    preview_save: () => ({ view: { running: false }, scene: scene(), shown: true }),
    design_overview: () => ({ choice: { radius: 10, font: "sans", headingFont: "serif" } }),
  };
  invoke.mockReset();
  invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => answers[command]?.(args));
});

async function opened() {
  const session = new PreviewSession("/p");
  await session.open();
  return session;
}

async function pinned(count: number) {
  const session = await opened();
  await session.select(1);
  for (let i = 0; i < count; i++) {
    session.wish = `Wunsch ${i}`;
    await session.pin();
  }
  return session;
}

describe("Hilfen", () => {
  it("zeigt nur, was der Mensch geschrieben hat", () => {
    expect(wishText("1 Stelle\n1. Knopf: rot\n\n<marked-places>\nSelector\n</marked-places>")).toBe("1 Stelle\n1. Knopf: rot");
    expect(wishText("Eine Rückmeldung\n\n<user-reports>\nText\n\n<marked-places>\nx\n</user-reports>")).toBe("Eine Rückmeldung");
    expect(wishText("Mach es blau")).toBe("Mach es blau");
  });

  it("nennt eine Stelle beim Namen", () => {
    expect(spotName({ kind: "button", label: "Neu" })).toBe("Knopf „Neu“");
    expect(spotName({ kind: "area", label: "" })).toBe("Bereich");
    expect(spotName({ kind: "page", label: "Alles" })).toBe("Ganze Seite");
  });

  it("legt kleine Elemente über große", () => {
    const order = layers([element(0, "a", { w: 5 }), element(1, "b", { w: 500 }), element(2, "c", { w: 50 })]);
    expect([0, 1, 2].map((id) => order.get(id))).toEqual([3, 1, 2]);
  });

  it("gibt nur Tasten weiter, die der Seite gehören", () => {
    const key = (key: string, more = {}) => keyAction({ key, ctrlKey: false, metaKey: false, altKey: false, ...more });
    expect(key("ä")).toEqual({ do: "enter", text: "ä" });
    expect(key("@", { ctrlKey: true, altKey: true })).toEqual({ do: "enter", text: "@" });
    expect(key("Enter")).toEqual({ do: "press", key: "Enter" });
    expect(key("Tab")).toBeNull();
    expect(key("k", { ctrlKey: true })).toBeNull();
    expect(key("k", { metaKey: true })).toBeNull();
  });

  it("stellt jeden Regler nur einmal", () => {
    const color = (value: string, dark = false): Knob => ({ knob: "color", token: "color-primary", value, dark });
    let knobs = turn(turn([], color("#111111")), color("#222222"));
    expect(knobs).toEqual([color("#222222")]);
    for (const knob of [color("#333333", true), { knob: "corners", value: 6 }, { knob: "corners", value: 16 }, { knob: "font", heading: true, value: "serif" }, { knob: "font", heading: false, value: "mono" }] as Knob[]) {
      knobs = turn(knobs, knob);
    }
    expect(knobs).toHaveLength(5);
  });

  it("hat für jeden Fehler einen Text", () => {
    for (const reason of ["closed", "no-browser", "no-page", "needs-setup", "gone"] as const) {
      expect(failureText({ reason })).not.toContain("preview.fail");
    }
    expect(failureText({ reason: "start", message: "x" })).toContain("startet");
    expect(failureText({ reason: "other", message: "x" })).toBe("x");
  });
});

describe("Vorschau", () => {
  it("fasst Geblättertes und Getipptes zusammen, solange etwas läuft", async () => {
    const session = await opened();
    const scroll = (by: number): Action => ({ do: "scroll", by });
    const all = [scroll(10), scroll(20), scroll(30), { do: "enter", text: "a" }, { do: "enter", text: "b" }] as Action[];
    const done = all.map((a) => session.act(a));
    expect(session.busy).toBe(true);
    await Promise.all(done);
    const sent = calls("preview_act").map((c) => c.action);
    expect(sent.filter((a) => a.do === "scroll").reduce((n, a) => n + a.by, 0)).toBe(60);
    expect(sent.filter((a) => a.do === "enter").map((a) => a.text).join("")).toBe("ab");
    expect(sent.length).toBeLessThan(all.length);
    expect(session.busy).toBe(false);
  });

  it("wählt nur auf dem Bild, das der Mensch gesehen hat", async () => {
    const session = await opened();
    const moved = session.act({ do: "click", x: 1, y: 1 });
    await Promise.all([moved, session.select(1)]);
    expect(session.spot).toBeNull();
    await session.select(1);
    expect(session.selected?.id).toBe(1);
    expect(session.text).toBe("Neu");
    await session.act({ do: "show-as", phone: true });
    expect(session.spot).toBeNull();
  });

  it("behält die Stelle, wenn sie aus dem Bild gerät", async () => {
    const session = await opened();
    await session.select(1);
    session.wish = "größer";
    expect(session.canPin).toBe(true);
    answers.preview_act = () => scene({ elements: [] });
    await session.act({ do: "scroll", by: 900 });
    expect(session.spot).not.toBeNull();
    expect(session.canPin).toBe(false);
    await session.pin();
    expect(session.pins).toHaveLength(0);
  });

  it("schickt drei Wünsche zusammen, auch den noch nicht angehefteten", async () => {
    const session = await pinned(2);
    expect(session.pinsHere(session.selected!).map((p) => p.number)).toEqual([1, 2]);
    session.wish = " und rot ";
    const view = { running: true };
    answers.preview_send = () => view;
    const seen = vi.fn();
    expect(await session.send(seen)).toBe(true);
    expect(seen).toHaveBeenCalledWith(view);
    const [sent] = calls("preview_send");
    expect(sent.pins.map((p: { number: number; wish: string; picture: string; name: string }) => [p.number, p.wish, p.picture, p.name])).toEqual([
      [1, "Wunsch 0", "stelle-1.png", "Knopf „Neu“"],
      [2, "Wunsch 1", "stelle-2.png", "Knopf „Neu“"],
      [3, "und rot", "stelle-3.png", "Knopf „Neu“"],
    ]);
    expect(sent.set).toBe(calls("preview_mark")[0].set);
    expect(session.dirty).toBe(false);
  });

  it("behält Nummern und Wünsche, wenn etwas schiefgeht", async () => {
    const session = await pinned(2);
    await session.unpin(1);
    expect(calls("attachments_remove")[0].name).toBe("stelle-1.png");
    session.wish = "x";
    await session.pin();
    expect(session.pins.map((p) => p.number)).toEqual([2, 3]);
    answers.preview_send = () => Promise.reject({ reason: "other", message: "voll" });
    expect(await session.send(vi.fn())).toBe(false);
    expect(session.error).toBe("voll");
    expect(session.pins).toHaveLength(2);
    // Auch nach dem Ende der Vorschau lassen sie sich noch abschicken.
    answers.preview_act = () => Promise.reject({ reason: "closed" });
    await session.act({ do: "look" });
    expect(session.failure?.reason).toBe("closed");
    answers.preview_send = () => null;
    expect(await session.send(vi.fn())).toBe(true);
  });

  it("nimmt höchstens zehn Wünsche und schickt nichts Leeres", async () => {
    const session = await pinned(MAX_PINS + 1);
    expect(session.pins).toHaveLength(MAX_PINS);
    expect(await (await opened()).send(vi.fn())).toBe(false);
  });

  it("probiert ein Aussehen aus, verwirft es und behält es beim Bedienen", async () => {
    const session = await opened();
    await session.select(1);
    const paint = session.spot!.paints[0];
    expect([session.color(paint), session.corners, session.font(true), session.font(false)]).toEqual(["#2563eb", 10, "serif", "sans"]);
    const color = (value: string): Knob => ({ knob: "color", token: "color-primary", value, dark: false });
    await Promise.all([session.turn(color("#111111")), session.turn(color("#0f766e")), session.turn({ knob: "corners", value: 24 }), session.turn({ knob: "font", heading: true, value: "mono" })]);
    expect(calls("preview_try").length).toBeLessThan(4);
    expect(calls("preview_try").at(-1)!.knobs).toHaveLength(3);
    expect([session.color(paint), session.corners, session.font(true)]).toEqual(["#0f766e", 24, "mono"]);
    expect(session.problems).toHaveLength(1);
    const tried = calls("preview_try").length;
    await session.act({ do: "restart" });
    expect(calls("preview_try")).toHaveLength(tried + 1);
    await session.discard();
    expect(calls("preview_try").at(-1)!.knobs).toEqual([]);
    expect(session.dirty).toBe(false);
  });

  it("übernimmt Aussehen und Text ohne Auftrag an einen Agenten", async () => {
    const session = await opened();
    await session.select(1);
    await session.turn({ knob: "corners", value: 24 });
    const seen = vi.fn();
    await session.saveDesign(seen);
    expect(calls("preview_save")[0]).toMatchObject({ change: { what: "design", knobs: [{ value: 24 }] }, label: "Aussehen geändert" });
    expect(session.knobs).toEqual([]);
    expect(session.note).toContain("Übernommen");

    await session.saveText(seen);
    expect(calls("preview_save")).toHaveLength(1);
    session.text = " Hinzufügen ";
    answers.preview_save = () => ({ view: null, scene: scene({ elements: [] }), shown: false });
    await session.saveText(seen);
    expect(calls("preview_save")[1]).toMatchObject({ change: { what: "text", new: "Hinzufügen" }, label: "Text geändert: „Hinzufügen“" });
    expect(session.note).toContain("neu gebaut");
    expect(session.spot).toBeNull();
    expect(seen).toHaveBeenCalledTimes(1);
    expect(calls("preview_send")).toHaveLength(0);
  });

  it("sagt, dass gespeichert ist, auch wenn die Vorschau danach zu ist", async () => {
    const session = await opened();
    await session.select(1);
    session.text = "Plus";
    answers.preview_save = () => ({ view: null, scene: null, shown: false });
    await session.saveText(vi.fn());
    expect(session.note).toContain("Übernommen");
    expect(session.failure).toEqual({ reason: "closed" });
  });

  it("öffnet nach einem Fehler neu und räumt beim Schließen auf", async () => {
    answers.preview_open = () => Promise.reject({ reason: "no-browser" });
    const session = await opened();
    expect(session.failure).toEqual({ reason: "no-browser" });
    await session.act({ do: "look" });
    expect(calls("preview_act")).toHaveLength(0);
    answers.preview_open = () => scene();
    await session.open();
    expect(session.failure).toBeNull();
    answers.preview_inspect = () => Promise.reject(new Error("kaputt"));
    await session.select(1);
    expect(session.error).toBe("kaputt");
    answers.preview_inspect = () => spot();
    await session.select(1);
    session.wish = "x";
    await session.pin();
    session.close();
    expect(calls("preview_close")).toHaveLength(1);
    expect(calls("attachments_remove")).toHaveLength(1);
  });
});
