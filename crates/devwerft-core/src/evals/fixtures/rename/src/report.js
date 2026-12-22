import { calcTotal } from "./total.js";

export function dailyRevenue(orders) {
  return orders.reduce((sum, order) => sum + calcTotal(order.lines), 0);
}
