import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("#lib/tauri", () => ({ invoke }));

import { i18n } from "#lib/i18n/index.svelte";
import {
  addDays,
  agentLine,
  daysBetween,
  fmt,
  fmtShort,
  healthLabel,
  iso,
  kw,
  levelLabel,
  monday,
  parse,
  placementLabel,
  range,
  relative,
  roadmap,
  roadmapEdit,
  statusLabel,
  weekday,
  type Change,
  type PlanRequest,
  type Stage,
} from "#lib/roadmap";

beforeEach(() => {
  i18n.set("de");
  invoke.mockReset().mockResolvedValue(null);
});

describe("roadmap-Datumshilfen", () => {
  it("wandelt Daten in UTC hin und zurück", () => {
    const d = parse("2026-03-05");
    expect(d.toISOString()).toBe("2026-03-05T00:00:00.000Z");
    expect(iso(d)).toBe("2026-03-05");
    expect(iso(addDays(d, 27))).toBe("2026-04-01");
    expect(iso(addDays(d, -5))).toBe("2026-02-28");
  });

  it("formatiert Daten und Wochentage auf Deutsch und Englisch", () => {
    expect(fmt("2026-03-05")).toBe("05.03.2026");
    expect(fmtShort("2026-03-05")).toBe("05.03.");
    expect(weekday("2026-03-01")).toBe("So");
    expect(weekday("2026-03-02")).toBe("Mo");
    expect(weekday("2026-03-05")).toBe("Do");

    i18n.set("en");
    expect(fmt("2026-03-05")).toContain("2026");
    expect(fmt("2026-03-05")).toContain("Mar");
    expect(fmtShort("2026-03-05")).toContain("Mar");
    expect(fmtShort("2026-03-05")).not.toContain("2026");
    expect(weekday("2026-03-01")).toBe("Sun");
    expect(weekday("2026-03-02")).toBe("Mon");
  });

  it("berechnet Wochenanfang, Kalenderwoche und Tagesabstände", () => {
    expect(iso(monday(parse("2026-03-02")))).toBe("2026-03-02");
    expect(iso(monday(parse("2026-03-05")))).toBe("2026-03-02");
    expect(iso(monday(parse("2026-03-01")))).toBe("2026-02-23");

    expect(kw(parse("2026-01-01"))).toBe(1);
    expect(kw(parse("2025-12-29"))).toBe(1);
    expect(kw(parse("2026-12-31"))).toBe(53);

    expect(daysBetween("2026-03-05", "2026-03-05")).toBe(0);
    expect(daysBetween("2026-03-05", "2026-03-10")).toBe(5);
    expect(daysBetween("2026-03-10", "2026-03-05")).toBe(-5);
  });

  it("bildet relative Datumsangaben und Zeiträume", () => {
    expect(relative("2026-03-05", "2026-03-05")).toBe("heute");
    expect(relative("2026-03-06", "2026-03-05")).toBe("morgen");
    expect(relative("2026-03-04", "2026-03-05")).toBe("gestern");
    expect(relative("2026-03-07", "2026-03-05")).toBe("in 2 Tagen");
    expect(relative("2026-03-03", "2026-03-05")).toBe("vor 2 Tagen");

    expect(range("2026-03-02", "2026-03-06")).toBe("Mo 02.03. bis Fr 06.03.2026");
    expect(range("2026-12-30", "2027-01-02")).toBe("Mi 30.12.2026 bis Sa 02.01.2027");

    i18n.set("en");
    expect(relative("2026-03-05", "2026-03-05")).toBe("today");
    expect(relative("2026-03-06", "2026-03-05")).toBe("tomorrow");
    expect(relative("2026-03-04", "2026-03-05")).toBe("yesterday");
    expect(relative("2026-03-07", "2026-03-05")).toBe("in 2 days");
    expect(relative("2026-03-03", "2026-03-05")).toBe("2 days ago");
  });
});

describe("roadmap-Beschriftungen und Agentenzeilen", () => {
  it("liefert übersetzte Bezeichnungen für Status, Risiken, Gesundheit und Einordnung", () => {
    expect(statusLabel.open).toBeTruthy();
    expect(statusLabel.open).not.toBe("status.open");
    expect(levelLabel.high).toBeTruthy();
    expect(levelLabel.high).not.toBe("level.high");
    expect(healthLabel.on_track).toBeTruthy();
    expect(healthLabel.on_track).not.toBe("rhealth.on_track");

    const stages: Stage[] = [{ id: 1, short: "MVP", label: "Erste Version", detail: "Kern" }];
    expect(placementLabel({ kind: "stage", stage: 1 }, stages)).toBe("MVP");
    expect(placementLabel({ kind: "stage", stage: 99 }, stages)).toBe("Stufe 99");
    expect(placementLabel({ kind: "ongoing" }, stages)).toBe("laufend");
    expect(placementLabel({ kind: "later" }, stages)).toBe("später");
    expect(placementLabel({ kind: "clarify" }, stages)).toBe("Klärung");
    expect(placementLabel({ kind: "out_of_scope" }, stages)).toBe("nicht geplant");

    i18n.set("en");
    expect(placementLabel({ kind: "stage", stage: 99 }, stages)).toBe("Stage 99");
    expect(placementLabel({ kind: "ongoing" }, stages)).toBe("ongoing");
    expect(placementLabel({ kind: "out_of_scope" }, stages)).toBe("not planned");
  });

  it("fasst Agenten-Ereignisse zu kurzen Statuszeilen zusammen", () => {
    expect(agentLine({ kind: "tool", name: "Read", detail: "roadmap.json" })).toBe("Read roadmap.json");
    expect(agentLine({ kind: "tool", name: "Read" })).toBe("Read");
    expect(agentLine({ kind: "tool" })).toBe("Arbeitet");
    expect(agentLine({ kind: "text", text: "Erste Zeile\nZweite Zeile" })).toBe("Erste Zeile");
    expect(agentLine({ kind: "text", text: "x".repeat(200) })).toHaveLength(140);
    expect(agentLine({ kind: "text" })).toBe("");
    expect(agentLine({ kind: "notice", message: "Kurzer Hinweis" })).toBe("Kurzer Hinweis");
    expect(agentLine({ kind: "notice" })).toBe("");
    expect(agentLine({ kind: "other" })).toBe("");
  });
});

describe("roadmap- und roadmapEdit-Aufrufe", () => {
  const request: PlanRequest = {
    title: "Plan",
    goals: [{ label: "Start", detail: "Loslegen", primary: true }],
    start: "2026-03-01",
    deadline: null,
    capacity: { hours_per_week: 20, days_per_week: 4, buffer: 0.2 },
    pauses: [],
    context: "Kontext",
  };

  it("leitet alle roadmap-Befehle korrekt an invoke weiter", async () => {
    await roadmap.refresh("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_refresh", { repo: "/r", openPrs: null });

    await roadmap.planningBrief(request);
    expect(invoke).toHaveBeenLastCalledWith("roadmap_planning_brief", { request });

    await roadmap.maintenanceBrief("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_maintenance_brief", { repo: "/r" });

    await roadmap.hasDraft("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_has_draft", { repo: "/r" });

    await roadmap.loadDraft("/r", request);
    expect(invoke).toHaveBeenLastCalledWith("roadmap_load_draft", { repo: "/r", request });

    await roadmap.acceptDraft("/r", null);
    expect(invoke).toHaveBeenLastCalledWith("roadmap_accept_draft", { repo: "/r", request: null });

    await roadmap.discardDraft("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_discard_draft", { repo: "/r" });

    await roadmap.answerDecision("/r", 2, "Ja");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_answer_decision", { repo: "/r", index: 2, answer: "Ja" });

    await roadmap.nextTasks("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_next_tasks", { repo: "/r", limit: 3 });

    await roadmap.nextTasks("/r", 5);
    expect(invoke).toHaveBeenLastCalledWith("roadmap_next_tasks", { repo: "/r", limit: 5 });

    await roadmap.importTemplate("/r", "plan.html");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_import", { repo: "/r", file: "plan.html" });

    await roadmap.exportTemplate("/r", "out.json", "json");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_export", { repo: "/r", file: "out.json", format: "json" });
  });

  it("leitet alle roadmapEdit-Befehle korrekt an invoke weiter", async () => {
    const changes: Change[] = [{ op: "remove_task", id: "T-1" }];
    await roadmapEdit.edit("/r", changes);
    expect(invoke).toHaveBeenLastCalledWith("roadmap_edit", { repo: "/r", changes });

    await roadmapEdit.applyAgentChanges("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_apply_agent_changes", { repo: "/r" });

    await roadmapEdit.undo("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_undo", { repo: "/r" });

    await roadmapEdit.undoSteps("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_undo_steps", { repo: "/r" });

    await roadmapEdit.nextTaskId("/r");
    expect(invoke).toHaveBeenLastCalledWith("roadmap_next_task_id", { repo: "/r" });
  });
});
