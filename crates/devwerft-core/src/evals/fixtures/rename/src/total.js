// Summe einer Bestellung in Cent.
export function calcTotal(lines) {
  return lines.reduce((sum, line) => sum + line.cents * line.qty, 0);
}
