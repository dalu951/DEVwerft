import { expect, test } from "vitest";
import fs from "node:fs";
import path from "node:path";

const src = path.resolve(process.cwd(), "src");
const files = fs.readdirSync(src, { recursive: true }).filter((file) => file.endsWith(".svelte"));

test("jeder Dialog hält den Fokus fest", () => {
  const dialogs = files.filter((file) => /role="dialog"|aria-modal/.test(fs.readFileSync(path.join(src, file), "utf8")));
  expect(dialogs.length).toBeGreaterThan(0);
  expect(dialogs.filter((file) => !/\btrapFocus\(/.test(fs.readFileSync(path.join(src, file), "utf8")))).toEqual([]);
});
