// Fotos und Dateien. In der Tabelle `files` steht, wozu sie gehören, der Inhalt liegt daneben in
// `data/files/` unter der Kennung. Ein Name von außen wird nie zu einem Pfad.
import { randomUUID } from "node:crypto";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { text } from "./check.js";
import { inTransaction } from "./db.js";
import { Content, Problem } from "./http.js";
import { photoType, readPhoto } from "./photos.js";

const MB = 1024 * 1024;
export const MAX_FILE = 10 * MB;
const PER_ENTRY = 20;
const DEFAULT_LIMIT = 1000;

const begins = (start) => (data) => data.subarray(0, start.length).toString("latin1") === start;
const plain = (data) => !data.includes(0);
const office = begins("PK\x03\x04");
/** Was außer Fotos geht: Endung und woran der Inhalt zu erkennen ist. */
const DOCUMENTS = { pdf: begins("%PDF-"), txt: plain, csv: plain, docx: office, xlsx: office, pptx: office, odt: office, ods: office, odp: office };
const PHOTO_NAME = /^(jpe?g|png|webp)$/;

/** Wie viele Megabyte alle Dateien zusammen belegen dürfen. */
export function readLimit(env) {
  const limit = Number(env.FILES_LIMIT_MB || DEFAULT_LIMIT);
  if (!(Number.isInteger(limit) && limit > 0)) throw new Error("FILES_LIMIT_MB ist ungültig.");
  return limit;
}

/** Prüft Name und Inhalt. Heraus kommt `{ name, kind, content }`, Fotos ohne Aufnahmeort. */
export function readUpload(given, data) {
  // Weder Pfade noch unsichtbare Zeichen, die eine andere Endung vortäuschen.
  const name = text(given, "Der Dateiname", { max: 200, required: true }).replaceAll(/[\p{C}\\/:*?"<>|]/gu, " ");
  const ending = path.extname(name).slice(1).toLowerCase();
  const base = path.basename(name, path.extname(name)).trim() || "Datei";
  if (!data.length) throw new Problem(400, "Diese Datei ist leer.");
  const photo = readPhoto(data);
  if (photo) return { ...photo, name: `${base}.${photo.kind}` };
  if (PHOTO_NAME.test(ending)) throw new Problem(415, "Das ist kein Foto, auch wenn es so heißt.");
  if (!Object.hasOwn(DOCUMENTS, ending)) {
    throw new Problem(415, "Diese Art von Datei geht hier nicht. Möglich sind Fotos (JPEG, PNG, WebP), PDF, Text und Office-Dateien.");
  }
  if (!DOCUMENTS[ending](data)) throw new Problem(415, `Der Inhalt passt nicht zur Endung „.${ending}“.`);
  return { name: `${base}.${ending}`, kind: ending, content: data };
}

/** Eine Zeile aus `files`, wie die Seite sie braucht. */
export const shapeFile = ({ id, entry_id: entry, name, kind, bytes }) => ({ id, entry, name, photo: photoType(kind) !== null, bytes });

export function createStorage(db, dataDir, limit = DEFAULT_LIMIT) {
  const folder = path.join(dataDir, "files");
  const used = db.prepare("SELECT coalesce(sum(bytes), 0) AS bytes FROM files");
  const beside = db.prepare("SELECT count(*) AS files FROM files WHERE entry_id = ?");
  const gone = db.prepare("SELECT id FROM _files_gone");
  const forget = db.prepare("DELETE FROM _files_gone WHERE id = ?");

  const storage = {
    limit: limit * MB,

    /** `insert(id)` legt die Zeile an und wirft, wenn der Nutzer das nicht darf. Zeile und Datei: beides oder nichts. */
    save(entry, { content }, insert) {
      const id = randomUUID();
      return inTransaction(db, () => {
        insert(id);
        if (beside.get(entry).files > PER_ENTRY) throw new Problem(409, `An einem Eintrag hängen höchstens ${PER_ENTRY} Dateien.`);
        if (used.get().bytes > storage.limit) throw new Problem(507, "Der Platz für Dateien ist voll. Lösche zuerst andere.");
        const file = path.join(folder, id);
        try {
          mkdirSync(folder, { recursive: true, mode: 0o700 });
          writeFileSync(file, content, { flag: "wx", mode: 0o600 });
        } catch (error) {
          rmSync(file, { force: true });
          throw error.code === "ENOSPC" ? new Problem(507, "Auf der Festplatte ist kein Platz mehr.") : error;
        }
        return id;
      });
    },

    /** Der Inhalt zu einer Zeile, die der Nutzer sehen darf. */
    async open({ id, name, kind }) {
      const content = await readFile(path.join(folder, id)).catch((error) => {
        if (error.code === "ENOENT") throw new Problem(404, "Diese Datei fehlt.");
        throw error;
      });
      return new Content({ id, name, photo: photoType(kind), content });
    },

    /**
     * Löscht, was zu keinem Eintrag mehr gehört. Die Datenbank merkt es sich bei jedem Löschen, auch wenn
     * ein ganzes Konto verschwindet. Klappt es gerade nicht, versucht es das nächste Mal wieder.
     */
    tidy() {
      for (const { id } of gone.all()) {
        try {
          rmSync(path.join(folder, id), { force: true });
          forget.run(id);
        } catch (error) {
          console.error(error);
        }
      }
    },
  };
  storage.tidy();
  return storage;
}
