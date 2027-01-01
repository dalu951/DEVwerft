// Einträge gehören immer einer Gruppe, auch die ganz privaten. `entryStore(db).of(user)` kennt nur
// Einträge aus Gruppen dieses Nutzers, jede Abfrage prüft das: ALLOWED beim Lesen, WRITABLE bei
// allem, was etwas ändert. Neue Tabellen folgen demselben Muster, auch mit `created_by`.
import { randomUUID } from "node:crypto";
import { inTransaction } from "./db.js";

const shape = ({ group_id: group, ...row }) => ({ ...row, group, done: row.done === 1 });
const FIELDS = "id, group_id, title, note, done";
export const ALLOWED = "group_id IN (SELECT group_id FROM members WHERE user_id = ?)";
// Wer nur lesen darf, fehlt hier.
const WRITERS = "role IN ('owner', 'member')";
export const WRITABLE = `group_id IN (SELECT group_id FROM members WHERE ${WRITERS} AND user_id = ?)`;

export function entryStore(db) {
  const all = db.prepare(`SELECT ${FIELDS} FROM entries WHERE ${ALLOWED} ORDER BY created_at DESC, id`);
  const one = db.prepare(`SELECT ${FIELDS} FROM entries WHERE ${ALLOWED} AND id = ?`);
  // Legt nur an, wenn der Nutzer in der Gruppe eintragen darf.
  const insert = db.prepare(`INSERT INTO entries (id, group_id, title, note, done, created_at, created_by)
    SELECT ?, group_id, ?, ?, ?, ?, user_id FROM members WHERE ${WRITERS} AND user_id = ? AND group_id = ?`);
  const update = db.prepare(`UPDATE entries SET title = ?, note = ?, done = ? WHERE ${WRITABLE} AND id = ?`);
  const remove = db.prepare(`DELETE FROM entries WHERE ${WRITABLE} AND id = ?`);
  return {
    of: (user) => ({
      list: () => all.all(user.id).map(shape),
      get(id) {
        const row = one.get(user.id, id);
        return row && shape(row);
      },
      /** `undefined`, wenn der Nutzer dort nicht eintragen darf. */
      add(group, { title, note, done }) {
        const id = randomUUID();
        insert.run(id, title, note, Number(done), new Date().toISOString(), user.id, group);
        return this.get(id);
      },
      /** Alle oder keiner, der erste steht oben. 0, wenn der Nutzer dort nicht eintragen darf. */
      addAll(group, items) {
        const now = Date.now();
        return inTransaction(db, () => {
          let added = 0;
          for (const [i, { title, note, done }] of items.entries()) {
            const at = new Date(now - i).toISOString();
            added += insert.run(randomUUID(), title, note, Number(done), at, user.id, group).changes;
          }
          return added;
        });
      },
      /** `undefined`, wenn es den Eintrag nicht gibt oder der Nutzer ihn nicht ändern darf. */
      change(id, { title, note, done }) {
        const { changes } = update.run(title, note, Number(done), user.id, id);
        return changes > 0 ? this.get(id) : undefined;
      },
      remove: (id) => remove.run(user.id, id).changes > 0,
    }),
  };
}
