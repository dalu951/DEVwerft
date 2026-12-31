// Hilft, wenn jemand sein Passwort vergessen hat: npm run new-password -- name@beispiel.de
// Setzt ein zufälliges Passwort und meldet alle Geräte dieses Kontos ab.
import { randomBytes } from "node:crypto";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { inTransaction, openDatabase } from "./db.js";
import { hashPassword } from "./passwords.js";

const email = (process.argv[2] ?? "").trim().toLowerCase();
const db = openDatabase(path.resolve(process.env.DATA_DIR || "data"), fileURLToPath(new URL("../migrations", import.meta.url)));
const user = db.prepare("SELECT id, blocked FROM users WHERE email = ?").get(email);
if (user) {
  const password = randomBytes(12).toString("base64url");
  const hash = await hashPassword(password);
  inTransaction(db, () => {
    db.prepare("UPDATE users SET password_hash = ? WHERE id = ?").run(hash, user.id);
    db.prepare("DELETE FROM sessions WHERE user_id = ?").run(user.id);
    db.prepare("DELETE FROM password_resets WHERE user_id = ?").run(user.id);
  });
  console.log(`Neues Passwort für ${email}: ${password}`);
  if (user.blocked) console.log("Das Konto ist gesperrt. Freigeben kann es, wer die App betreibt, unter „Konto“.");
} else {
  console.error(email ? `Es gibt kein Konto für ${email}.` : "Aufruf: npm run new-password -- name@beispiel.de");
  process.exitCode = 1;
}
db.close();
