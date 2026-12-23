// Einträge gehören immer jemandem. `entryStore(db).of(user)` kennt nur die Einträge dieses
// Nutzers, jede Abfrage nennt den Besitzer. Neue Tabellen folgen demselben Muster.
import { randomUUID } from "node:crypto";

const shape = (row) => row && { ...row, done: row.done === 1 };

export function entryStore(db) {
  const all = db.prepare("SELECT id, title, note, done FROM entries WHERE user_id = ? ORDER BY created_at DESC, id");
  const one = db.prepare("SELECT id, title, note, done FROM entries WHERE user_id = ? AND id = ?");
  const insert = db.prepare("INSERT INTO entries (user_id, id, title, note, done, created_at) VALUES (?, ?, ?, ?, ?, ?)");
  const update = db.prepare("UPDATE entries SET title = ?, note = ?, done = ? WHERE user_id = ? AND id = ?");
  const remove = db.prepare("DELETE FROM entries WHERE user_id = ? AND id = ?");
  return {
    of: (user) => ({
      list: () => all.all(user.id).map(shape),
      get: (id) => shape(one.get(user.id, id)),
      add({ title, note, done }) {
        const id = randomUUID();
        insert.run(user.id, id, title, note, Number(done), new Date().toISOString());
        return this.get(id);
      },
      change(id, { title, note, done }) {
        update.run(title, note, Number(done), user.id, id);
        return this.get(id);
      },
      remove: (id) => remove.run(user.id, id).changes > 0,
    }),
  };
}
