import { calcTotal } from "./total.js";

export function invoice(order) {
  return { number: order.number, amount: calcTotal(order.lines) };
}
