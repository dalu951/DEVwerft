// Zählt unerwartete Fehler im Betrieb, damit DEVwerft sie abholen und reparieren lassen kann.
// Gespeichert wird, was für ein Fehler es war, wo im Quelltext und an welcher Adresse. Was
// Menschen eingegeben haben und wer sie sind, steht nie dabei, auch nicht der Text der Meldung.
import { createHash, timingSafeEqual } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { Problem } from "./http.js";

const KINDS = 50;
const DAYS = 30;
const ROOT = new URL("../", import.meta.url);

/** `devwerft.json` legt DEVwerft ins Paket für den Server. Ohne die Datei wird nichts gezählt. */
export function readLabel(file = new URL("devwerft.json", ROOT)) {
  try {
    const { version, key_sha256: key } = JSON.parse(readFileSync(file, "utf8"));
    return typeof version === "string" && /^[0-9a-f]{64}$/.test(key) ? { version, key } : null;
  } catch {
    return null;
  }
}

/** Datei und Zeile der ersten eigenen Stelle, etwa `server/entries.js:12`. */
function placeOf(error) {
  for (const line of String(error?.stack).split("\n")) {
    const found = /(file:\/\/\/[^\s()]+):(\d+):\d+\)?$/.exec(line);
    if (found?.[1].startsWith(ROOT.href) && !found[1].includes("/node_modules/")) {
      return `${fileURLToPath(found[1]).slice(fileURLToPath(ROOT).length).replaceAll("\\", "/")}:${found[2]}`;
    }
  }
  return null;
}

/** Kommt die Anfrage von DEVwerft? Verglichen wird so, dass die Dauer nichts verrät. */
export function mayCollect(label, request) {
  const given = /^Bearer (\S{1,200})$/.exec(request.headers.authorization ?? "")?.[1];
  return Boolean(label && given && timingSafeEqual(createHash("sha256").update(given).digest(), Buffer.from(label.key, "hex")));
}

export function createFaults(db, label) {
  db.exec(`CREATE TABLE IF NOT EXISTS _faults (
    id TEXT PRIMARY KEY, version TEXT NOT NULL, name TEXT NOT NULL, code TEXT, place TEXT, route TEXT,
    count INTEGER NOT NULL, first INTEGER NOT NULL, last INTEGER NOT NULL)`);
  // Eine neue Fassung beginnt von vorn.
  db.prepare("DELETE FROM _faults WHERE version IS NOT ?").run(label?.version ?? null);
  const old = db.prepare("DELETE FROM _faults WHERE last < ?");
  const add = db.prepare(`INSERT INTO _faults VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?)
    ON CONFLICT (id) DO UPDATE SET count = count + 1, last = excluded.last`);
  const trim = db.prepare("DELETE FROM _faults WHERE id NOT IN (SELECT id FROM _faults ORDER BY last DESC, rowid DESC LIMIT ?)");
  const all = db.prepare("SELECT name, code, place, route, count, first, last FROM _faults ORDER BY last DESC, rowid DESC");
  const now = () => Math.floor(Date.now() / 1000);

  return {
    /** Scheitert das Zählen, darf das die Antwort nicht stören. */
    note(error, route) {
      if (!label) return;
      try {
        const name = typeof error?.name === "string" ? error.name.slice(0, 40) : "Error";
        const code = typeof error?.code === "string" ? error.code.slice(0, 40) : null;
        const place = placeOf(error);
        const id = createHash("sha256").update(JSON.stringify([name, code, place, route])).digest("hex");
        const at = now();
        old.run(at - DAYS * 24 * 60 * 60);
        add.run(id, label.version, name, code, place, route, at, at);
        trim.run(KINDS);
      } catch (failure) {
        console.error(failure);
      }
    },

    /** Nur mit dem Schlüssel von DEVwerft. Für alle anderen gibt es diese Adresse nicht. */
    list({ request }) {
      if (!mayCollect(label, request)) throw new Problem(404, "Das gibt es nicht.");
      old.run(now() - DAYS * 24 * 60 * 60);
      return { version: label.version, faults: all.all() };
    },
  };
}
