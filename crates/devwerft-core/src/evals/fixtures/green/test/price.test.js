import { test } from "node:test";
import assert from "node:assert/strict";
import { formatEuro, grossCents } from "../src/price.js";

test("adds VAT and rounds to whole cents", () => {
  assert.equal(grossCents(1000, 19), 1190);
  assert.equal(grossCents(999, 7), 1069);
  assert.equal(grossCents(1, 19), 1);
  assert.equal(grossCents(0, 19), 0);
});

test("formats cents the German way", () => {
  assert.equal(formatEuro(123456), "1.234,56 €");
  assert.equal(formatEuro(5), "0,05 €");
  assert.equal(formatEuro(-250), "-2,50 €");
  assert.equal(formatEuro(100000000), "1.000.000,00 €");
});
