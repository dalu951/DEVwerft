import { describe, expect, it } from "vitest";
import { filterIssues, filterPulls, filterRepos, repoDirName, type ForgeRepo, type Issue, type PullRequest } from "./forge";

const sample: ForgeRepo[] = [
  {
    full_name: "dalu951/DEVwerft",
    private: false,
    default_branch: "main",
    clone_url: "https://github.com/dalu951/DEVwerft.git",
    html_url: "https://github.com/dalu951/DEVwerft",
    description: "Desktop workbench",
  },
  {
    full_name: "acme/secret-api",
    private: true,
    default_branch: "main",
    clone_url: "https://github.com/acme/secret-api.git",
    html_url: "https://github.com/acme/secret-api",
    description: "Internal service",
  },
];

describe("forge helpers", () => {
  it("filters repos by query and visibility", () => {
    expect(filterRepos(sample, "", "all")).toHaveLength(2);
    expect(filterRepos(sample, "", "private").map((r) => r.full_name)).toEqual(["acme/secret-api"]);
    expect(filterRepos(sample, "", "public").map((r) => r.full_name)).toEqual(["dalu951/DEVwerft"]);
    expect(filterRepos(sample, "workbench", "all").map((r) => r.full_name)).toEqual(["dalu951/DEVwerft"]);
    expect(filterRepos(sample, "secret", "public")).toEqual([]);
  });

  it("searches pull requests by every word, number, author and branch", () => {
    const pr = (number: number, title: string, head: string) =>
      ({ number, title, head, base: "main", author: "anna" }) as PullRequest;
    const list = [pr(12, "Fix login", "fix/login"), pr(120, "Neue Ansicht 12", "feat/view")];
    const found = (q: string) => filterPulls(list, q).map((p) => p.number);
    expect(found("")).toEqual([12, 120]);
    expect(found("#12")).toEqual([12]);
    expect(found("120")).toEqual([120]);
    expect(found("ANNA login")).toEqual([12]);
    expect(found("feat/")).toEqual([120]);
    expect(found("login ansicht")).toEqual([]);
  });

  it("searches issues by label", () => {
    const list = [{ number: 1, title: "Absturz", author: "ben", labels: ["bug"] }] as Issue[];
    expect(filterIssues(list, "bug")).toHaveLength(1);
    expect(filterIssues(list, "docs")).toEqual([]);
  });

  it("extracts folder name from repo path", () => {
    expect(repoDirName("dalu951/DEVwerft")).toBe("DEVwerft");
    expect(repoDirName("group/sub/tool")).toBe("tool");
  });
});
