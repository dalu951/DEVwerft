// „Etwas stimmt nicht“: Wer angemeldet ist, meldet, was nicht klappt. DEVwerft holt die Meldungen ab
// und zeigt sie dem, der die App betreibt. Heraus gehen Text, Seite und Zeit, nie das Konto dazu.
import { randomUUID } from "node:crypto";
import { text } from "./check.js";
import { inTransaction } from "./db.js";
import { mayCollect } from "./faults.js";
import { Problem } from "./http.js";

const DAY = 24 * 60 * 60;
const KEPT = 30 * DAY;
const MAX = 100;
const MAX_A_DAY = 5;
const MAX_TEXT = 1000;
/** Nur der Weg zur Seite. Angaben hinter `?` können etwas verraten. */
const PAGE = /^\/[\w/.:~#-]{0,119}$/;

export function createReports(db, label) {
  const old = db.prepare("DELETE FROM _reports WHERE at < ?");
  const recent = db.prepare("SELECT count(*) AS count FROM _reports WHERE user_id = ? AND at > ?");
  const add = db.prepare("INSERT INTO _reports VALUES (?, ?, ?, ?, ?)");
  const trim = db.prepare("DELETE FROM _reports WHERE id NOT IN (SELECT id FROM _reports ORDER BY at DESC, rowid DESC LIMIT ?)");
  const all = db.prepare(`SELECT _reports.id, text, page, at FROM _reports JOIN users ON users.id = user_id
    WHERE blocked = 0 ORDER BY at DESC, _reports.rowid DESC`);
  const now = () => Math.floor(Date.now() / 1000);

  return {
    /** Nur im Paket von DEVwerft kommt eine Meldung auch bei jemandem an. */
    open: () => ({ open: label !== null }),

    add(context) {
      if (!label) throw new Problem(404, "Das gibt es nicht.");
      const words = text(context.body.text, "Die Beschreibung", { max: MAX_TEXT, required: true });
      const page = typeof context.body.page === "string" && PAGE.test(context.body.page) ? context.body.page : null;
      const at = now();
      inTransaction(db, () => {
        old.run(at - KEPT);
        if (recent.get(context.user.id, at - DAY).count >= MAX_A_DAY) {
          throw new Problem(429, `Mehr als ${MAX_A_DAY} Meldungen am Tag gehen nicht. Versuch es morgen noch einmal.`);
        }
        add.run(randomUUID(), context.user.id, words, page, at);
        trim.run(MAX);
      });
      context.status = 201;
    },

    /** Nur mit dem Schlüssel von DEVwerft. Für alle anderen gibt es diese Adresse nicht. */
    list({ request }) {
      if (!mayCollect(label, request)) throw new Problem(404, "Das gibt es nicht.");
      old.run(now() - KEPT);
      return { reports: all.all() };
    },
  };
}
