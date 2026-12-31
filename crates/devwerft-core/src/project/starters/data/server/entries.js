// Einträge in der Datenbank. Werte gehen nur als Parameter (?) in die Abfrage, nie als Text.
import { randomUUID } from "node:crypto";
import { inTransaction } from "./db.js";

const shape = (row) => row && { ...row, done: row.done === 1 };

export function entryStore(db) {
  const all = db.prepare("SELECT id, title, note, done FROM entries ORDER BY created_at DESC, id");
  const one = db.prepare("SELECT id, title, note, done FROM entries WHERE id = ?");
  const insert = db.prepare("INSERT INTO entries (id, title, note, done, created_at) VALUES (?, ?, ?, ?, ?)");
  const update = db.prepare("UPDATE entries SET title = ?, note = ?, done = ? WHERE id = ?");
  const remove = db.prepare("DELETE FROM entries WHERE id = ?");
  return {
    list: () => all.all().map(shape),
    get: (id) => shape(one.get(id)),
    add({ title, note, done }) {
      const id = randomUUID();
      insert.run(id, title, note, Number(done), new Date().toISOString());
      return this.get(id);
    },
    /** Alle oder keiner. Der erste steht oben, wie in der Tabelle. */
    addAll(items) {
      const now = Date.now();
      return inTransaction(db, () => {
        for (const [i, { title, note, done }] of items.entries()) {
          insert.run(randomUUID(), title, note, Number(done), new Date(now - i).toISOString());
        }
        return items.length;
      });
    },
    change(id, { title, note, done }) {
      update.run(title, note, Number(done), id);
      return this.get(id);
    },
    remove: (id) => remove.run(id).changes > 0,
  };
}
