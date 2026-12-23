// Inhaltsverzeichnis, Verweise und Bilder des Handbuchs müssen stimmen.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../docs/handbuch");
const read = (path) => readFileSync(join(root, path), "utf8");
const pages = ["de", "en"].flatMap((locale) => readdirSync(join(root, locale)).map((name) => `${locale}/${name}`));

describe("Handbuch auf GitHub", () => {
  it("das Inhaltsverzeichnis nennt jedes Kapitel mit seinem Titel", () => {
    const listed = [...read("README.md").matchAll(/\[([^\]]+)\]\((\w\w\/[^)]+)\)/g)].map((m) => `${m[2]}: ${m[1]}`);
    expect(listed.sort()).toEqual(pages.map((page) => `${page}: ${/^# (.+)$/m.exec(read(page))[1]}`).sort());
  });

  it("Verweise und Bilder führen zu Dateien", () => {
    const broken = pages.flatMap((page) =>
      [...read(page).matchAll(/\]\((?!https?:)([^)]+)\)/g)]
        .filter((m) => !existsSync(join(root, dirname(page), m[1])))
        .map((m) => `${page}: ${m[1]}`),
    );
    expect(broken).toEqual([]);
  });
});
