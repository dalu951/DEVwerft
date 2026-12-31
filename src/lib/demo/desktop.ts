// Ein erfundener Rechner für die Vorführung (ADR-0094). Er versteht dieselben
// Befehle wie mobile/src-tauri und antwortet über denselben Kanal. So laufen
// Oberfläche und Ablauf wie im Ernstfall, nur ohne Netz.
import type { ProductStep, RemoteJourney } from "#lib/afar.svelte";
import type { ChangeDetail, ChangedFile, ChangeList, Checks } from "#lib/changes";
import type { FeedEvent, PausedWork, SessionSummary, ToCompanion, Update } from "#lib/companion";
import type { Explanation } from "#lib/explain.svelte";
import { PHASES, type FlowEvent } from "#lib/flow";
import type { Answer, SessionEvent } from "#lib/harness";
import type { Entry, SessionStatus } from "#lib/history";
import type { ReviewHunk, ReviewLine } from "#lib/hunks";
import { i18n, t } from "#lib/i18n/index.svelte";
import type { LogKind, ProductPicture } from "#lib/journey";
import type { Ask, Page, Past } from "#lib/talk.svelte";
import type { TrialReport } from "#lib/trial";
import deBefore from "./de-before.png?inline";
import dePhone from "./de-phone.png?inline";
import deStart from "./de-start.png?inline";
import enBefore from "./en-before.png?inline";
import enPhone from "./en-phone.png?inline";
import enStart from "./en-start.png?inline";

type Request = Extract<SessionEvent, { kind: "approval" } | { kind: "question" }>;

/** Ein Schritt, den ein Agent in der Vorführung macht. */
type Beat = { text: string } | { tool: string; detail: string } | { ask: Request } | { done: string };

interface Chat {
  id: string;
  /** Nummer des laufenden oder letzten Auftrags, `null` für Früheres. */
  session: number | null;
  project: string;
  title: string;
  agent: string;
  status: SessionStatus;
  updated: number;
  entries: Entry[];
  waiting: { id: string; text: string }[];
  script: Beat[];
  /** Steht an einer Nutzungsgrenze (ADR-0103). */
  pause?: Pick<PausedWork, "until" | "at">;
}

interface Flow {
  session: number;
  project: string;
  task: string;
  running: boolean;
  /** Was schon geschah. Wer später dazukommt, sieht es trotzdem. */
  events: FlowEvent[];
  script: FlowEvent[];
}

const APP = "demo-app";
const SITE = "demo-site";
const HOUR = 3_600;
/** Zeiten sind Sekunden, wie im Kern. */
const now = () => Math.floor(Date.now() / 1000);
/** Zeit je Schritt. Man soll mitlesen können. */
export const BEAT = 1_600;
/** So viele Einträge kommen auf einmal. */
const PAGE = 12;
const PULL = "https://example.org/pull/12";

const waits = (entry: Entry) => entry.type === "request" && entry.answered === null;

export class DemoDesktop {
  #tell: (u: Update) => void = () => {};
  #timers = new Set<ReturnType<typeof setTimeout>>();
  #count = 10;
  #chats: Chat[] = [];
  #flows: Flow[] = [];
  #product: RemoteJourney;
  /** Was „Mein Produkt“ als Nächstes tut. */
  #plan: (() => void)[] = [];
  #planTimer: ReturnType<typeof setTimeout> | undefined;

  constructor() {
    this.#chats = this.#firstChats();
    this.#flows = [this.#newFlow(2, SITE, t("demo.flow.task"))];
    this.#product = this.#firstProduct();
  }

  /** Nimmt entgegen, was sonst an Tauri ginge. */
  async call(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
    switch (command) {
      case "companion_connect":
        this.#connect((args.updates as { onmessage: (u: Update) => void }).onmessage);
        return;
      case "companion_refresh":
        return this.#status();
      case "companion_projects":
        return this.#projects();
      case "companion_start":
        return this.#start(args as { projectId: string; kind: string; task: string; harness: string | null });
      case "companion_stop":
        return this.#stop(args.session as number);
      case "companion_answer":
        return this.#answer(args.session as number, args.request as string, args.answer as Answer);
      case "companion_ask":
        return this.#reply(args.id as number, args.ask as Ask);
      case "companion_disconnect":
        return this.#rest();
      default:
        throw new Error(t("demo.unknown"));
    }
  }

  #send(message: ToCompanion) {
    // Eine Kopie, sonst ändert die Oberfläche den Stand des Rechners.
    this.#tell({ kind: "message", message: structuredClone(message) });
  }

  #event(session: number, event: FeedEvent) {
    this.#send({ type: "event", session, event });
  }

  #connect(tell: (u: Update) => void) {
    this.#rest();
    this.#tell = tell;
    tell({ kind: "connected", desktop: t("demo.desktop") });
    this.#status();
    this.#projects();
    for (const flow of this.#flows) {
      for (const event of flow.events) this.#event(flow.session, { kind: "flow", event });
      this.#playFlow(flow);
    }
    for (const chat of this.#chats) this.#play(chat);
    this.#playPlan();
  }

  #rest() {
    for (const timer of this.#timers) clearTimeout(timer);
    this.#timers.clear();
    clearTimeout(this.#planTimer);
  }

  #later(action: () => void) {
    const timer = setTimeout(() => {
      this.#timers.delete(timer);
      action();
    }, BEAT);
    this.#timers.add(timer);
  }

  #status() {
    const sessions: SessionSummary[] = this.#chats
      .filter((c) => c.session !== null)
      .map((c) => ({
        id: c.session!,
        task: c.title,
        running: c.status === "running",
        flow: false,
        open: c.entries.flatMap((e) => (e.type === "request" && waits(e) && c.status === "running" ? [e.event] : [])),
        conversation: c.id,
      }));
    for (const f of this.#flows) sessions.push({ id: f.session, task: f.task, running: f.running, flow: true, open: [] });
    sessions.sort((a, b) => Number(b.running) - Number(a.running) || b.id - a.id);
    const paused = this.#chats.flatMap((c): PausedWork[] =>
      c.pause ? [{ id: c.id, session: c.session, task: c.title, project: this.#projectOf(c), agent: c.agent, ...c.pause }] : [],
    );
    this.#send({ type: "status", desktop: t("demo.desktop"), sessions, paused });
  }

  #projects() {
    const running = (project: string) =>
      this.#chats.filter((c) => c.project === project && c.status === "running").length +
      this.#flows.filter((f) => f.project === project && f.running).length;
    this.#send({
      type: "projects",
      remote_control: true,
      abilities: { history: true, "follow-up": true, product: true, decide: true, changes: true, explain: true },
      projects: [
        {
          id: APP,
          name: t("demo.app"),
          branch: "main",
          dirty: 0,
          running: running(APP) + Number(this.#product.running),
          product: true,
          product_waits: this.#product.journey.status.state === "needs-you",
        },
        { id: SITE, name: t("demo.site"), branch: "kontakt", dirty: FILES.length, running: running(SITE) },
      ],
    });
  }

  // Sitzungen

  #play(chat: Chat) {
    if (chat.status !== "running" || chat.entries.some(waits)) return;
    this.#later(() => {
      const beat = chat.script.shift();
      const session = chat.session;
      if (!beat || session === null || chat.status !== "running") return;
      chat.updated = now();
      if ("text" in beat) {
        chat.entries.push({ type: "text", text: beat.text });
        this.#event(session, { kind: "text", text: beat.text });
      } else if ("tool" in beat) {
        chat.entries.push({ type: "tool", name: beat.tool, detail: beat.detail, failed: false });
        this.#event(session, { kind: "tool", name: beat.tool, detail: beat.detail });
      } else if ("ask" in beat) {
        chat.entries.push({ type: "request", event: beat.ask, answered: null });
        this.#event(session, beat.ask);
      } else {
        this.#finish(chat, true, beat.done);
        return;
      }
      this.#play(chat);
    });
  }

  #finish(chat: Chat, success: boolean, summary: string) {
    const session = chat.session!;
    chat.status = success ? "done" : "interrupted";
    chat.script = [];
    for (const e of chat.entries) if (e.type === "request") e.answered ??= t("req.obsolete");
    chat.entries.push({ type: "result", success, summary, cost: null, tokens: null });
    this.#event(session, { kind: "finished", success, summary, session_id: null, cost_usd: null, tokens: null });
    // Nach dem Anhalten entscheidet der Mensch, ob Wartendes noch gilt.
    if (success && chat.waiting.length) this.#deliver(chat);
    this.#status();
    this.#projects();
  }

  /** Der Agent bekommt alles, was auf ihn wartet. */
  #deliver(chat: Chat) {
    for (const { text } of chat.waiting) chat.entries.push({ type: "task", text });
    chat.waiting = [];
    this.#work(chat, [
      { text: t("demo.follow.text") },
      { tool: "Edit", detail: "src/app.ts" },
      { tool: "Bash", detail: "npm test" },
      { done: t("demo.follow.done") },
    ]);
  }

  #projectOf(chat: Chat) {
    return t(chat.project === APP ? "demo.app" : "demo.site");
  }

  #work(chat: Chat, script: Beat[]) {
    delete chat.pause;
    chat.session = ++this.#count;
    chat.status = "running";
    chat.script = script;
    chat.updated = now();
    this.#play(chat);
  }

  #start({ projectId, kind, task, harness }: { projectId: string; kind: string; task: string; harness: string | null }) {
    let session: number;
    if (kind === "flow") {
      const flow = this.#newFlow(++this.#count, projectId, task, false);
      this.#flows.push(flow);
      this.#playFlow(flow);
      session = flow.session;
    } else {
      const chat = this.#chat(`start-${this.#count + 1}`, projectId, task, 0, [{ type: "task", text: task }]);
      if (harness && harness in AGENTS) chat.agent = AGENTS[harness];
      this.#chats.push(chat);
      this.#work(chat, [
        { text: t("demo.new.text") },
        { ask: this.#question(`${chat.id}-frage`) },
        { tool: "Edit", detail: "src/app.ts" },
        { tool: "Bash", detail: "npm test" },
        { done: t("demo.new.done") },
      ]);
      session = chat.session!;
    }
    this.#send({ type: "action-result", ok: true, session, message: t("demo.started") });
  }

  #stop(session: number) {
    const chat = this.#chats.find((c) => c.session === session && c.status === "running");
    const flow = this.#flows.find((f) => f.session === session && f.running);
    if (chat) this.#finish(chat, false, t("demo.stopped"));
    if (flow) this.#flowEvent(flow, this.#flowEnd(false, t("demo.stopped")));
    this.#send({ type: "action-result", ok: true, session, message: t("demo.stopped") });
  }

  #answer(session: number, request: string, answer: Answer) {
    const chat = this.#chats.find((c) => c.session === session);
    const entry = chat?.entries.find((e) => e.type === "request" && waits(e) && "request_id" in e.event && e.event.request_id === request);
    if (!chat || entry?.type !== "request") return;
    const summary =
      answer.kind === "choose"
        ? Object.values(answer.answers).join(", ")
        : answer.kind === "allow"
          ? t("demo.allowed")
          : answer.message || t("demo.denied");
    entry.answered = summary;
    this.#event(session, { kind: "answered", request_id: request, summary });
    // Was abgelehnt ist, geschieht nicht.
    if (answer.kind === "deny" && entry.event.kind === "approval") chat.script = [{ done: t("demo.denied.reply") }];
    this.#play(chat);
  }

  // Feature-Abläufe

  #newFlow(session: number, project: string, task: string, begun = true): Flow {
    const script: FlowEvent[] = PHASES.flatMap(({ id }): FlowEvent[] => [
      { kind: "phase", phase: id, state: "running", detail: "" },
      { kind: "activity", phase: id, tool: id === "verify" ? "Bash" : "Edit", detail: id === "verify" ? "npm test" : "src/members.ts" },
      { kind: "phase", phase: id, state: "done", detail: "" },
    ]);
    script.push(this.#flowEnd(true, t("demo.flow.done")));
    // Der Ablauf zum Ansehen steht schon bei der Umsetzung.
    return { session, project, task, running: true, events: begun ? script.splice(0, 11) : [], script };
  }

  #flowEnd(success: boolean, summary: string): FlowEvent {
    return { kind: "finished", success, summary, branch: null, commit: null, pr_url: success ? PULL : null };
  }

  #playFlow(flow: Flow) {
    if (!flow.running) return;
    this.#later(() => {
      const event = flow.script.shift();
      if (!event || !flow.running) return;
      this.#flowEvent(flow, event);
      this.#playFlow(flow);
    });
  }

  #flowEvent(flow: Flow, event: FlowEvent) {
    flow.events.push(event);
    this.#event(flow.session, { kind: "flow", event });
    if (event.kind !== "finished") return;
    flow.running = false;
    this.#status();
    this.#projects();
  }

  // Anfragen mit eigener Antwort (ADR-0078)

  #reply(id: number, ask: Ask) {
    let data: unknown = null;
    let error: string | null = null;
    try {
      data = this.#data(ask);
    } catch (err) {
      error = (err as Error).message;
    }
    this.#send({ type: "reply", id, data, error });
  }

  #data(ask: Ask): unknown {
    switch (ask.what) {
      case "history":
        return this.#chats
          .filter((c) => c.project === ask.project)
          .sort((a, b) => b.updated - a.updated)
          .map((c): Past => ({
            id: c.id,
            title: c.title,
            agent: c.agent,
            status: c.status,
            updated_at: c.updated,
            turns: c.entries.filter((e) => e.type === "task").length,
          }));
      case "conversation":
        return this.#page(this.#find(ask.id), ask.from, ask.before);
      case "follow-up": {
        const chat = this.#find(ask.conversation);
        chat.waiting.push({ id: `m${++this.#count}`, text: ask.text });
        if (chat.status !== "running") this.#deliver(chat);
        return this.#status();
      }
      case "withdraw": {
        const chat = this.#find(ask.conversation);
        chat.waiting = chat.waiting.filter((m) => m.id !== ask.message);
        return;
      }
      case "send-waiting": {
        const chat = this.#find(ask.conversation);
        if (chat.status !== "running" && chat.waiting.length) this.#deliver(chat);
        return this.#status();
      }
      case "resume": {
        const chat = this.#find(ask.id);
        if (!chat.pause) throw new Error(t("demo.unknown"));
        chat.entries.push({ type: "task", text: ask.text });
        this.#work(chat, [
          { text: t("demo.menu.again") },
          { tool: "Edit", detail: "src/menu.css" },
          { tool: "Bash", detail: "npm test" },
          { done: t("demo.menu.done") },
        ]);
        return this.#status();
      }
      case "product":
        return this.#product;
      case "product-step":
        this.#step(ask.step);
        this.#projects();
        return this.#product;
      case "product-picture": {
        const data = picture(ask.name);
        return { data, total: Math.floor((data.length * 3) / 4), mark: ask.name };
      }
      case "changes":
        return (ask.project === SITE ? { files: FILES, total: FILES.length } : { files: [], total: 0 }) satisfies ChangeList;
      case "change": {
        const file = FILES.find((f) => f.key === ask.key);
        if (!file) throw new Error(t("demo.unknown"));
        return { file, hunks: HUNKS[file.key] ?? [], cut: false } satisfies ChangeDetail;
      }
      case "checks":
        return checks(ask.project);
      case "explain-request":
        return this.#explain("new", ["small", "full"]);
      case "explain-picture":
        return this.#explain("product", ["onlyMe", "family"]);
    }
  }

  #explain<K extends "small" | "full" | "onlyMe" | "family">(place: "new" | "product", options: K[]): Explanation {
    return {
      about: t(`demo.explain.${place}`),
      options: options.map((key) => ({
        meaning: t(`demo.explain.${key}`),
        good: t(`demo.explain.${key}Good`),
        mind: t(`demo.explain.${key}Mind`),
      })),
      advice: t(`demo.explain.${place}Advice`),
    };
  }

  #find(id: string): Chat {
    const chat = this.#chats.find((c) => c.id === id);
    if (!chat) throw new Error(t("demo.unknown"));
    return chat;
  }

  #page(c: Chat, from?: number, before?: number): Page {
    const end = before ?? c.entries.length;
    const first = from ?? Math.max(0, end - PAGE);
    return {
      id: c.id,
      title: c.title,
      project: this.#projectOf(c),
      agent: c.agent,
      status: c.status,
      session: c.status === "running" ? c.session : null,
      can_follow: true,
      waiting: c.waiting,
      first,
      total: c.entries.length,
      entries: c.entries.slice(first, end),
      shifting: false,
    };
  }

  // „Mein Produkt“

  #step(step: ProductStep) {
    const p = this.#product;
    const j = p.journey;
    switch (step.do) {
      case "confirm": {
        const shown = j.picture!;
        const kept = shown.features.filter((_, i) => step.keep.includes(i));
        const dropped = shown.features.filter((_, i) => !step.keep.includes(i)).map((f) => f.title);
        j.picture = {
          ...shown,
          features: kept,
          later: [...shown.later, ...dropped],
          questions: shown.questions.map((q, i) => ({ ...q, answer: q.options[step.answers[i] ?? q.recommended] })),
        };
        this.#log("confirmed");
        j.stage = "plan";
        this.#run([
          () => {
            p.steps = kept.map((f, i) => ({ id: `s${i}`, title: f.title, status: "open" }));
            this.#log("planned", String(kept.length));
            j.stage = "build";
          },
          ...kept.flatMap((_, i) => this.#build(i, i === 1)),
          ...this.#check(),
        ]);
        return;
      }
      case "revise":
        j.picture = { ...j.picture!, features: [...j.picture!.features, { title: step.text, detail: "" }] };
        p.seen = `bild-${++this.#count}`;
        return;
      case "wish":
        j.wishes = [...j.wishes, step.text];
        // Baut er gerade, kommt der Wunsch danach dran.
        if (j.status.state === "idle") this.#run(this.#grant());
        return;
      case "retry":
        this.#log("task-retry", this.#stuck()?.title);
        return this.#run(this.#plan);
      case "skip": {
        const task = this.#stuck();
        if (task) task.status = "done";
        this.#log("task-skipped", task?.title);
        // Die Schritte zum Fertigbauen dieser Aufgabe entfallen.
        return this.#run(this.#plan.slice(1));
      }
      case "pause":
        clearTimeout(this.#planTimer);
        p.running = false;
        j.status = { state: "paused" };
        return this.#log("paused");
      case "continue":
        return this.#run(this.#plan);
    }
  }

  #stuck() {
    return this.#product.steps.find((s) => s.status === "blocked");
  }

  #run(plan: (() => void)[]) {
    this.#plan = plan;
    this.#product.running = true;
    this.#product.journey.status = { state: "working" };
    this.#playPlan();
  }

  #playPlan() {
    clearTimeout(this.#planTimer);
    if (!this.#product.running) return;
    this.#planTimer = setTimeout(() => {
      this.#plan.shift()?.();
      this.#projects();
      this.#playPlan();
    }, BEAT);
  }

  /** Baut eine Aufgabe. Eine davon braucht einen Tipp, damit man auch das sieht. */
  #build(at: number, stuck: boolean): (() => void)[] {
    const p = this.#product;
    const task = () => p.steps[at];
    const begin = () => {
      task().status = "in_progress";
      p.live = { task: { id: task().id, title: task().title }, phase: "implement", tool: "", detail: "" };
    };
    const halt = () => {
      task().status = "blocked";
      p.running = false;
      p.journey.status = {
        state: "needs-you",
        need: "stuck",
        tasks: [{ id: task().id, title: task().title, reason: t("demo.product.stuck"), ways: [t("demo.product.way1"), t("demo.product.way2")].map((title) => ({ title, order: title })) }],
      };
      this.#log("task-stuck", task().title);
    };
    const end = () => {
      task().status = "done";
      p.live = { task: null, phase: null, tool: "", detail: "" };
      this.#log("task-done", task().title);
    };
    return stuck ? [begin, halt, end] : [begin, end];
  }

  #check(): (() => void)[] {
    const p = this.#product;
    return [
      () => {
        p.journey.stage = "check";
        p.live = { task: null, phase: null, tool: "browser", detail: "" };
      },
      () => {
        p.journey.stage = "live";
        p.journey.released = true;
        p.journey.trial = trial(p.journey.picture!);
        p.live = { task: null, phase: null, tool: "", detail: "" };
        this.#log("finished");
        if (p.journey.wishes.length) return this.#run(this.#grant());
        p.running = false;
        p.journey.status = { state: "idle" };
      },
    ];
  }

  /** Macht aus den Wünschen Aufgaben und baut sie. */
  #grant(): (() => void)[] {
    const p = this.#product;
    const first = p.steps.length;
    const wishes = p.journey.wishes;
    p.steps = [...p.steps, ...wishes.map((title, i) => ({ id: `s${first + i}`, title, status: "open" as const }))];
    p.journey.wishes = [];
    p.journey.stage = "build";
    this.#log("wish-planned", String(wishes.length));
    return [...wishes.flatMap((_, i) => this.#build(first + i, false)), ...this.#check()];
  }

  #log(kind: LogKind, detail = "") {
    const { journey } = this.#product;
    journey.log = [{ at: now(), kind, detail }, ...journey.log];
  }

  // Der Stand am Anfang

  #chat(id: string, project: string, title: string, age: number, entries: Entry[], session: number | null = null): Chat {
    const updated = now() - age;
    return { id, session, project, title, agent: "Claude Code", status: "done", updated, entries, waiting: [], script: [] };
  }

  #question(id: string): Request {
    const option = (key: "small" | "full") => ({ label: t(`demo.new.${key}`), description: t(`demo.new.${key}Hint`) });
    return {
      kind: "question",
      request_id: id,
      questions: [
        { question: t("demo.new.question"), header: t("demo.new.header"), options: [option("small"), option("full")], multiSelect: false },
      ],
    };
  }

  #firstChats(): Chat[] {
    const task = (text: string): Entry => ({ type: "task", text });
    const text = (said: string): Entry => ({ type: "text", text: said });
    const tool = (name: string, detail: string): Entry => ({ type: "tool", name, detail, failed: false });
    const done = (summary: string): Entry => ({ type: "result", success: true, summary, cost: null, tokens: null });

    const form = this.#chat("form", SITE, t("demo.form.task"), 60, [
      task(t("demo.form.task")),
      text(t("demo.form.look")),
      tool("Read", "src/contact.ts"),
      tool("Edit", "src/contact.ts"),
      text(t("demo.form.found")),
      {
        type: "request",
        event: { kind: "approval", request_id: "form-tests", tool: "Bash", detail: "npm test", reason: t("demo.form.reason") },
        answered: null,
      },
    ], 3);
    form.status = "running";
    form.script = [{ tool: "Bash", detail: "npm test" }, { done: t("demo.form.done") }];

    const search = this.#chat("search", APP, t("demo.search.task"), 3 * HOUR, [
      task(t("demo.search.task")),
      text(t("demo.search.measure")),
      tool("Bash", "npm run bench"),
      tool("Read", "src/search.ts"),
      text(t("demo.search.cause")),
      tool("Edit", "src/search.ts"),
      tool("Bash", "npm test"),
      done(t("demo.search.done")),
      task(t("demo.search.more")),
      text(t("demo.search.index")),
      tool("Edit", "src/search.ts"),
      tool("Write", "src/search.test.ts"),
      tool("Bash", "npm test"),
      done(t("demo.search.moreDone")),
      task(t("demo.search.accents")),
      text(t("demo.search.accentsText")),
      tool("Edit", "src/search.ts"),
      tool("Bash", "npm test"),
      done(t("demo.search.accentsDone")),
    ], 1);

    const colors = this.#chat("colors", SITE, t("demo.colors.task"), 26 * HOUR, [
      task(t("demo.colors.task")),
      text(t("demo.colors.text")),
      tool("Edit", "src/theme.css"),
      done(t("demo.colors.done")),
    ]);
    colors.agent = "Codex";

    const menu = this.#chat("menu", SITE, t("demo.menu.task"), HOUR / 2, [
      task(t("demo.menu.task")),
      text(t("demo.menu.text")),
      tool("Edit", "src/menu.ts"),
      { type: "result", success: false, summary: t("demo.menu.limit"), cost: null, tokens: null },
    ], 4);
    menu.status = "failed";
    const until = now() + 2 * HOUR;
    menu.pause = { until, at: until + 60 };
    return [form, search, colors, menu];
  }

  #firstProduct(): RemoteJourney {
    const feature = (key: "add" | "find" | "list") => ({ title: t(`demo.product.${key}`), detail: t(`demo.product.${key}Detail`) });
    return {
      journey: {
        name: t("demo.app"),
        stage: "confirm",
        status: { state: "needs-you", need: "confirm" },
        picture: {
          title: t("demo.app"),
          summary: t("demo.product.summary"),
          audience: t("demo.product.audience"),
          features: [feature("add"), feature("find"), feature("list")],
          later: [t("demo.product.later")],
          technology: t("demo.product.technology"),
          questions: [
            {
              question: t("demo.product.question"),
              options: [t("demo.product.onlyMe"), t("demo.product.family")],
              recommended: 0,
              answer: null,
            },
          ],
        },
        wishes: [],
        inbox: [],
        released: false,
        trial: null,
        log: [
          { at: now() - HOUR, kind: "picture-ready", detail: t("demo.app") },
          { at: now() - 2 * HOUR, kind: "started", detail: "" },
        ],
      },
      running: false,
      live: { task: null, phase: null, tool: "", detail: "" },
      steps: [],
      seen: "bild-1",
    };
  }
}

const AGENTS: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex",
  gemini: "Gemini CLI",
  antigravity: "Antigravity CLI",
  opencode: "OpenCode",
  qwen: "Qwen Code",
  kimi: "Kimi Code",
};

/** Bild ohne den Vorspann `data:image/png;base64,`. */
function picture(name: string): string {
  const german = i18n.locale === "de";
  const all: Record<string, string> = {
    "start.png": german ? deStart : enStart,
    "start-handy.png": german ? dePhone : enPhone,
    "vorher.png": german ? deBefore : enBefore,
  };
  const src = all[name];
  if (!src) throw new Error(t("demo.unknown"));
  return src.slice(src.indexOf(",") + 1);
}

/** Der Probelauf: Die erste Funktion mit Bildern, die anderen ohne. */
function trial(shown: ProductPicture): TrialReport {
  const recipe = t("demo.product.recipe");
  return {
    at: now(),
    commit: "",
    unseen: null,
    faults: [],
    pictures: ["start.png", "start-handy.png"],
    features: shown.features.map(({ title }, i) => ({
      feature: title,
      route: {
        feature: title,
        steps: [
          { do: "type", on: t("demo.product.field"), text: recipe },
          { do: "click", on: t("demo.product.save") },
          { do: "expect", text: recipe },
        ],
      },
      failure: null,
      skip: null,
      before: i === 0 ? "vorher.png" : null,
      after: i === 0 ? "start.png" : null,
      kept: true,
    })),
  };
}

const file = (path: string, change: ChangedFile["change"], added: number, removed: number, rest: Partial<ChangedFile> = {}): ChangedFile => ({
  key: path,
  path,
  change,
  added,
  removed,
  accepted: false,
  binary: false,
  withheld: false,
  ...rest,
});

const FILES: ChangedFile[] = [
  file("src/contact.ts", "modified", 2, 1),
  file("src/contact.test.ts", "added", 5, 0),
  file("public/logo.png", "modified", 0, 0, { binary: true, accepted: true }),
  file(".env", "modified", 1, 1, { withheld: true }),
];

/** Baut eine Stelle aus Zeilen, die mit `+`, `-` oder Leerzeichen beginnen. */
function hunk(id: string, start: number, text: string[]): ReviewHunk {
  let [before, after] = [start, start];
  const lines = text.map((line): ReviewLine => {
    const kind = line[0] === "+" ? "added" : line[0] === "-" ? "removed" : "context";
    return {
      kind,
      old_line: kind === "added" ? null : before++,
      new_line: kind === "removed" ? null : after++,
      text: line.slice(1),
    };
  });
  const count = (kind: ReviewLine["kind"]) => lines.filter((l) => l.kind === kind).length;
  return { id, section: "", old_start: start, new_start: start, added: count("added"), removed: count("removed"), lines };
}

const HUNKS: Record<string, ReviewHunk[]> = {
  "src/contact.ts": [
    hunk("contact", 12, [
      " const form = new FormData();",
      ' form.set("name", name);',
      '-form.set("", email);',
      '+form.set("email", email.trim());',
      '+form.set("message", message);',
      ' await fetch("/api/contact", { method: "POST", body: form });',
    ]),
  ],
  "src/contact.test.ts": [
    hunk("contact-test", 1, [
      '+import { send } from "./contact";',
      "+",
      '+test("sends the email address", async () => {',
      '+  expect((await send("anna@example.org")).email).toBe("anna@example.org");',
      "+});",
    ]),
  ],
};

function checks(project: string): Checks {
  const calm: Checks = {
    branch: "main",
    ci: { state: "success", total: 4, failed: 0, pending: 0, url: null },
    failures: [],
    hold: null,
    fixing: false,
    pulls: [],
    total: 0,
    problem: null,
  };
  if (project !== SITE) return calm;
  const pull = { author: t("demo.author"), base: "main" };
  return {
    ...calm,
    branch: "kontakt",
    ci: { state: "failure", total: 4, failed: 1, pending: 0, url: null },
    failures: [{ name: "test", excerpt: t("demo.log") }],
    pulls: [
      { ...pull, number: 11, title: t("demo.pull.colors"), head: "logo", draft: false, ci: "success" },
      { ...pull, number: 10, title: t("demo.pull.events"), head: "termine", draft: true, ci: "pending" },
    ],
    total: 2,
  };
}
