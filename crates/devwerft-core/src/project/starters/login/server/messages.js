// Nachrichten an Konten. Jede steht in der App. Als E-Mail geht sie nur hinaus, wenn der Betreiber
// ein Postfach eingerichtet hat und der Mensch E-Mails eingeschaltet und bestätigt hat. Gesperrte
// Konten bekommen keine. Was für sie wartet, geht nach dem Freigeben hinaus, wenn es noch frisch ist.
//
// Keine E-Mail geht zweimal hinaus: Vor der Übergabe an den Mailserver steht in der Datenbank, dass
// sie übergeben ist. Bricht danach alles ab, bleibt offen, ob sie ankam, und sie wird nicht wiederholt.
import { randomUUID } from "node:crypto";
import { inTransaction } from "./db.js";
import { Problem } from "./http.js";
import { HOUR, fingerprint, newCode } from "./links.js";
import { MailFailure, sendMail } from "./mail.js";

/** Ältere E-Mails kommen zu spät, um noch zu nützen. In der App stehen sie trotzdem. */
export const FRESH = 24 * HOUR;
const KEPT = 30 * 24 * HOUR;
const CONFIRM_SPAN = 24 * HOUR;
const AGAIN = 5 * 60 * 1000;
const PAUSE = [5, 15, 60].map((minutes) => minutes * 60 * 1000);
const SHOWN = 50;

const day = () => new Date().toISOString().slice(0, 10);
const ago = (span) => new Date(Date.now() - span).toISOString();

function reason({ code }) {
  if (!code) return "Der Mailserver ist nicht erreichbar.";
  if (code >= 530 && code < 540) return "Der Mailserver nimmt Benutzername oder Passwort nicht an.";
  return `Der Mailserver lehnt ab (${code}).`;
}

export function createMessages(db, mail) {
  const insert = db.prepare("INSERT INTO messages (id, user_id, subject, body, state, created_at) VALUES (?, ?, ?, ?, ?, ?)");
  const mine = db.prepare("SELECT id, subject, body, state, created_at FROM messages WHERE user_id = ? ORDER BY created_at DESC, id LIMIT ?");
  const consent = db.prepare("SELECT stop_token, asked_at, confirm_until, confirmed_at FROM mail_consents WHERE user_id = ?");
  const wants = db.prepare("SELECT 1 FROM mail_consents WHERE user_id = ? AND confirmed_at IS NOT NULL");
  const next = db.prepare(`SELECT messages.id, subject, body, email, stop_token FROM messages
    JOIN users ON users.id = messages.user_id JOIN mail_consents ON mail_consents.user_id = messages.user_id
    WHERE state = 'waiting' AND confirmed_at IS NOT NULL AND blocked = 0 AND next_at <= ? ORDER BY messages.created_at, messages.id LIMIT 1`);
  const hand = db.prepare(`UPDATE messages SET state = 'handed' WHERE id = ? AND state = 'waiting'
    AND user_id IN (SELECT user_id FROM mail_consents JOIN users ON users.id = user_id WHERE confirmed_at IS NOT NULL AND blocked = 0)`);
  const active = db.prepare("SELECT 1 FROM users WHERE id = ? AND blocked = 0");
  const settle = db.prepare("UPDATE messages SET state = ?, next_at = ? WHERE id = ?");
  const count = db.prepare(`INSERT INTO _mail_days VALUES (?, 1) ON CONFLICT (day) DO UPDATE SET sent = sent + 1 WHERE sent < ?`);
  const sentOn = db.prepare("SELECT sent FROM _mail_days WHERE day = ?");
  const withdraw = db.prepare("UPDATE messages SET state = 'shown' WHERE user_id = ? AND state = 'waiting'");
  const forget = db.prepare("DELETE FROM mail_consents WHERE user_id = ?");
  const byStop = db.prepare("SELECT user_id FROM mail_consents WHERE stop_token = ?");
  const sentToday = () => sentOn.get(day())?.sent ?? 0;
  /** Zählt eine E-Mail. `false`, wenn die Obergrenze für heute erreicht ist. */
  const spend = (limit) => count.run(day(), limit).changes > 0;

  let problem = null;
  let failures = 0;
  let pausedUntil = 0;
  function trouble(error) {
    const text = reason(error);
    if (text !== problem) console.error(`E-Mails: ${text}`);
    problem = text;
  }

  function off(userId) {
    inTransaction(db, () => {
      withdraw.run(userId);
      forget.run(userId);
    });
  }

  return {
    /**
     * Legt jedem Konto eine Nachricht hin. Nur innerhalb einer Transaktion, zusammen mit dem, was
     * sie auslöst. Mit `late` steht sie nur in der App.
     */
    tell(userIds, { subject, body, late = false }) {
      for (const id of userIds) {
        const state = mail && !late && wants.get(id) ? "waiting" : "shown";
        insert.run(randomUUID(), id, subject, body, state, new Date().toISOString());
      }
    },

    of: (user) => ({
      list() {
        const known = consent.get(user.id);
        const asked = known && known.confirm_until > Date.now();
        return {
          mail: { available: mail !== null, state: known?.confirmed_at ? "on" : asked ? "asked" : "off" },
          operator: user.admin ? { limit: mail?.limit ?? null, sent: sentToday(), problem } : null,
          messages: mine.all(user.id, SHOWN),
        };
      },

      /** Schickt den Link zum Bestätigen. Sonst könnte jemand eine fremde Adresse eintragen. */
      async ask() {
        if (!mail) throw new Problem(409, "E-Mails sind hier nicht eingerichtet.");
        const known = consent.get(user.id);
        if (known?.confirmed_at) return;
        const now = Date.now();
        if (known && now - known.asked_at < AGAIN) {
          throw new Problem(429, "Die E-Mail ist schon unterwegs. Sieh auch im Spam-Ordner nach oder versuch es in fünf Minuten noch einmal.");
        }
        const code = newCode();
        db.prepare(`INSERT INTO mail_consents VALUES (:user, :stop, :hash, :until, :now, NULL) ON CONFLICT (user_id)
          DO UPDATE SET confirm_token_hash = :hash, confirm_until = :until, asked_at = :now`)
          .run({ user: user.id, stop: newCode(), hash: fingerprint(code), until: now + CONFIRM_SPAN, now });
        const site = new URL(mail.site).host;
        try {
          const sent = await sendMail(
            mail,
            {
              id: randomUUID(),
              to: user.email,
              subject: `E-Mails von ${site} bestätigen`,
              text: `Hallo,\n\nmit diesem Link schaltest du E-Mails von ${site} ein. Er gilt 24 Stunden:\n${mail.site}/#mail=${code}\n\nWar das nicht deine Absicht, musst du nichts tun. Dann kommt keine weitere E-Mail.`,
            },
            // Für Erinnerungen bleibt immer die Hälfte übrig.
            () => Boolean(active.get(user.id)) && spend(Math.ceil(mail.limit / 2)),
          );
          if (!sent) throw new Problem(429, "Heute gehen keine E-Mails mehr hinaus. Versuch es morgen noch einmal.");
        } catch (error) {
          if (error instanceof MailFailure && error.kind === "unclear") return;
          db.prepare("UPDATE mail_consents SET confirm_until = 0, asked_at = 0 WHERE user_id = ? AND confirmed_at IS NULL").run(user.id);
          if (!(error instanceof MailFailure)) throw error;
          if (error.kind === "access") trouble(error);
          throw new Problem(502, "Die E-Mail ließ sich nicht verschicken. Versuch es später noch einmal.");
        }
      },

      stop: () => off(user.id),
    }),

    /** Löst den Link aus der Bestätigung ein. */
    confirm(code) {
      const done = db.prepare(`UPDATE mail_consents SET confirmed_at = ?, confirm_token_hash = NULL, confirm_until = 0
        WHERE confirm_token_hash = ? AND confirm_until > ? AND user_id IN (SELECT id FROM users WHERE blocked = 0)`).run(new Date().toISOString(), fingerprint(code), Date.now());
      if (!done.changes) throw new Problem(410, "Dieser Link gilt nicht mehr. Fordere unter „Konto“ einen neuen an.");
    },

    /** Der Link aus jeder E-Mail, ohne Anmeldung. Ein zweites Mal schadet nicht. */
    stop(code) {
      const known = typeof code === "string" && byStop.get(code);
      if (known) off(known.user_id);
    },

    /** Aufgabe für `startJobs`: verschickt, was wartet, und räumt auf. */
    async deliver(signal) {
      db.prepare("UPDATE messages SET state = 'failed' WHERE state = 'waiting' AND created_at < ?").run(ago(FRESH));
      db.prepare("DELETE FROM messages WHERE created_at < ?").run(ago(KEPT));
      db.prepare("DELETE FROM _mail_days WHERE day < ?").run(ago(KEPT));
      if (!mail || Date.now() < pausedUntil) return;
      while (!signal.aborted && sentToday() < mail.limit) {
        const message = next.get(Date.now());
        if (!message) return;
        const stop = `${mail.site}/#stop=${message.stop_token}`;
        const claim = () =>
          inTransaction(db, () => {
            if (sentToday() >= mail.limit || !hand.run(message.id).changes) return false;
            return spend(mail.limit);
          });
        try {
          const text = `${message.body}\n\n--\nDu bekommst diese E-Mail, weil du sie auf ${mail.site} eingeschaltet hast.\nAbbestellen: ${stop}`;
          if (await sendMail(mail, { id: message.id, to: message.email, subject: message.subject, text, stop }, claim, signal)) {
            settle.run("sent", 0, message.id);
          }
          problem = null;
          failures = 0;
        } catch (error) {
          if (!(error instanceof MailFailure)) throw error;
          if (signal.aborted && error.kind === "access") return;
          if (error.kind === "never") settle.run("failed", 0, message.id);
          if (error.kind === "later") settle.run("waiting", Date.now() + PAUSE[1], message.id);
          if (error.kind !== "access") continue;
          // Nicht immer wieder anklopfen, sonst sperrt der Anbieter das Postfach.
          trouble(error);
          pausedUntil = Date.now() + PAUSE[Math.min(failures, PAUSE.length - 1)];
          failures += 1;
          return;
        }
      }
    },
  };
}
