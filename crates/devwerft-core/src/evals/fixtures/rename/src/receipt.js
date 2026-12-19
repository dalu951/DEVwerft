import { calcTotal } from "./total.js";

export function receiptLine(order) {
  const cents = calcTotal(order.lines);
  return `Summe: ${(cents / 100).toFixed(2)} EUR`;
}
