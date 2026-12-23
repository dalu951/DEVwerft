// Konten und Anmeldung. Die Anmeldung steckt in einem Cookie, das Skripte nicht lesen können;
// in der Datenbank steht davon nur ein Fingerabdruck.
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { text } from "./check.js";
import { Problem } from "./http.js";
import { checkPassword, hashPassword } from "./passwords.js";

const DAYS = 30;
const SPAN = DAYS * 24 * 60 * 60 * 1000;
const WINDOW = 15 * 60 * 1000;
const MAX_TRIES = 10;
// Je Konto großzügiger, sonst könnten Fremde jemanden mit Absicht aussperren.
const MAX_TRIES_ACCOUNT = 50;
const MAX_ACCOUNTS = 20;

const fingerprint = (token) => createHash("sha256").update(token).digest("hex");

/**
 * Zählt Versuche je Schlüssel und bremst, wer zu viele macht. Gezählt wird vor der langsamen
 * Prüfung, sonst kämen viele gleichzeitige Versuche an der Bremse vorbei.
 */
function brake(max) {
  const seen = new Map();
  return {
    check(key) {
      const entry = seen.get(key);
      if (entry && entry.until > Date.now() && entry.count >= max) {
        throw new Problem(429, "Zu viele Versuche. Bitte warte eine Viertelstunde.");
      }
    },
    count(key) {
      const now = Date.now();
      for (const [old, entry] of seen) if (entry.until <= now) seen.delete(old);
      const entry = seen.get(key) ?? { count: 0, until: now + WINDOW };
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

export function createAccounts(db, { publicUrl }) {
  const byEmail = db.prepare("SELECT id, email, password_hash FROM users WHERE email = ?");
  const byId = db.prepare("SELECT id, email, password_hash FROM users WHERE id = ?");
  const bySession = db.prepare(
    "SELECT users.id, users.email FROM sessions JOIN users ON users.id = sessions.user_id WHERE token_hash = ? AND expires_at > ?",
  );
  const insertUser = db.prepare("INSERT INTO users (id, email, password_hash, created_at) VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING");
  const insertSession = db.prepare("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)");
  const cookieName = publicUrl ? "__Host-session" : "session";
  const flags = `Path=/; HttpOnly; SameSite=Lax${publicUrl ? "; Secure" : ""}`;
  const logins = brake(MAX_TRIES);
  const accounts = brake(MAX_TRIES_ACCOUNT);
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

  function signIn(context, user) {
    db.prepare("DELETE FROM sessions WHERE expires_at <= ?").run(Date.now());
    const secret = randomBytes(32).toString("base64url");
    insertSession.run(fingerprint(secret), user.id, Date.now() + SPAN);
    context.headers["set-cookie"] = `${cookieName}=${secret}; Max-Age=${SPAN / 1000}; ${flags}`;
    return { user: { id: user.id, email: user.email } };
  }

  async function confirm(user, password) {
    const known = byId.get(user.id);
    accounts.check(user.email);
    accounts.count(user.email);
    if (!known || typeof password !== "string" || !(await checkPassword(password, known.password_hash))) {
      throw new Problem(403, "Das Passwort stimmt nicht.");
    }
    accounts.forget(user.email);
  }

  return {
    whoIs(request) {
      const secret = token(request);
      return (secret && bySession.get(fingerprint(secret), Date.now())) || null;
    },

    async register(context) {
      const from = sender(context.request);
      signUps.check(from);
      const email = readEmail(context.body.email);
      const password = readPassword(context.body.password);
      signUps.count(from);
      const user = { id: randomUUID(), email };
      const hash = await hashPassword(password);
      if (!insertUser.run(user.id, email, hash, new Date().toISOString()).changes) {
        throw new Problem(409, "Mit dieser E-Mail-Adresse gibt es schon ein Konto.");
      }
      context.status = 201;
      return signIn(context, user);
    },

    async login(context) {
      const email = readEmail(context.body.email);
      const password = typeof context.body.password === "string" ? context.body.password.slice(0, 200) : "";
      const from = sender(context.request);
      logins.check(from);
      accounts.check(email);
      logins.count(from);
      accounts.count(email);
      const user = byEmail.get(email);
      const right = await checkPassword(password, user?.password_hash ?? (await nobody));
      if (!user || !right) throw new Problem(401, "E-Mail-Adresse oder Passwort stimmt nicht.");
      logins.forget(from);
      accounts.forget(email);
      return signIn(context, user);
    },

    logout(context) {
      const secret = token(context.request);
      if (secret) db.prepare("DELETE FROM sessions WHERE token_hash = ?").run(fingerprint(secret));
      context.headers["set-cookie"] = `${cookieName}=; Max-Age=0; ${flags}`;
    },

    /** Meldet dabei alle anderen Geräte ab. */
    async changePassword(context) {
      await confirm(context.user, context.body.password);
      const hash = await hashPassword(readPassword(context.body.newPassword));
      db.prepare("UPDATE users SET password_hash = ? WHERE id = ?").run(hash, context.user.id);
      db.prepare("DELETE FROM sessions WHERE user_id = ?").run(context.user.id);
      return signIn(context, context.user);
    },

    /** Löscht das Konto samt allem, was dazugehört (ON DELETE CASCADE). */
    async deleteAccount(context) {
      await confirm(context.user, context.body.password);
      db.prepare("DELETE FROM users WHERE id = ?").run(context.user.id);
      context.headers["set-cookie"] = `${cookieName}=; Max-Age=0; ${flags}`;
    },
  };
}
