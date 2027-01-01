import { beforeEach, describe, expect, it } from "vitest";
import { pendingTask } from "#lib/pendingTask.svelte";

describe("pendingTask", () => {
  beforeEach(() => {
    pendingTask.current = null;
  });

  it("startet leer und liefert ohne Aufgabe null", () => {
    expect(pendingTask.current).toBeNull();
    expect(pendingTask.take("/repo-a")).toBeNull();
  });

  it("übernimmt eine vorbereitete Aufgabe genau einmal für dasselbe Repo", () => {
    pendingTask.set("/repo-a", "Merge-Konflikt in src/main.rs lösen");

    expect(pendingTask.current).toEqual({
      repo: "/repo-a",
      prompt: "Merge-Konflikt in src/main.rs lösen",
    });
    expect(pendingTask.take("/repo-a")).toBe("Merge-Konflikt in src/main.rs lösen");
    expect(pendingTask.current).toBeNull();
    expect(pendingTask.take("/repo-a")).toBeNull();
  });

  it("liefert auch einen leeren Prompt unverändert zurück und leert den Speicher", () => {
    pendingTask.set("/repo-a", "");

    expect(pendingTask.take("/repo-a")).toBe("");
    expect(pendingTask.current).toBeNull();
  });

  it("gibt die Aufgabe für ein anderes Repo nicht heraus und behält sie", () => {
    pendingTask.set("/repo-a", "Konflikt beheben");

    expect(pendingTask.take("/repo-b")).toBeNull();
    expect(pendingTask.current).toEqual({ repo: "/repo-a", prompt: "Konflikt beheben" });
  });

  it("ersetzt eine vorhandene Aufgabe beim erneuten Setzen", () => {
    pendingTask.set("/repo-a", "Alte Aufgabe");
    pendingTask.set("/repo-b", "Neue Aufgabe");

    expect(pendingTask.take("/repo-a")).toBeNull();
    expect(pendingTask.take("/repo-b")).toBe("Neue Aufgabe");
    expect(pendingTask.current).toBeNull();
  });
});
