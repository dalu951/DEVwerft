// Ohne Angaben läuft das Produkt nur auf dem eigenen Rechner. Für andere erreichbar wird es
// nur mit einer https-Adresse, sonst könnten Passwörter unterwegs mitgelesen werden. Mit
// OPEN_SIGN_UP=yes legt sich jeder selbst ein Konto an, sonst braucht es eine Einladung.
import path from "node:path";
import { readMail } from "./mail.js";
import { readLimit } from "./storage.js";

const LOCAL = ["127.0.0.1", "localhost", "::1"];

export function readConfig(env) {
  const host = env.HOST || "127.0.0.1";
  const publicUrl = env.PUBLIC_URL || null;
  if (publicUrl && !(URL.canParse(publicUrl) && new URL(publicUrl).protocol === "https:")) {
    throw new Error("PUBLIC_URL muss mit https:// beginnen, sonst wären Passwörter mitlesbar.");
  }
  if (!LOCAL.includes(host) && !publicUrl) {
    throw new Error("Damit andere das Produkt erreichen, braucht es PUBLIC_URL mit der https-Adresse.");
  }
  return {
    host,
    port: Number(env.PORT || 3000),
    publicUrl,
    dataDir: path.resolve(env.DATA_DIR || "data"),
    openSignUp: env.OPEN_SIGN_UP === "yes",
    mail: readMail(env, publicUrl),
    filesLimit: readLimit(env),
  };
}
