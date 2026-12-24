import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

// Läuft nur im Release-Workflow unter Linux.
describe.skipIf(process.platform === "win32")("Dateien zum Release legen", () => {
  let dir;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "hochladen-"));
    writeFileSync(join(dir, "gh"), `#!/bin/sh\necho "$*" >> "${dir}/calls"\ncase "$*" in *per_page*) echo '[{"id":7,"name":"a.deb"}]';; *kaputt*) exit 1;; esac\n`);
    chmodSync(join(dir, "gh"), 0o755);
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  const run = (...files) =>
    spawnSync("bash", ["scripts/release-upload.sh", ...files], {
      encoding: "utf8",
      env: { ...process.env, PATH: `${dir}:${process.env.PATH}`, RELEASE_REPO: "a/b", RELEASE_ID: "1" },
    });
  const calls = () => readFileSync(join(dir, "calls"), "utf8").trimEnd().split("\n").slice(1);

  it("ersetzt vorhandene Dateien und lädt neue hoch", () => {
    expect(run("x/a.deb", "x/b.rpm").status).toBe(0);
    expect(calls()).toEqual([
      "api -X DELETE repos/a/b/releases/assets/7 --silent",
      "api -X POST https://uploads.github.com/repos/a/b/releases/1/assets?name=a.deb -H Content-Type: application/octet-stream --input x/a.deb --silent",
      "api -X POST https://uploads.github.com/repos/a/b/releases/1/assets?name=b.rpm -H Content-Type: application/octet-stream --input x/b.rpm --silent",
    ]);
  });

  it("bricht ab, wenn das Hochladen scheitert", () => {
    expect(run("x/kaputt.deb", "x/b.rpm").status).not.toBe(0);
    expect(calls()).toHaveLength(1);
  });
});
