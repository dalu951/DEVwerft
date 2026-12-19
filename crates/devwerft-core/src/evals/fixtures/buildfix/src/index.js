import { parseCsv, toObjects } from "./csv.js";

export function readTable(text) {
  return toObjects(parseCsv(text));
}
