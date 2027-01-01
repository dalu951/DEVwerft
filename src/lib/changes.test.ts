import { describe, expect, expectTypeOf, it } from "vitest";
import type { ChangeDetail, ChangedFile, ChangeList, Checks } from "#lib/changes";
import type { ChangeKind } from "#lib/git";
import type { ReviewHunk } from "#lib/hunks";
import type { CiState, CiStatus } from "#lib/projects.svelte";

// Hinweis: src/lib/changes.ts enthält ausschließlich TypeScript-Interfaces ohne Laufzeitcode.
// Diese Tests sichern die Export-Verträge gegen die gespiegelten Typen ab.

const sampleFile = (overrides: Partial<ChangedFile> = {}): ChangedFile => ({
  key: "src/app.ts",
  path: "src/app.ts",
  change: "modified",
  accepted: false,
  added: 12,
  removed: 3,
  binary: false,
  withheld: false,
  ...overrides,
});

describe("changes Typverträge", () => {
  it("bildet ChangedFile und ChangeList inklusive Sonderfällen ab", () => {
    const file = sampleFile();
    const secretFile = sampleFile({
      key: ".env",
      path: ".env",
      change: "untracked",
      accepted: true,
      added: 0,
      removed: 0,
      withheld: true,
    });
    const binaryFile = sampleFile({
      key: "assets/logo.png",
      path: "assets/logo.png",
      change: "added",
      binary: true,
    });

    const list: ChangeList = {
      files: [file, secretFile, binaryFile],
      total: 3,
    };

    expect(list.total).toBe(list.files.length);
    expect(secretFile.withheld).toBe(true);
    expect(binaryFile.binary).toBe(true);
    expectTypeOf(file.change).toEqualTypeOf<ChangeKind>();
  });

  it("bildet ChangeDetail mit Hunks und Schnitt-Markierung ab", () => {
    const hunk: ReviewHunk = {
      id: "h1",
      section: "export function run()",
      old_start: 10,
      new_start: 10,
      added: 1,
      removed: 1,
      lines: [
        { kind: "removed", old_line: 10, new_line: null, text: "const a = 1;" },
        { kind: "added", old_line: null, new_line: 10, text: "const a = 2;" },
        { kind: "context", old_line: 11, new_line: 11, text: "return a;" },
      ],
    };

    const detail: ChangeDetail = {
      file: sampleFile(),
      hunks: [hunk],
      cut: true,
    };

    expect(detail.cut).toBe(true);
    expect(detail.hunks[0].lines).toHaveLength(3);
    expectTypeOf(detail.hunks).toEqualTypeOf<ReviewHunk[]>();
  });

  it("bildet Checks sowohl leer als auch vollständig befüllt ab", () => {
    const emptyChecks: Checks = {
      branch: null,
      ci: null,
      failures: [],
      hold: null,
      fixing: false,
      pulls: [],
      total: 0,
      problem: null,
    };

    const ci: CiStatus = {
      state: "failure",
      total: 4,
      failed: 1,
      pending: 0,
      url: "https://example.org/runs/42",
    };

    const fullChecks: Checks = {
      branch: "feat/demo",
      ci,
      failures: [{ name: "lint", excerpt: "unerwarteter Fehler" }],
      hold: "Wartet auf CI",
      fixing: true,
      pulls: [
        {
          number: 17,
          title: "Verbesserung",
          author: "anna",
          head: "feat/demo",
          base: "main",
          draft: false,
          ci: "failure",
        },
        {
          number: 18,
          title: "Entwurf",
          author: "ben",
          head: "wip/test",
          base: "main",
          draft: true,
          ci: null,
        },
      ],
      total: 2,
      problem: "Zeitüberschreitung beim Abruf",
    };

    expect(emptyChecks.branch).toBeNull();
    expect(emptyChecks.ci).toBeNull();
    expect(fullChecks.failures[0].excerpt).toBe("unerwarteter Fehler");
    expect(fullChecks.pulls[1].ci).toBeNull();
    expectTypeOf(fullChecks.ci).toEqualTypeOf<CiStatus | null>();
    expectTypeOf(fullChecks.pulls[0].ci).toEqualTypeOf<CiState | null>();
  });
});
