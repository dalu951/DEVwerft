// Ein Warenkorb mit Positionen in Cent.
export function createCart() {
  return { items: [] };
}

export function addItem(cart, name, priceCents, quantity = 1) {
  if (!Number.isInteger(priceCents) || priceCents < 0) {
    throw new Error("priceCents must be a non-negative integer");
  }
  cart.items.push({ name, priceCents, quantity });
  return cart;
}

export function total(cart) {
  return cart.items.reduce((sum, item) => sum + item.priceCents * item.quantity, 0);
}
