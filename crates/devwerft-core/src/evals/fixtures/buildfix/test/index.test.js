import { test } from "node:test";
import assert from "node:assert/strict";
import { readTable } from "../src/index.js";

test("reads rows as objects", () => {
  const table = readTable("name, menge\nÄpfel, 3\nBirnen, 5\n");
  assert.deepEqual(table, [
    { name: "Äpfel", menge: "3" },
    { name: "Birnen", menge: "5" },
  ]);
});

test("fills missing cells with empty strings", () => {
  assert.deepEqual(readTable("a,b\n1\n"), [{ a: "1", b: "" }]);
});
