// Liest einfache CSV-Zeilen (Komma getrennt, ohne Anführungszeichen).
export function parseCSV(text) {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
    .map((line) => line.split(",").map((cell) => cell.trim());
}

export function toObjects(rows) {
  const [header, ...data] = rows;
  return data.map((row) => Object.fromEntries(header.map((key, i) => [key, row[i] ?? ""])));
}
