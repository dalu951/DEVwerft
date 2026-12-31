// Fotos und Dateien an Einträgen. Sehen darf sie, wer den Eintrag sieht, anhängen und löschen, wer ihn
// ändern darf. Jede Abfrage prüft das, eine erratene Adresse genügt nie. Prüfen, Ablegen und Aufräumen
// übernimmt `storage.js`.
import { ALLOWED, WRITABLE } from "./entries.js";
import { READ_ONLY } from "./groups.js";
import { Problem } from "./http.js";
import { readUpload, shapeFile } from "./storage.js";

export function createFiles(db, storage) {
  const seen = `SELECT files.* FROM files JOIN entries ON entries.id = entry_id WHERE ${ALLOWED}`;
  const all = db.prepare(`${seen} ORDER BY files.created_at, files.id`);
  const one = db.prepare(`${seen} AND files.id = ?`);
  const readable = db.prepare(`SELECT 1 FROM entries WHERE ${ALLOWED} AND id = ?`);
  const insert = db.prepare(`INSERT INTO files (id, entry_id, name, kind, bytes, created_at, created_by)
    SELECT ?, id, ?, ?, ?, ?, ? FROM entries WHERE ${WRITABLE} AND id = ?`);
  const drop = db.prepare(`DELETE FROM files WHERE entry_id IN (SELECT id FROM entries WHERE ${WRITABLE}) AND id = ?`);
  const own = db.prepare("SELECT coalesce(sum(bytes), 0) AS bytes FROM files WHERE created_by = ?");
  const missing = () => new Problem(404, "Diese Datei gibt es nicht.");

  return {
    of: (user) => ({
      list: () => all.all(user.id).map(shapeFile),
      open(id) {
        const row = one.get(user.id, id);
        if (!row) throw missing();
        return storage.open(row);
      },
      add(entry, name, body) {
        const file = readUpload(name, body);
        const id = storage.save(entry, file, (made) => {
          const { changes } = insert.run(made, file.name, file.kind, file.content.length, new Date().toISOString(), user.id, user.id, entry);
          if (!changes) throw readable.get(user.id, entry) ? new Problem(403, READ_ONLY) : new Problem(404, "Diesen Eintrag gibt es nicht.");
          // So nimmt ein einzelnes Konto nie allen anderen den Platz weg.
          if (own.get(user.id).bytes > storage.limit / 2) throw new Problem(507, "Dein Platz für Dateien ist voll. Lösche zuerst andere.");
        });
        return shapeFile(one.get(user.id, id));
      },
      remove(id) {
        if (drop.run(user.id, id).changes) return;
        throw one.get(user.id, id) ? new Problem(403, READ_ONLY) : missing();
      },
    }),
  };
}
