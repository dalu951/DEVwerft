// Codes für Links, die jemand weitergibt. In der Datenbank steht nur ein Fingerabdruck. Auf der
// Seite stehen sie hinter dem `#`, dort landen sie in keinem Protokoll eines Servers.
import { createHash, randomBytes } from "node:crypto";

export const HOUR = 60 * 60 * 1000;

export const newCode = () => randomBytes(32).toString("base64url");
export const fingerprint = (code) => createHash("sha256").update(String(code)).digest("hex");
