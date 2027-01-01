import { expect, test } from "vitest";
import fs from "node:fs";
import path from "node:path";

// Einzige bewusste Ausnahmen: QR-Code-SVGs aus dem eigenen Rust-Kern.
const ALLOWED_HTML_FILES = new Map([
  ["src/lib/components/publish/Qr.svelte", 1],
  ["src/lib/components/CompanionView.svelte", 1],
]);

function walk(dir) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(full));
    else if (entry.name.endsWith(".svelte")) out.push(full);
  }
  return out;
}

test("nur die freigegebenen QR-SVG-Stellen nutzen {@html}", () => {
  const root = process.cwd();
  const srcDir = path.resolve(root, "src");
  const found = [];

  for (const file of walk(srcDir)) {
    const content = fs.readFileSync(file, "utf8").replace(/<!--[\s\S]*?-->/g, "");
    const matches = content.match(/\{@html\b/g);
    if (!matches) continue;
    const rel = path.relative(root, file).split(path.sep).join("/");
    found.push([rel, matches.length]);
  }

  found.sort(([a], [b]) => a.localeCompare(b));
  const expected = [...ALLOWED_HTML_FILES.entries()].sort(([a], [b]) => a.localeCompare(b));
  expect(found).toEqual(expected);
});
