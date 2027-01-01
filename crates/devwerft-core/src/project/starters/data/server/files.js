// Fotos und Dateien an Einträgen. Prüfen, Ablegen und Aufräumen übernimmt `storage.js`.
import { Problem } from "./http.js";
import { readUpload, shapeFile } from "./storage.js";

export function createFiles(db, storage) {
  const all = db.prepare("SELECT * FROM files ORDER BY created_at, id");
  const one = db.prepare("SELECT * FROM files WHERE id = ?");
  const insert = db.prepare(`INSERT INTO files (id, entry_id, name, kind, bytes, created_at)
    SELECT ?, id, ?, ?, ?, ? FROM entries WHERE id = ?`);
  const drop = db.prepare("DELETE FROM files WHERE id = ?");
  const missing = () => new Problem(404, "Diese Datei gibt es nicht.");
  return {
    list: () => all.all().map(shapeFile),
    open(id) {
      const row = one.get(id);
      if (!row) throw missing();
      return storage.open(row);
    },
    add(entry, name, body) {
      const file = readUpload(name, body);
      const id = storage.save(entry, file, (made) => {
        const { changes } = insert.run(made, file.name, file.kind, file.content.length, new Date().toISOString(), entry);
        if (!changes) throw new Problem(404, "Diesen Eintrag gibt es nicht.");
      });
      return shapeFile(one.get(id));
    },
    remove(id) {
      if (!drop.run(id).changes) throw missing();
    },
  };
}
