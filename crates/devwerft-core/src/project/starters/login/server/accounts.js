// Konten und Anmeldung. Die Anmeldung steckt in einem Cookie, das Skripte nicht lesen können;
// in der Datenbank steht davon nur ein Fingerabdruck.
import { randomUUID } from "node:crypto";
import { text, yesNo } from "./check.js";
import { inTransaction } from "./db.js";
import { Problem } from "./http.js";
import { HOUR, fingerprint, newCode } from "./links.js";
import { checkPassword, hashPassword } from "./passwords.js";

const DAYS = 30;
const SPAN = DAYS * 24 * HOUR;
const RESET_SPAN = 24 * HOUR;
const WINDOW = 15 * 60 * 1000;
const MAX_TRIES = 10;
// Je Konto und Absender großzügiger, sonst könnten Fremde jemanden mit Absicht aussperren.
const MAX_TRIES_ACCOUNT = 50;
const MAX_ACCOUNTS = 20;
const MAX_BUCKETS = 10_000;
const SWEEP_INTERVAL = 60_000;
const MAX_SCRYPT = 4;
const MAX_SCRYPT_WAIT = 16;

let scryptRunning = 0;
const scryptQueue = [];

/** Begrenzt gleichzeitige Passwortberechnungen, damit Anfragen keinen Speicher fluten. */
async function withScrypt(work) {
  if (scryptRunning >= MAX_SCRYPT) {
    if (scryptQueue.length >= MAX_SCRYPT_WAIT) {
      throw new Problem(429, "Gerade sind zu viele Anmeldungen gleichzeitig. Bitte kurz warten.");
    }
    await new Promise((resolve) => scryptQueue.push(resolve));
  } else {
    scryptRunning += 1;
  }
  try {
    return await work();
  } finally {
    const next = scryptQueue.shift();
    if (next) {
      // Slot direkt an den geweckten Aufrufer übergeben, damit keine Race die Grenze sprengt.
      next();
    } else {
      scryptRunning -= 1;
    }
  }
}

const pairKey = (from, subject) => `${from ?? ""}\0${subject}`;

/**
 * Zählt Versuche je Schlüssel und bremst, wer zu viele macht. Gezählt wird vor der langsamen
 * Prüfung, sonst kämen viele gleichzeitige Versuche an der Bremse vorbei.
 */
function brake(max, limit = MAX_BUCKETS) {
  const seen = new Map();
  let nextSweep = Date.now() + SWEEP_INTERVAL;
  return {
    check(key) {
      const entry = seen.get(key);
      if (entry && entry.until > Date.now() && entry.count >= max) {
        throw new Problem(429, "Zu viele Versuche. Bitte warte eine Viertelstunde.");
      }
    },
    count(key) {
      const now = Date.now();
      if (now >= nextSweep || seen.size >= limit) {
        for (const [old, entry] of seen) if (entry.until <= now) seen.delete(old);
        nextSweep = now + SWEEP_INTERVAL;
      }
      let entry = seen.get(key);
      if (!entry || entry.until <= now) {
        if (seen.size >= limit) {
          const oldest = seen.keys().next().value;
          if (oldest !== undefined) seen.delete(oldest);
        }
        entry = { count: 0, until: now + WINDOW };
      } else {
        // Aktualisierte Einträge ans Ende rücken (LRU).
        seen.delete(key);
      }
      entry.count += 1;
      seen.set(key, entry);
    },
    forget: (key) => seen.delete(key),
  };
}

function readEmail(value) {
  const email = text(value, "Die E-Mail-Adresse", { max: 254, required: true }).toLowerCase();
  if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) throw new Problem(400, "Die E-Mail-Adresse ist ungültig.");
  return email;
}

function readPassword(value) {
  if (typeof value !== "string" || value.length < 10) {
    throw new Problem(400, "Das Passwort braucht mindestens 10 Zeichen.");
  }
  if (value.length > 200) throw new Problem(400, "Das Passwort ist zu lang, höchstens 200 Zeichen.");
  return value;
}

const shape = ({ id, email, admin }) => ({ id, email, admin: admin === 1 });

export function createAccounts(db, groups, { publicUrl, openSignUp }) {
  const byEmail = db.prepare("SELECT id, email, password_hash, admin FROM users WHERE email = ?");
  const byId = db.prepare("SELECT id, email, password_hash, admin FROM users WHERE id = ?");
  const bySession = db.prepare(
    "SELECT users.id, users.email, users.admin FROM sessions JOIN users ON users.id = sessions.user_id WHERE token_hash = ? AND expires_at > ? AND blocked = 0",
  );
  const activeSession = db.prepare(
    "SELECT 1 FROM sessions JOIN users ON users.id = sessions.user_id WHERE token_hash = ? AND users.id = ? AND expires_at > ? AND blocked = 0",
  );
  const insertUser = db.prepare("INSERT INTO users (id, email, password_hash, admin, created_at) VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING");
  const insertSession = db.prepare("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)");
  const isBlocked = db.prepare("SELECT blocked FROM users WHERE id = ?");
  const setBlocked = db.prepare("UPDATE users SET blocked = ? WHERE id = ?");
  const setPassword = db.prepare("UPDATE users SET password_hash = ? WHERE id = ?");
  const signOutAll = db.prepare("DELETE FROM sessions WHERE user_id = ?");
  const resetFor = db.prepare(`SELECT users.id, users.email, users.admin FROM password_resets
    JOIN users ON users.id = password_resets.user_id WHERE token_hash = ? AND expires_at > ?`);
  const forgetReset = db.prepare("DELETE FROM password_resets WHERE user_id = ?");
  const cookieName = publicUrl ? "__Host-session" : "session";
  const flags = `Path=/; HttpOnly; SameSite=Lax${publicUrl ? "; Secure" : ""}`;
  const logins = brake(MAX_TRIES);
  const accounts = brake(MAX_TRIES_ACCOUNT);
  const confirms = brake(MAX_TRIES_ACCOUNT);
  const signUps = brake(MAX_ACCOUNTS);
  // Damit ein unbekanntes Konto genauso lange braucht wie ein falsches Passwort.
  const nobody = hashPassword(randomUUID());

  /** Hinter einem vorgeschalteten Server steht der echte Absender in dessen Kopfzeile. */
  function sender(request) {
    const forwarded = publicUrl && request.headers["x-forwarded-for"];
    return forwarded ? forwarded.split(",").at(-1).trim() : request.socket.remoteAddress;
  }

  function token(request) {
    const start = `${cookieName}=`;
    const cookies = (request.headers.cookie ?? "").split("; ");
    return cookies.find((c) => c.startsWith(start))?.slice(start.length) ?? null;
  }

  /** Nach einer langsamen Passwortprüfung kann die Sitzung beendet oder das Konto gesperrt sein. */
  function stillActive(request, user) {
    const secret = token(request);
    if (!secret || !activeSession.get(fingerprint(secret), user.id, Date.now())) {
      throw new Problem(401, "Diese Anmeldung gilt nicht mehr. Melde dich neu an.");
    }
  }

  function signIn(context, user) {
    // Seit der Prüfung des Passworts kann das Konto gesperrt oder gelöscht worden sein.
    if (isBlocked.get(user.id)?.blocked !== 0) throw new Problem(403, "Dieses Konto ist gesperrt. Frag, wer die App betreibt.");
    db.prepare("DELETE FROM sessions WHERE expires_at <= ?").run(Date.now());
    const secret = newCode();
    insertSession.run(fingerprint(secret), user.id, Date.now() + SPAN);
    context.headers["set-cookie"] = `${cookieName}=${secret}; Max-Age=${SPAN / 1000}; ${flags}`;
    return { user: shape(user) };
  }

  /** Das erste Konto auf dem eigenen Rechner braucht keine Einladung. Im Netz wäre es sonst ein Wettlauf. */
  const isFirst = () => !publicUrl && !db.prepare("SELECT 1 FROM users LIMIT 1").get();

  function needsInvitation() {
    if (!openSignUp && !isFirst()) throw new Problem(403, "Neue Konten gibt es hier nur mit einem Einladungslink.");
  }

  function resetTarget(code) {
    const user = typeof code === "string" ? resetFor.get(fingerprint(code), Date.now()) : undefined;
    if (!user) throw new Problem(410, "Dieser Link gilt nicht mehr. Lass dir einen neuen geben.");
    return user;
  }

  /** Gilt ab sofort überall: Alle Geräte sind abgemeldet, offene Links verfallen. */
  function replacePassword(user, hash) {
    setPassword.run(hash, user.id);
    signOutAll.run(user.id);
    forgetReset.run(user.id);
  }

  function onlyAdmin(user) {
    if (!user.admin) throw new Problem(403, "Das darf nur, wer die App betreibt.");
  }

  /** Das Konto aus der Adresse, nur für den Betreiber. */
  function chosen({ user, params }) {
    onlyAdmin(user);
    const found = isBlocked.get(params.user);
    if (!found) throw new Problem(404, "Dieses Konto gibt es nicht.");
    return { id: params.user, blocked: found.blocked === 1 };
  }

  /** Alles, was dieses Konto eingetragen hat, in jeder Tabelle mit `created_by`. */
  function removeEntries(user) {
    const tables = db.prepare(`SELECT tables.name FROM sqlite_schema AS tables, pragma_table_info(tables.name) AS columns
      WHERE tables.type = 'table' AND columns.name = 'created_by'`).all();
    for (const { name } of tables) db.prepare(`DELETE FROM "${name.replaceAll('"', '""')}" WHERE created_by = ?`).run(user.id);
  }

  async function confirm(user, password, from) {
    const known = byId.get(user.id);
    const key = pairKey(from, user.id);
    confirms.check(key);
    confirms.count(key);
    if (
      !known ||
      typeof password !== "string" ||
      password.length > 200 ||
      !(await withScrypt(() => checkPassword(password, known.password_hash)))
    ) {
      throw new Problem(403, "Das Passwort stimmt nicht.");
    }
    confirms.forget(key);
  }

  return {
    whoIs(request) {
      const secret = token(request);
      return (secret && bySession.get(fingerprint(secret), Date.now())) || null;
    },

    /** Wer da ist und ob man sich hier ohne Einladung ein Konto anlegen kann. */
    me: ({ user }) => ({ user: user && shape(user), open: openSignUp || isFirst() }),

    async register(context) {
      const from = sender(context.request);
      signUps.check(from);
      const { invitation } = context.body;
      // Zuerst, damit Fremde nicht erfahren, wer schon ein Konto hat.
      if (invitation === undefined) needsInvitation();
      else groups.look(invitation);
      const email = readEmail(context.body.email);
      const password = readPassword(context.body.password);
      signUps.count(from);
      const hash = await withScrypt(() => hashPassword(password));
      const user = inTransaction(db, () => {
        // Inzwischen kann jemand schneller gewesen sein.
        if (invitation === undefined) needsInvitation();
        const operator = invitation === undefined ? isFirst() : !groups.look(invitation).group_id;
        const made = { id: randomUUID(), email, admin: Number(operator) };
        if (!insertUser.run(made.id, email, hash, made.admin, new Date().toISOString()).changes) {
          throw new Problem(409, "Mit dieser E-Mail-Adresse gibt es schon ein Konto.");
        }
        groups.welcome(made);
        if (invitation !== undefined) groups.accept(made, invitation);
        return made;
      });
      context.status = 201;
      return signIn(context, user);
    },

    async login(context) {
      const email = readEmail(context.body.email);
      const password = typeof context.body.password === "string" ? context.body.password.slice(0, 200) : "";
      const from = sender(context.request);
      const accountKey = pairKey(from, email);
      logins.check(from);
      accounts.check(accountKey);
      logins.count(from);
      accounts.count(accountKey);
      const user = byEmail.get(email);
      const stored = user?.password_hash ?? (await nobody);
      const right = await withScrypt(() => checkPassword(password, stored));
      if (!user || !right) throw new Problem(401, "E-Mail-Adresse oder Passwort stimmt nicht.");
      logins.forget(from);
      accounts.forget(accountKey);
      return signIn(context, user);
    },

    logout(context) {
      const secret = token(context.request);
      if (secret) db.prepare("DELETE FROM sessions WHERE token_hash = ?").run(fingerprint(secret));
      context.headers["set-cookie"] = `${cookieName}=; Max-Age=0; ${flags}`;
    },

    /** Meldet dabei alle anderen Geräte ab. */
    async changePassword(context) {
      await confirm(context.user, context.body.password, sender(context.request));
      const newPassword = readPassword(context.body.newPassword);
      const hash = await withScrypt(() => hashPassword(newPassword));
      inTransaction(db, () => {
        stillActive(context.request, context.user);
        replacePassword(context.user, hash);
      });
      return signIn(context, context.user);
    },

    /** Alle Konten, zum Sperren und für den Link zu einem neuen Passwort. */
    list({ user }) {
      onlyAdmin(user);
      const all = db.prepare("SELECT id, email, admin, blocked FROM users ORDER BY email").all();
      return all.map((account) => ({ ...shape(account), blocked: account.blocked === 1 }));
    },

    /** Meldet das Konto überall ab. Seine Einträge und Gruppen bleiben. */
    block(context) {
      const { id } = chosen(context);
      // So bleibt immer jemand, der die App betreibt.
      if (id === context.user.id) throw new Problem(409, "Dein eigenes Konto kannst du nicht sperren.");
      inTransaction(db, () => {
        setBlocked.run(1, id);
        signOutAll.run(id);
        forgetReset.run(id);
        groups.settle(id, true);
      });
    },

    unblock(context) {
      const { id } = chosen(context);
      inTransaction(db, () => {
        setBlocked.run(0, id);
        groups.settle(id, false);
      });
    },

    /** Der Link gilt einmal. Das alte Passwort bleibt gültig, bis er benutzt wird. */
    offerReset(context) {
      const { id, blocked } = chosen(context);
      if (blocked) throw new Problem(409, "Dieses Konto ist gesperrt. Gib es zuerst wieder frei.");
      const code = newCode();
      const until = Date.now() + RESET_SPAN;
      db.prepare("INSERT OR REPLACE INTO password_resets VALUES (?, ?, ?)").run(fingerprint(code), id, until);
      return { code, until };
    },

    async reset(context) {
      const { code } = context.body;
      resetTarget(code);
      const password = readPassword(context.body.password);
      const hash = await withScrypt(() => hashPassword(password));
      const user = inTransaction(db, () => {
        const found = resetTarget(code);
        replacePassword(found, hash);
        return found;
      });
      return signIn(context, user);
    },

    /**
     * Löscht das Konto samt eigenem Bereich. In Gruppen Eingetragenes bleibt dort, außer mit
     * `entries: true`.
     */
    async deleteAccount(context) {
      const everything = yesNo(context.body.entries, "Einträge in Gruppen");
      await confirm(context.user, context.body.password, sender(context.request));
      inTransaction(db, () => {
        stillActive(context.request, context.user);
        if (everything) removeEntries(context.user);
        groups.farewell(context.user);
        db.prepare("DELETE FROM users WHERE id = ?").run(context.user.id);
      });
      context.headers["set-cookie"] = `${cookieName}=; Max-Age=0; ${flags}`;
    },
  };
}
