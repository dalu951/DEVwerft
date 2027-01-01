// Erinnerungen an Einträge. Sehen darf sie, wer den Eintrag sieht, setzen, wer ihn ändern darf.
import { inTransaction } from "./db.js";
import { READ_ONLY } from "./groups.js";
import { Problem } from "./http.js";
import { FRESH } from "./messages.js";

const YEARS = 5 * 366 * 24 * 60 * 60 * 1000;
const READS = "group_id IN (SELECT group_id FROM members WHERE user_id = ?)";
const WRITES = "group_id IN (SELECT group_id FROM members WHERE role IN ('owner', 'member') AND user_id = ?)";

export function createReminders(db, messages) {
  const mine = db.prepare(`SELECT entry_id AS entry, remind_at AS at FROM reminders
    JOIN entries ON entries.id = entry_id WHERE ${READS} ORDER BY remind_at, entry_id`);
  const put = db.prepare(`INSERT INTO reminders SELECT id, ? FROM entries WHERE ${WRITES} AND id = ?
    ON CONFLICT (entry_id) DO UPDATE SET remind_at = excluded.remind_at`);
  const drop = db.prepare(`DELETE FROM reminders WHERE entry_id IN (SELECT id FROM entries WHERE ${WRITES} AND id = ?)`);
  const due = db.prepare(`SELECT entry_id, remind_at, title, note, done, group_id FROM reminders
    JOIN entries ON entries.id = entry_id WHERE remind_at <= ? ORDER BY remind_at`);
  const take = db.prepare("DELETE FROM reminders WHERE entry_id = ? AND remind_at = ?");
  const people = db.prepare("SELECT user_id FROM members WHERE group_id = ?");
  const readable = db.prepare(`SELECT 1 FROM entries WHERE ${READS} AND id = ?`);
  const writable = db.prepare(`SELECT 1 FROM entries WHERE ${WRITES} AND id = ?`);
  /** Warum sich nichts ändern ließ. Fremde Einträge gibt es für den Nutzer nicht. */
  const refused = (user, entry) =>
    readable.get(user.id, entry) && !writable.get(user.id, entry)
      ? new Problem(403, READ_ONLY)
      : new Problem(404, "Diesen Eintrag gibt es nicht.");

  return {
    of: (user) => ({
      list: () => mine.all(user.id),
      set(entry, at) {
        if (!Number.isInteger(at) || at > Date.now() + YEARS) throw new Problem(400, "Der Zeitpunkt ist ungültig.");
        if (at <= Date.now()) throw new Problem(400, "Dieser Zeitpunkt ist schon vorbei.");
        if (!put.run(at, user.id, entry).changes) throw refused(user, entry);
        return { entry, at };
      },
      remove(entry) {
        if (!drop.run(user.id, entry).changes) throw refused(user, entry);
      },
    }),

    /**
     * Aufgabe für `startJobs`. Erinnerung weg und Nachrichten da, beides zusammen oder gar nicht:
     * So entsteht jede Nachricht genau einmal, auch wenn das Programm mittendrin endet.
     */
    check() {
      for (const row of due.all(Date.now())) {
        inTransaction(db, () => {
          if (!take.run(row.entry_id, row.remind_at).changes || row.done) return;
          messages.tell(people.all(row.group_id).map((one) => one.user_id), {
            subject: `Erinnerung: ${row.title}`,
            body: row.note ? `${row.title}\n\n${row.note}` : row.title,
            late: Date.now() - row.remind_at > FRESH,
          });
        });
      }
    },
  };
}
