import { beforeEach, describe, expect, it } from "vitest";
import type { LinkedIssue } from "#lib/flow";
import { pendingIssue } from "#lib/flowIssue.svelte";

const firstIssue: LinkedIssue = {
  number: 42,
  title: "Absturz beim Speichern",
  url: "https://github.com/dalu951/DEVwerft/issues/42",
  labels: ["bug"],
  body: "Schritte zum Nachstellen",
};

const secondIssue: LinkedIssue = {
  number: 99,
  title: "Filter für Verlauf",
  url: "https://github.com/dalu951/DEVwerft/issues/99",
  labels: ["enhancement"],
};

describe("pendingIssue", () => {
  beforeEach(() => {
    pendingIssue.current = null;
  });

  it("startet leer und liefert ohne Eintrag null", () => {
    expect(pendingIssue.current).toBeNull();
    expect(pendingIssue.take("/repo-a")).toBeNull();
  });

  it("übernimmt ein gesetztes Issue genau einmal für dasselbe Repo", () => {
    pendingIssue.set("/repo-a", firstIssue);

    expect(pendingIssue.current).toEqual({ repo: "/repo-a", issue: firstIssue });
    expect(pendingIssue.take("/repo-a")).toEqual(firstIssue);
    expect(pendingIssue.current).toBeNull();
    expect(pendingIssue.take("/repo-a")).toBeNull();
  });

  it("gibt das Issue für ein anderes Repo nicht heraus und behält es", () => {
    pendingIssue.set("/repo-a", firstIssue);

    expect(pendingIssue.take("/repo-b")).toBeNull();
    expect(pendingIssue.current).toEqual({ repo: "/repo-a", issue: firstIssue });
  });

  it("ersetzt ein früher vorgemerktes Issue beim erneuten Setzen", () => {
    pendingIssue.set("/repo-a", firstIssue);
    pendingIssue.set("/repo-b", secondIssue);

    expect(pendingIssue.take("/repo-a")).toBeNull();
    expect(pendingIssue.take("/repo-b")).toEqual(secondIssue);
    expect(pendingIssue.current).toBeNull();
  });
});
