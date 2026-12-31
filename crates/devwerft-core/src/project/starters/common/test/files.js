// Kleine Dateien für die Tests und ein Weg, sie hochzuladen.
import { readdir } from "node:fs/promises";
import path from "node:path";

export const GPS = "GPS 52.5200 13.4050";

export function segment(marker, content) {
  const body = Buffer.from(content, "latin1");
  const head = Buffer.from([0xff, marker, 0, 0]);
  head.writeUInt16BE(body.length + 2, 2);
  return Buffer.concat([head, body]);
}

/** Aufgebaut wie ein echtes Foto in zwei Durchgängen, mit `more` als Zusatz. */
export function jpeg(...more) {
  const scan = Buffer.from([1, 0xff, 0, 2, 0xff, 0xd0, 3]);
  return Buffer.concat([
    Buffer.from([0xff, 0xd8]),
    segment(0xe0, "JFIF\0\x01\x01\0\0\x01\0\x01\0\0"),
    ...more,
    segment(0xc2, "groesse"),
    segment(0xda, "teil"),
    scan,
    segment(0xda, "teil"),
    scan,
    Buffer.from([0xff, 0xd9]),
  ]);
}

/** Lädt eine Datei hoch wie die Seite. `visitor` ist einer aus `help.js`. */
export async function upload(app, visitor, entry, name, content, type = "application/octet-stream") {
  const response = await fetch(`${app.url}/api/entries/${entry}/files?name=${encodeURIComponent(name)}`, {
    method: "POST",
    headers: { "content-type": type, cookie: visitor.cookie() },
    body: content,
  });
  return { status: response.status, body: await response.json() };
}

/** Welche Dateien wirklich auf der Platte liegen. */
export const stored = (app) => readdir(path.join(app.dataDir, "files")).catch(() => []);
