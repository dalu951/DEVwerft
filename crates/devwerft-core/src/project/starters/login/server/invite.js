// Lädt zum ersten Konto auf dem Server ein: npm run invite
// Der Link gilt 24 Stunden und für ein Konto. Dieses darf anderen neue Passwörter ermöglichen.
import { fileURLToPath } from "node:url";
import { readConfig } from "./config.js";
import { openDatabase } from "./db.js";
import { inviteOperator } from "./groups.js";

const { publicUrl, port, dataDir } = readConfig(process.env);
const db = openDatabase(dataDir, fileURLToPath(new URL("../migrations", import.meta.url)));
const address = publicUrl?.replace(/\/+$/, "") ?? `http://localhost:${port}`;
console.log(`Diesen Link öffnen, er gilt 24 Stunden und für ein Konto:\n${address}/#invite=${inviteOperator(db)}`);
db.close();
