import { test } from "node:test";
import assert from "node:assert/strict";
import { addItem, createCart, total } from "../src/cart.js";

test("total sums all items", () => {
  const cart = createCart();
  addItem(cart, "Kaffee", 450, 2);
  addItem(cart, "Kuchen", 320);
  assert.equal(total(cart), 1220);
});

test("rejects negative prices", () => {
  assert.throws(() => addItem(createCart(), "Fehler", -1));
});
