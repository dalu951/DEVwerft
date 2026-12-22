import { expect, test } from "vitest";
import fs from "node:fs";
import path from "node:path";

function walk(dir) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(full));
    else if (/\.(svelte|css)$/.test(entry.name)) out.push(full);
  }
  return out;
}

test("jeder @media-dark-Block respektiert manuelles data-theme=light", () => {
  const srcDir = path.resolve(process.cwd(), "src");
  const offenders = [];
  for (const file of walk(srcDir)) {
    const content = fs.readFileSync(file, "utf8");
    let pos = 0;
    while (true) {
      const match = /@media\s*\(prefers-color-scheme:\s*dark\)\s*\{/.exec(content.slice(pos));
      if (!match) break;
      const brace = pos + match.index + match[0].length - 1;
      let depth = 1;
      let i = brace + 1;
      while (i < content.length && depth > 0) {
        if (content[i] === "{") depth++;
        else if (content[i] === "}") depth--;
        i++;
      }
      const block = content.slice(brace + 1, i - 1);
      if (!block.includes('data-theme="light"')) {
        offenders.push(path.relative(process.cwd(), file));
        break;
      }
      pos = i;
    }
  }
  expect(offenders).toEqual([]);
});
