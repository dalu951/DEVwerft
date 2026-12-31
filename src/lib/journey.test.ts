import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: class {} }));

import { i18n } from "#lib/i18n/index.svelte";
import {
  dataChoice,
  dataOptions,
  dataValue,
  groupStates,
  headline,
  journeyApi,
  chosenWays,
  logText,
  nowText,
  leftOpen,
  progress,
  runningProduct,
  startScript,
  stateName,
  station,
  suggestName,
  waitingText,
  offersCover,
  withAnswers,
  type JourneyState,
  type LogKind,
  type Outlook,
  type ProductPicture,
  type Status,
} from "#lib/journey";
import type { Script, TerminalInfo } from "#lib/terminal";

function view(status: Status, more: Partial<JourneyState["journey"]> = {}): JourneyState {
  return {
    running: false,
    has_copies: false,
    has_records: false,
    waits_for: null,
    steps: [],
    effort: null,
    keys: [],
    live: { task: null, phase: null, tool: "", detail: "" },
    journey: {
      project: "/p",
      name: "Rezepte",
      idea: "Rezeptbuch",
      harness: "claude",
      stage: "build",
      status,
      picture: null,
      wishes: [],
      inbox: [],
      released: false,
      trial: null,
      log: [],
      savepoints: [],
      ...more,
    },
  };
}

const script = (name: string, dev_server = true) => ({ id: `npm:${name}`, name, dev_server }) as Script;

beforeEach(() => {
  i18n.set("de");
  invoke.mockReset().mockResolvedValue(null);
});

describe("Mein Produkt", () => {
  it("schlägt aus der Idee einen brauchbaren Ordnernamen vor", () => {
    expect(suggestName("Ich möchte ein Rezeptbuch für meine Familie. Jeder …")).toBe("Rezeptbuch");
    expect(suggestName("I want a budget tracker")).toBe("Budget tracker");
    expect(suggestName("an app to track my running shoes")).toBe("App");
    expect(suggestName("Vokabeltrainer: mit Karten")).toBe("Vokabeltrainer");
    expect(suggestName('Eine App <"neu"> a/b')).toBe("App neu a");
    expect(suggestName("  ")).toBe("");
  });

  it("kennt Station und Fortschritt", () => {
    expect(station("confirm")).toBe(0);
    expect(station("live")).toBe(4);
    const step = (status: "done" | "open") => ({ id: "T", title: "x", status });
    expect(progress([step("done"), step("open"), step("open")])).toEqual({ done: 1, total: 3, percent: 33 });
    expect(progress([]).percent).toBe(0);
  });

  it("sagt in einfachen Worten, was los ist", () => {
    expect(headline(view({ state: "working" }))).toBe("Rezepte entsteht gerade");
    expect(headline(view({ state: "working" }, { released: true }))).toContain("verbessert");
    expect(headline(view({ state: "idle" }))).toBe("Rezepte ist fertig");
    expect(headline(view({ state: "paused" }))).toBe("Angehalten");
    expect(headline(view({ state: "waiting", until: 1, reason: "limit" }))).toBe("Kleine Pause");
    expect(headline(view({ state: "needs-you", need: "confirm" }))).toContain("verstanden");
    expect(headline(view({ state: "needs-you", need: "problem", message: "x" }))).toContain("brauche dich");

    const busy = view({ state: "working" });
    expect(nowText(busy)).toContain("nächsten Schritt");
    busy.live.task = { id: "T-1", title: "Suche" };
    expect(nowText(busy)).toContain("bereite");
    busy.live.phase = "implement";
    expect(nowText(busy)).toBe("Ich baue es");
    busy.journey.stage = "live";
    expect(nowText(busy)).toBe("Ich baue es");

    const renovating = view({ state: "working" }, { stage: "live", released: true });
    renovating.live.overhaul = "changing";
    expect(nowText(renovating)).toBe("Ich baue die Kopie um");
    renovating.live.tool = "browser";
    expect(nowText(renovating)).toContain("im Browser");
  });

  it("hat für jeden Verlaufseintrag einen Text", () => {
    const kinds: LogKind[] = [
      "started", "picture-ready", "confirmed", "planned", "wish-planned", "marks-planned", "route-changed", "edited", "task-done", "light-done", "light-raised", "task-retry", "task-split", "helper-took", "helper-away", "task-stuck",
      "task-skipped", "polishing", "repaired", "fault-mended", "fault-given-up", "finished", "look-changed", "care-updated", "care-ok", "care-skipped", "open-issue", "unchecked", "care-open", "overhaul-offered", "overhauled", "overhaul-failed",
      "waiting", "overslept", "paused", "restored", "own-changes-saved",
    ];
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      for (const kind of kinds) expect(logText({ at: 0, kind, detail: "3" })).not.toContain("journey.log");
    }
    i18n.set("de");
    expect(logText({ at: 0, kind: "planned", detail: "1" })).toBe("Der Plan steht: 1 Schritt.");
    expect(logText({ at: 0, kind: "planned", detail: "4" })).toBe("Der Plan steht: 4 Schritte.");
  });

  it("weiß, ob bei der letzten Prüfung etwas offen blieb", () => {
    const log = (...kinds: LogKind[]) => kinds.map((kind) => ({ at: 0, kind, detail: "" }));
    expect(leftOpen(log("care-updated", "unchecked", "finished"))).toBe("unchecked");
    expect(leftOpen(log("care-open", "unchecked", "finished"))).toBe("care-open");
    expect(leftOpen(log("care-ok", "unchecked", "finished"))).toBeNull();
    expect(leftOpen([])).toBeNull();
  });

  it("startet das Produkt nur einmal und bevorzugt den Startbefehl", () => {
    expect(startScript([script("build", false), script("dev"), script("start")])?.name).toBe("start");
    expect(startScript([script("docs"), script("dev")])?.name).toBe("dev");
    expect(startScript([script("test", false)])).toBeNull();
    const terminal = (running: boolean, dev_server: boolean) => ({ id: 1, running, dev_server }) as TerminalInfo;
    expect(runningProduct([terminal(false, true), terminal(true, false)])).toBeNull();
    expect(runningProduct([terminal(true, true)])?.id).toBe(1);
  });

  it("bietet nur Daten an, die zum Stand passen", () => {
    const offer = (id: string) => ({ id, at: 1, entries: 2 });
    const values = (more: Partial<Outlook>) =>
      dataOptions({ undone: [], now: offer(""), keep_fits: true, copies: [], proposal: { kind: "keep" }, ...more }).map((o) => o.value);
    expect(values({ copies: [offer("7")] })).toEqual(["keep", "7"]);
    expect(values({ keep_fits: false, copies: [offer("7")] })).toEqual(["7"]);
    expect(values({ keep_fits: false })).toEqual(["empty"]);
    // Ohne jetzige Daten: nichts zu wählen, außer es gibt Kopien.
    expect(values({ now: null })).toEqual([]);
    expect(values({ now: null, copies: [offer("7")] })).toEqual(["7", "keep"]);
    for (const value of ["keep", "empty", "7"]) expect(dataValue(dataChoice(value))).toBe(value);
    expect(dataChoice("7")).toEqual({ kind: "copy", id: "7" });
  });

  it("zeigt gemerkte Stände zuerst und nennt sie beim eigenen Namen", () => {
    const states = [
      { commit: "c", label: "Drucken", at: 3 },
      { commit: "b", label: "Suche", at: 2, name: "Sommerfest", starred: true },
      { commit: "a", label: "Liste", at: 1 },
    ];
    const { starred, others } = groupStates(states);
    expect(starred.map(stateName)).toEqual(["Sommerfest"]);
    expect(others.map(stateName)).toEqual(["Drucken", "Liste"]);
  });

  it("ruft die passenden Befehle auf", async () => {
    const picture = { title: "x" } as ProductPicture;
    await journeyApi.get("/p");
    await journeyApi.agents();
    await journeyApi.start({ project: "/p", name: "x", idea: "y", harness: "claude", language: "de", trust: false, hooks: true, helper: null });
    await journeyApi.confirm("/p", picture);
    await journeyApi.revise("/p", "anders");
    await journeyApi.wish("/p", "mehr");
    await journeyApi.pause("/p");
    await journeyApi.resume("/p");
    await journeyApi.retry("/p", "tipp");
    await journeyApi.helper("/p", "codex");
    await journeyApi.thrift("/p", "balanced");
    await journeyApi.remember("/p", { commit: "c", name: "x", starred: true });
    await journeyApi.states("/p");
    await journeyApi.statePicture("/p", "c");
    await journeyApi.skip("/p");
    await journeyApi.outlook("/p", "abc");
    await journeyApi.restore("/p", { commit: "abc", data: { kind: "keep" }, leave_out: false });
    await journeyApi.remove("/p");
    await journeyApi.openPage("/p");
    expect(invoke.mock.calls.map((c) => c[0])).toEqual(
      ["get", "agents", "start", "confirm", "revise", "wish", "pause", "resume", "retry", "helper", "thrift", "remember", "states", "state_picture", "skip", "outlook", "restore", "remove", "open_page"].map(
        (c) => `journey_${c}`,
      ),
    );
    expect(invoke).toHaveBeenCalledWith("journey_retry", { project: "/p", hint: "tipp", ways: {}, by: null });
    expect(invoke).toHaveBeenCalledWith("journey_confirm", { project: "/p", picture, limit: null, tonight: null });
  });
});

describe("Vorschläge für einen Schritt, der hakt", () => {
  const way = (title: string) => ({ title, order: title });
  const tasks = [
    { id: "T-1", title: "Fotos", reason: "", ways: [way("Ohne"), way("Kleiner")] },
    { id: "T-2", title: "Suche", reason: "", ways: [way("Einfach"), way("Gar nicht")] },
    { id: "T-3", title: "Export", reason: "" },
  ];

  it("nimmt den ersten, solange niemand wählt, und lässt den eigenen Tipp aus", () => {
    expect(chosenWays(tasks, {})).toEqual({ "T-1": 0, "T-2": 0 });
    expect(chosenWays(tasks, { "T-1": 1, "T-2": -1 })).toEqual({ "T-1": 1 });
    expect(chosenWays(tasks, { "T-1": 7, "T-2": -1 })).toEqual({});
  });
});

describe("Einspringen auf der Wartekarte", () => {
  const limit = { state: "waiting", reason: "limit", until: 9 } as const;
  const offers = (more: Partial<Parameters<typeof offersCover>[0]>) => offersCover({ status: limit, harness: "claude", ...more });

  it("schlägt nur vor, was die Pause wirklich beendet", () => {
    expect(offers({})).toBe(true);
    expect(offers({ helper: "claude" })).toBe(true);
    // Auch die Vertretung ist ausgeschöpft: Da hilft nur warten.
    expect(offers({ helper: "codex", away: { codex: { until: 9, reason: null } } })).toBe(false);
    // Fehlt ihr nur die Anmeldung, lässt sich das lösen.
    expect(offers({ helper: "codex", away: { codex: { until: 9, reason: "Not logged in" } } })).toBe(true);
    expect(offers({ status: { ...limit, reason: "network" } })).toBe(false);
    expect(offers({ status: { state: "working" } })).toBe(false);
  });
});

describe("Pause an der Nutzungsgrenze", () => {
  it("nennt den Tag, wenn es erst später weitergeht", () => {
    const now = new Date(2026, 11, 23, 20, 0);
    const text = (date: Date) =>
      waitingText({ state: "waiting", reason: "limit", until: date.getTime() / 1000 }, now);
    expect(text(new Date(2026, 11, 23, 23, 30))).toContain("Um 23:30");
    expect(text(new Date(2026, 11, 28, 12, 0))).toMatch(/Am 28\. Dez\.?, 12:00/);
  });

  it("sagt bei einem vorgemerkten Bau und außerhalb der Arbeitszeit, wann es losgeht", () => {
    const now = new Date(2026, 11, 23, 20, 0);
    const text = (reason: "tonight" | "hours", ...at: [number, number]) =>
      waitingText({ state: "waiting", reason, until: new Date(2026, 11, ...at).getTime() / 1000 }, now);
    expect(text("tonight", 23, 23)).toContain("Um 23:00");
    expect(text("tonight", 24, 2)).toMatch(/Am 24\. Dez\.?, 02:00/);
    expect(text("hours", 23, 22)).toContain("Um 22:00");
    expect(text("hours", 24, 22)).toMatch(/Am 24\. Dez\.?, 22:00/);
    expect(headline(view({ state: "waiting", until: 1, reason: "tonight" }))).toBe("Der Bau ist vorgemerkt");
    expect(headline(view({ state: "waiting", until: 1, reason: "hours" }))).toBe("Pause bis zur Arbeitszeit");
  });
});

describe("Änderungswunsch zum Bild", () => {
  const ask = (question: string) => ({ question, options: ["Ja", "Nein"], recommended: 0, answer: null });
  const questions = [ask("Nur für dich?"), ask("Mit Preisen?")];

  it("nimmt mit, was schon beantwortet ist, und nur das", () => {
    expect(withAnswers("Ohne Fotos ", questions, { 1: "Nein" })).toBe("Ohne Fotos\n\nMit Preisen? Nein");
    expect(withAnswers("Ohne Fotos", questions, {})).toBe("Ohne Fotos");
  });
});
