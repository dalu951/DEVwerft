import { describe, expect, it } from "vitest";
import { filterRepos, repoDirName, type ForgeRepo } from "./forge";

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

  it("extracts folder name from repo path", () => {
    expect(repoDirName("dalu951/DEVwerft")).toBe("DEVwerft");
    expect(repoDirName("group/sub/tool")).toBe("tool");
  });
});
