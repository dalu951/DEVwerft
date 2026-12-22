import { test } from "node:test";
import assert from "node:assert/strict";
import { calcTotal } from "../src/total.js";
import { invoice } from "../src/invoice.js";
import { receiptLine } from "../src/receipt.js";
import { dailyRevenue } from "../src/report.js";
import { handleTotal } from "../src/api.js";

const order = { number: "A-1", lines: [{ cents: 250, qty: 2 }, { cents: 199, qty: 1 }] };

test("sums lines", () => {
  assert.equal(calcTotal(order.lines), 699);
});

test("all callers agree", () => {
  assert.equal(invoice(order).amount, 699);
  assert.equal(receiptLine(order), "Summe: 6.99 EUR");
  assert.equal(dailyRevenue([order, order]), 1398);
  assert.equal(handleTotal({ lines: order.lines }).body.cents, 699);
});
