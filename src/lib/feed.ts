import { t } from "#lib/i18n/index.svelte";
import type { OnlineBrief, PausedWork, ProjectBrief, SessionSummary } from "#lib/companion";
import { applyEvent, emptyView, PHASES, type FlowView } from "#lib/flow";
import { toolLabel, type SessionEvent } from "#lib/harness";
import { clock, outlook } from "#lib/resume.svelte";

// Was das Handy von einem Auftrag zeigt, und wie es nach einer Pause wieder mit
// dem Rechner übereinstimmt (ADR-0101). Dazu, was ruht und was auf den Menschen
// wartet (ADR-0103).

export type Request = Extract<SessionEvent, { kind: "approval" } | { kind: "question" }>;

export type Line =
  | { type: "text"; text: string }
  | { type: "tool"; label: string; detail: string; failed: boolean }
  | { type: "notice"; text: string }
  | { type: "request"; event: Request; answered: string | null }
  | { type: "result"; success: boolean; summary: string; url?: string | null };

/** Feature-Ablauf: sieben Schritte und das Ergebnis (ADR-0012). */
export interface FlowState {
  view: FlowView;
  activity: string | null;
}

/**
 * Schließt Rückfragen, die der Rechner nicht mehr offen hat: Jemand hat sie dort
 * beantwortet oder der Auftrag ist zu Ende, während das Handy weg war.
 */
export function settleRequests(feeds: Record<number, Line[]>, sessions: SessionSummary[]): void {
  for (const [id, lines] of Object.entries(feeds)) {
    const session = sessions.find((s) => s.id === Number(id));
    const open = new Set((session?.open ?? []).map((e) => ("request_id" in e ? e.request_id : null)));
    for (const line of lines) {
      if (line.type === "request" && line.answered === null && !open.has(line.event.request_id)) {
        line.answered = t("req.obsolete");
      }
    }
  }
}

const runningPhase = (view: FlowView) => PHASES.find((p) => view[p.id].state === "running")?.id;

/**
 * Bringt die Schritte eines Ablaufs auf den Stand des Rechners. `null`, wenn er
 * keinen mitschickt, etwa weil er älter ist.
 */
export function caughtUp(flow: FlowState | undefined, session: SessionSummary): FlowState | null {
  if (!session.progress?.length) return null;
  const view = emptyView();
  for (const event of session.progress) applyEvent(view, event, toolLabel);
  const now = runningPhase(view);
  // Was der Agent gerade tut, steht nicht im Stand und gilt nur im selben Schritt.
  const same = flow && now && runningPhase(flow.view) === now;
  const activity = !session.running || !now ? null : same ? flow.activity : view[now].detail || null;
  return { view, activity };
}

/** Das Ergebnis eines Ablaufs, der ohne das Handy fertig wurde. */
export function missedResult(lines: Line[], session: SessionSummary): Line | null {
  if (lines.some((l) => l.type === "result")) return null;
  const end = session.progress?.find((e) => e.kind === "finished");
  return end?.kind === "finished" ? { type: "result", success: end.success, summary: end.summary, url: end.pr_url } : null;
}

/** Die Pause dieser Sitzung oder dieses Ablaufs, solange nichts läuft. */
export function pauseOf(paused: PausedWork[], session: SessionSummary): PausedWork | null {
  if (session.running) return null;
  return paused.find((p) => p.session === session.id || p.id === session.conversation) ?? null;
}

/** Was über eine Pause dasteht: wann es weitergeht und was das heißt. */
export function pauseText(pause: PausedWork, canResume = true, now = Date.now() / 1000): { title: string; hint: string } {
  const when = outlook(pause, now);
  const free =
    when === "at"
      ? t("resume.freeAt", { agent: pause.agent, time: moment(pause.until!, now) })
      : t(when === "now" ? "resume.freeNow" : "resume.freeUnknown", { agent: pause.agent });
  if (pause.at === null) return { title: t("resume.limit"), hint: free };
  const { time, today } = clock(pause.at, new Date(now * 1000));
  const title = pause.at <= now ? t("mobile.resumesSoon") : t(today ? "resume.planned" : "resume.plannedDay", { time });
  // Wer zu früh weitermacht, verliert die Vormerkung. Ohne Freigabe geht das von hier nicht.
  return { title, hint: canResume && when === "at" ? `${free} ${t("mobile.resumeEarly")}` : free };
}

const moment = (seconds: number, now: number) => clock(seconds, new Date(now * 1000)).time;

/** Wann „Mein Produkt“ von selbst weitergeht. */
export function productPauseText(project: ProjectBrief, now = Date.now() / 1000): string | null {
  const at = project.product_resumes;
  if (at == null) return null;
  const { time, today } = clock(at, new Date(now * 1000));
  if (at <= now) return t("mobile.productResumesSoon", { name: project.name });
  return t(today ? "mobile.productResumes" : "mobile.productResumesDay", { name: project.name, time });
}

export type Headline = { id: string; about: "product" | "online" | "pins"; name: string };

const DUE: [Headline["about"], (p: ProjectBrief) => number][] = [
  ["product", (p) => Number(p.product_waits ?? false)],
  ["online", (p) => Number(p.online?.state === "bad")],
  ["pins", (p) => p.pins?.waits ?? 0],
];

/** Alles, was in den Projekten gerade auf den Menschen wartet. */
export function dueNow(projects: ProjectBrief[]): Headline[] {
  return DUE.flatMap(([about, due]) => projects.filter((p) => due(p) > 0).map((p) => ({ id: p.id, about, name: p.name })));
}

/**
 * Was davon seit dem letzten Stand dazukam. Ohne früheren Stand ist nichts neu,
 * sonst meldete sich jedes Verbinden.
 */
export function headlines(before: ProjectBrief[] | null, after: ProjectBrief[]): Headline[] {
  if (!before) return [];
  const old = new Map(before.map((p) => [p.id, p]));
  return DUE.flatMap(([about, due]) =>
    after
      .filter((p) => {
        const known = old.get(p.id);
        return due(p) > (known ? due(known) : 0);
      })
      .map((p) => ({ id: p.id, about, name: p.name })),
  );
}

export function headlineText({ about, name }: Headline): string {
  return t(about === "product" ? "mobile.productWaits" : about === "online" ? "mobile.onlineBad" : "mobile.pinsWait", { name });
}

/** Läuft alles, was im Netz steht? `null`, wenn es dazu nichts Gutes zu sagen gibt. */
export function allOnline(projects: ProjectBrief[]): { count: number; checked: number } | null {
  const watched = projects.flatMap((p) => (p.online ? [p.online] : []));
  const checked = watched.flatMap((o) => (o.state === "good" && o.checked_at !== null ? [o.checked_at] : []));
  if (!watched.length || checked.length < watched.length) return null;
  // Der älteste Blick zählt, sonst verspräche der Satz zu viel.
  return { count: checked.length, checked: Math.min(...checked) };
}

/** Der Zustand eines veröffentlichten Produkts in wenigen Worten. */
export function onlineText(online: OnlineBrief): string {
  switch (online.state) {
    case "good":
      return t("mobile.online.good");
    case "bad":
      return t("mobile.online.bad");
    case "soon":
      return t("mobile.online.soon");
    default:
      return t("mobile.online.unsure");
  }
}
