import * as total from "./total.js";

export function handleTotal(request) {
  return { status: 200, body: { cents: total.calcTotal(request.lines) } };
}
