import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// Die Vorführung darf den Kern nie erreichen, sonst wäre sie keine.
const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
  Channel: class {
    onmessage: ((msg: unknown) => void) | null = null;
  },
}));

import type { RemoteJourney } from "#lib/afar.svelte";
import type { RemoteBoard } from "#lib/afarPins.svelte";
import type { ChangeDetail, ChangeList, Checks } from "#lib/changes";
import { companion, type Update } from "#lib/companion";
import { consent } from "#lib/consent.svelte";
import type { Explanation } from "#lib/explain.svelte";
import type { FlowEvent } from "#lib/flow";
import { i18n } from "#lib/i18n/index.svelte";
import type { Ask, Page, Past } from "#lib/talk.svelte";
import { BEAT } from "./desktop";

let seen: Update[] = [];
const messages = <T extends string>(type: T) =>
  seen.flatMap((u) => (u.kind === "message" && u.message.type === type ? [u.message as Extract<typeof u.message, { type: T }>] : []));
const sessions = () => messages("status").at(-1)!.sessions;
const projects = () => messages("projects").at(-1)!.projects;
const ask = <T>(a: Ask) => companion.ask<T>(a);
const talk = (id: string, part = {}) => ask<Page>({ what: "conversation", id, ...part });
const beats = (n: number) => vi.advanceTimersByTimeAsync(BEAT * n);

beforeEach(async () => {
  vi.useFakeTimers();
  i18n.set("de");
  seen = [];
  await companion.rehearse(true);
  await companion.connect((u) => seen.push(u));
  consent.answer(true);
});

afterEach(async () => {
  await companion.disconnect();
  expect(vi.getTimerCount()).toBe(0);
  await companion.rehearse(false);
  expect(invoke).not.toHaveBeenCalled();
  vi.useRealTimers();
});

describe("Sitzungen in der Vorführung", () => {
  it("zeigt beim Verbinden eine offene Freigabe, einen Ablauf und alle Fähigkeiten", () => {
    expect(seen[0].kind).toBe("connected");
    expect(sessions().filter((s) => s.open.length)).toHaveLength(1);
    expect(sessions().filter((s) => s.flow && s.running)).toHaveLength(1);
    expect(projects().filter((p) => p.product_waits)).toHaveLength(1);
    const { abilities, remote_control } = messages("projects")[0];
    expect(remote_control).toBe(true);
    expect(abilities).toEqual({ history: true, "follow-up": true, product: true, decide: true, changes: true, explain: true, begin: true, pins: true, steer: true });
  });

  it("arbeitet nach einer Freigabe weiter und nach einer Ablehnung nicht", async () => {
    await companion.answer(3, "form-tests", { kind: "allow" });
    await beats(3);
    const page = await talk("form");
    expect(page.status).toBe("done");
    expect(page.entries.at(-1)).toMatchObject({ type: "result", success: true });
    expect(page.entries.at(-2)).toMatchObject({ type: "tool", name: "Bash" });
  });

  it("führt Abgelehntes nicht aus", async () => {
    await companion.answer(3, "form-tests", { kind: "deny", message: "Später" });
    await beats(3);
    const page = await talk("form");
    expect(page.entries.at(-1)).toMatchObject({ type: "result" });
    expect(page.entries.at(-2)).toMatchObject({ type: "request", answered: "Später" });
  });

  it("startet eine Sitzung, stellt eine Frage und wird nach der Antwort fertig", async () => {
    await companion.start("demo-app", "session", "Mach den Knopf grün", "codex");
    const { ok, session } = messages("action-result").at(-1)!;
    expect(ok).toBe(true);
    await beats(2);
    companion.refresh();
    const [question] = sessions().find((s) => s.id === session)!.open;
    if (question.kind !== "question") throw new Error("Frage fehlt");
    await companion.answer(session!, question.request_id, {
      kind: "choose",
      answers: { [question.questions[0].question]: question.questions[0].options[0].label },
    });
    await beats(4);
    const id = sessions().find((s) => s.id === session)!.conversation!;
    expect(await talk(id)).toMatchObject({ agent: "Codex", status: "done", title: "Mach den Knopf grün" });
  });

  it("nimmt Nachrichten an, lässt sie warten und zurückziehen", async () => {
    await ask({ what: "follow-up", conversation: "form", text: "Eins" });
    await ask({ what: "follow-up", conversation: "form", text: "Zwei" });
    const { waiting } = await talk("form");
    expect(waiting.map((w) => w.text)).toEqual(["Eins", "Zwei"]);
    await ask({ what: "withdraw", conversation: "form", message: waiting[1].id });
    await companion.answer(3, "form-tests", { kind: "allow" });
    await beats(2);
    let page = await talk("form");
    expect(page.status).toBe("running");
    expect(page.waiting).toEqual([]);
    expect(page.entries.at(-1)).toEqual({ type: "task", text: "Eins" });
    await beats(4);
    page = await talk("form");
    expect(page.status).toBe("done");
  });

  it("hält an und macht mit Wartendem erst auf Wunsch weiter", async () => {
    await ask({ what: "follow-up", conversation: "form", text: "Danach" });
    await companion.stop(3);
    expect(await talk("form")).toMatchObject({ status: "interrupted", waiting: [{ text: "Danach" }] });
    await ask({ what: "send-waiting", conversation: "form" });
    await beats(4);
    expect(await talk("form")).toMatchObject({ status: "done", waiting: [] });
  });

  it("liefert lange Unterhaltungen in Stücken", async () => {
    const end = await talk("search");
    expect(end.first).toBeGreaterThan(0);
    const before = await talk("search", { before: end.first });
    expect(before.first).toBe(0);
    expect(before.entries).toHaveLength(end.first);
    const past = await ask<Past[]>({ what: "history", project: "demo-app" });
    expect(past.map((p) => [p.id, p.turns])).toEqual([["search", 3]]);
  });

  it("zeigt eine Pause und macht auf Wunsch gleich weiter", async () => {
    const paused = () => messages("status").at(-1)!.paused!;
    const [menu] = paused();
    expect(menu).toMatchObject({ id: "menu", session: 4 });
    expect(menu.at!).toBeGreaterThan(menu.until!);
    await ask({ what: "resume", id: "menu", text: "Mach weiter." });
    expect(paused()).toEqual([]);
    expect(sessions().find((s) => s.conversation === "menu")?.running).toBe(true);
    await expect(ask({ what: "resume", id: "menu", text: "Mach weiter." })).rejects.toThrow();
    await beats(5);
    const page = await talk("menu");
    expect(page.status).toBe("done");
    expect(page.entries).toContainEqual({ type: "task", text: "Mach weiter." });
  });

  it("bringt den Ablauf bis zum Pull Request und lässt neue anhalten", async () => {
    const done = () => messages("event").flatMap((m) => (m.event.kind === "flow" && m.event.event.kind === "finished" ? [m.event.event] : []));
    await companion.start("demo-app", "flow", "Export", null);
    const { session } = messages("action-result").at(-1)!;
    await beats(1);
    await companion.stop(session!);
    expect(done()).toMatchObject([{ success: false, pr_url: null }]);
    await beats(12);
    expect(done().at(-1)).toMatchObject({ success: true, pr_url: expect.any(String) });
    // Wer neu verbindet, sieht alle Schritte noch einmal.
    seen = [];
    await companion.connect((u) => seen.push(u));
    const phases = messages("event").flatMap((m) => (m.event.kind === "flow" ? [m.event.event as FlowEvent] : []));
    expect(phases.filter((e) => e.kind === "phase" && e.state === "done").length).toBeGreaterThanOrEqual(7);
    expect(sessions().some((s) => s.flow && s.running)).toBe(false);
  });
});

describe("„Mein Produkt“ in der Vorführung", () => {
  const product = () => ask<RemoteJourney>({ what: "product", project: "demo-app" });
  const act = (step: Extract<Ask, { what: "product-step" }>["step"]) =>
    ask<RemoteJourney>({ what: "product-step", project: "demo-app", step });

  it("geht vom Bild über Tipp, Pause und Wunsch bis zum fertigen Produkt mit Bildern", async () => {
    const revised = await act({ do: "revise", text: "Mit Fotos" });
    expect(revised.journey.picture!.features.at(-1)!.title).toBe("Mit Fotos");
    await act({ do: "confirm", seen: revised.seen!, keep: [0, 1], answers: [1] });
    await beats(5);
    let view = await product();
    expect(view.journey.status).toMatchObject({ state: "needs-you", need: "stuck" });
    expect(view.journey.picture!.later).toContain("Mit Fotos");
    await act({ do: "retry", hint: "Nimm den ersten Test" });
    await act({ do: "pause" });
    await beats(5);
    expect((await product()).journey.status.state).toBe("paused");
    await act({ do: "continue" });
    await act({ do: "wish", text: "Dunkler Modus" });
    await beats(20);
    view = await product();
    expect(view.journey.status.state).toBe("idle");
    expect(view.journey.wishes).toEqual([]);
    expect(view.steps.map((s) => [s.title, s.status]).at(-1)).toEqual(["Dunkler Modus", "done"]);
    const names = [...view.journey.trial!.pictures, view.journey.trial!.features[0].before!];
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      for (const name of names) {
        const { data, total } = await ask<{ data: string; total: number }>({ what: "product-picture", project: "demo-app", name, from: 0 });
        expect(atob(data).slice(1, 4)).toBe("PNG");
        // Ein Stück genügt, sonst fragte das Handy vergeblich nach dem Rest.
        expect(total).toBeLessThan(120_000);
      }
    }
  });

  it("beginnt aus einer Idee vom Handy genau ein neues Produkt", async () => {
    const idea: Ask = { what: "begin", key: "0123456789abcdef", name: "Gießplan", idea: "Wann war welche Pflanze dran?", language: "de", photos: ["foto"] };
    const { project } = await ask<{ project: string }>(idea);
    expect(await ask(idea)).toEqual({ project });
    expect(projects().map((p) => p.name)).toHaveLength(3);
    const look = () => ask<RemoteJourney>({ what: "product", project });
    expect((await look()).journey).toMatchObject({ picture: null, status: { state: "working" } });
    await beats(1);
    const shown = await look();
    expect(shown.journey).toMatchObject({ status: { state: "needs-you", need: "confirm" }, picture: { title: "Gießplan" } });
    await ask({ what: "product-step", project, step: { do: "confirm", seen: shown.seen!, keep: [0], answers: [] } });
    await beats(8);
    expect((await look()).journey.status.state).toBe("idle");
    // Das andere Produkt wartet weiter.
    expect((await product()).journey.status.state).toBe("needs-you");
  });

  it("überspringt eine Aufgabe und baut danach Wünsche", async () => {
    await act({ do: "confirm", seen: "bild-1", keep: [0, 1, 2], answers: [0] });
    await beats(5);
    await act({ do: "skip" });
    await beats(8);
    expect((await product()).journey.status.state).toBe("idle");
    await act({ do: "wish", text: "Größere Schrift" });
    await beats(8);
    const view = await product();
    expect(view.journey.status.state).toBe("idle");
    expect(view.steps.every((s) => s.status === "done")).toBe(true);
  });
});

describe("Pins in der Vorführung", () => {
  const act = (a: { what: "pins" } | { what: "pin-note"; pin: number; text: string } | { what: "pin-stop" | "pin-go-on"; pin: number | null }) =>
    ask<RemoteBoard>({ ...a, project: "demo-site" } as Ask);
  const states = (board: RemoteBoard) => board.threads.map((p) => p.state);
  const site = () => projects().find((p) => p.id === "demo-site")!;

  it("wartet mit einer Frage und arbeitet nach der Antwort bis zum Ende", async () => {
    expect(site()).toMatchObject({ online: { state: "good" }, pins: { open: 2, running: 1, waits: 1 } });
    const board = await act({ what: "pin-note", pin: 1, text: "Montag" });
    expect(states(board)).toEqual(["running", "running", "done"]);
    expect(site().pins!.waits).toBe(0);
    await beats(12);
    expect(states(await act({ what: "pins" }))).toEqual(["done", "done", "done"]);
    expect(site().pins!.open).toBe(0);
    await expect(act({ what: "pin-note", pin: 1, text: "Doch Sonntag" })).rejects.toThrow();
  });

  it("hält an und macht weiter, einzeln und zusammen", async () => {
    expect((await act({ what: "pin-note", pin: 2, text: "Nur die hellen" })).threads[1].unread).toBe(1);
    expect(states(await act({ what: "pin-stop", pin: 2 }))).toEqual(["stuck", "paused", "done"]);
    await beats(4);
    expect(states(await act({ what: "pin-go-on", pin: null }))).toEqual(["stuck", "running", "done"]);
    expect(states(await act({ what: "pin-go-on", pin: 1 }))).toEqual(["running", "running", "done"]);
    expect(states(await act({ what: "pin-stop", pin: null }))).toEqual(["paused", "paused", "done"]);
    await expect(ask({ what: "pins", project: "demo-app" })).rejects.toThrow();
    await expect(act({ what: "pin-go-on", pin: 9 })).rejects.toThrow();
  });
});

it("zeigt Änderungen, verdeckte Dateien, rote CI und Pull Requests", async () => {
  const { files } = await ask<ChangeList>({ what: "changes", project: "demo-site" });
  expect(files.some((f) => f.withheld)).toBe(true);
  for (const f of files.filter((f) => !f.withheld && !f.binary)) {
    const { hunks } = await ask<ChangeDetail>({ what: "change", project: "demo-site", key: f.key });
    const sum = (key: "added" | "removed") => hunks.reduce((n, h) => n + h[key], 0);
    expect([sum("added"), sum("removed")]).toEqual([f.added, f.removed]);
  }
  const red = await ask<Checks>({ what: "checks", project: "demo-site" });
  expect(red.ci?.state).toBe("failure");
  expect(red.pulls).toHaveLength(red.total);
  expect((await ask<Checks>({ what: "checks", project: "demo-app" })).ci?.state).toBe("success");
  expect((await ask<ChangeList>({ what: "changes", project: "demo-app" })).files).toEqual([]);
});

it("sagt es, wenn es etwas nicht gibt", async () => {
  await expect(talk("fehlt")).rejects.toThrow();
  await expect(ask({ what: "change", project: "demo-site", key: "fehlt" })).rejects.toThrow();
  await expect(ask({ what: "product-picture", project: "demo-app", name: "fehlt", from: 0 })).rejects.toThrow();
  await expect(companion.info()).rejects.toThrow();
});

describe("Erklärungen in der Vorführung", () => {
  it("passen zu den Möglichkeiten der Frage", async () => {
    const product = await ask<RemoteJourney>({ what: "product", project: projects().find((p) => p.product)!.id });
    const { questions } = product.journey.picture!;
    const found = await ask<Explanation>({ what: "explain-picture", project: "x", seen: product.seen!, question: 0, language: "de" });
    expect(found.options).toHaveLength(questions[0].options.length);
    const request = await ask<Explanation>({ what: "explain-request", session: 1, request: "r", question: 0, language: "de" });
    expect(request.options).toHaveLength(2);
  });
});
