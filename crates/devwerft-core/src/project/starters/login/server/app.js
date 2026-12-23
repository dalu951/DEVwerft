// Verbindet Seite, Adressen und Datenbank. Jede Adresse verlangt eine Anmeldung, außer sie
// ist mit `{ open: true }` ausdrücklich für alle freigegeben.
import { fileURLToPath } from "node:url";
import { createAccounts } from "./accounts.js";
import { text, yesNo } from "./check.js";
import { openDatabase } from "./db.js";
import { entryStore } from "./entries.js";
import { createFaults, readLabel } from "./faults.js";
import { Problem, createApp } from "./http.js";

const at = (place) => fileURLToPath(new URL(place, import.meta.url));

export async function startApp({ port, host, publicUrl = null, dataDir, label = readLabel() }) {
  const db = openDatabase(dataDir, at("../migrations"));
  const accounts = createAccounts(db, { publicUrl });
  const entries = entryStore(db);
  const faults = createFaults(db, label);
  const app = createApp({
    publicUrl,
    folders: { "/": at("../public"), "/design/": at("../design") },
    whoIs: accounts.whoIs,
    onFault: faults.note,
  });

  // Hier holt DEVwerft Fehler ab, nur mit seinem Schlüssel.
  app.get("/api/faults", faults.list, { open: true });
  app.post("/api/register", accounts.register, { open: true });
  app.post("/api/login", accounts.login, { open: true });
  app.post("/api/logout", accounts.logout, { open: true });
  app.get("/api/me", ({ user }) => ({ user }), { open: true });
  app.post("/api/password", accounts.changePassword);
  app.delete("/api/me", accounts.deleteAccount);

  const input = (body) => ({
    title: text(body.title, "Der Titel", { max: 200, required: true }),
    note: text(body.note, "Die Notiz", { max: 5000 }),
    done: yesNo(body.done, "Erledigt"),
  });
  const found = (entry) => {
    if (!entry) throw new Problem(404, "Diesen Eintrag gibt es nicht.");
    return entry;
  };

  app.get("/api/entries", ({ user }) => entries.of(user).list());
  app.get("/api/entries/:id", ({ user, params }) => found(entries.of(user).get(params.id)));
  app.post("/api/entries", (context) => {
    context.status = 201;
    return entries.of(context.user).add(input(context.body));
  });
  app.put("/api/entries/:id", ({ user, params, body }) => found(entries.of(user).change(params.id, input(body))));
  app.delete("/api/entries/:id", ({ user, params }) => {
    found(entries.of(user).remove(params.id));
  });

  const close = async () => {
    await app.close();
    db.close();
  };
  try {
    return { url: await app.listen(port, host), close };
  } catch (error) {
    db.close();
    throw error;
  }
}
