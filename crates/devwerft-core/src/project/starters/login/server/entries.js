// Einträge gehören immer einer Gruppe, auch die ganz privaten. `entryStore(db).of(user)` kennt nur
// Einträge aus Gruppen dieses Nutzers, jede Abfrage prüft das. Neue Tabellen folgen demselben Muster.
import { randomUUID } from "node:crypto";

const shape = ({ group_id: group, ...row }) => ({ ...row, group, done: row.done === 1 });
const FIELDS = "id, group_id, title, note, done";
const ALLOWED = "group_id IN (SELECT group_id FROM members WHERE user_id = ?)";

export function entryStore(db) {
  const all = db.prepare(`SELECT ${FIELDS} FROM entries WHERE ${ALLOWED} ORDER BY created_at DESC, id`);
  const one = db.prepare(`SELECT ${FIELDS} FROM entries WHERE ${ALLOWED} AND id = ?`);
  // Legt nur an, wenn der Nutzer zur Gruppe gehört.
  const insert = db.prepare(`INSERT INTO entries (id, group_id, title, note, done, created_at)
    SELECT ?, group_id, ?, ?, ?, ? FROM members WHERE user_id = ? AND group_id = ?`);
  const update = db.prepare(`UPDATE entries SET title = ?, note = ?, done = ? WHERE ${ALLOWED} AND id = ?`);
  const remove = db.prepare(`DELETE FROM entries WHERE ${ALLOWED} AND id = ?`);
  return {
    of: (user) => ({
      list: () => all.all(user.id).map(shape),
      get(id) {
        const row = one.get(user.id, id);
        return row && shape(row);
      },
      /** `undefined`, wenn der Nutzer nicht zur Gruppe gehört. */
      add(group, { title, note, done }) {
        const id = randomUUID();
        insert.run(id, title, note, Number(done), new Date().toISOString(), user.id, group);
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
