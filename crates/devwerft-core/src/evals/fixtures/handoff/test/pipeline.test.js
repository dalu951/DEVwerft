import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_CONFIG } from "../src/config.js";
import { parseEntries } from "../src/parser.js";
import { formatEntries } from "../src/formatter.js";

test("parses and formats entries with currency", () => {
  assert.equal(DEFAULT_CONFIG.currency, "EUR");
  const parsed = parseEntries("Book:12.5:USD\nPen:2\n");
  assert.deepEqual(parsed, [
    { item: "Book", amount: 12.5, currency: "USD" },
    { item: "Pen", amount: 2, currency: "EUR" },
  ]);
  assert.equal(
    formatEntries(parsed),
    "item,amount,currency\nBook,12.50,USD\nPen,2.00,EUR",
  );
});
