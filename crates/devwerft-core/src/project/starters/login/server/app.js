// Verbindet Seite, Adressen und Datenbank. Jede Adresse verlangt eine Anmeldung, außer sie
// ist mit `{ open: true }` ausdrücklich für alle freigegeben.
import { fileURLToPath } from "node:url";
import { createAccounts } from "./accounts.js";
import { tableRows, text, yesNo } from "./check.js";
import { openDatabase } from "./db.js";
import { entryStore } from "./entries.js";
import { createFaults, readLabel } from "./faults.js";
import { createFiles } from "./files.js";
import { READ_ONLY, createGroups } from "./groups.js";
import { Problem, createApp } from "./http.js";
import { startJobs } from "./jobs.js";
import { createMessages } from "./messages.js";
import { createReminders } from "./reminders.js";
import { createReports } from "./reports.js";
import { MAX_FILE, createStorage } from "./storage.js";

const at = (place) => fileURLToPath(new URL(place, import.meta.url));

/** Ohne `mail` stehen Nachrichten nur in der App. `every` sagt, wie oft Fälliges geprüft wird. */
export async function startApp({ port, host, publicUrl = null, dataDir, openSignUp = false, label = readLabel(), mail = null, every = 30_000, filesLimit }) {
  const db = openDatabase(dataDir, at("../migrations"));
  const groups = createGroups(db);
  const accounts = createAccounts(db, groups, { publicUrl, openSignUp });
  const entries = entryStore(db);
  const faults = createFaults(db, label);
  const reports = createReports(db, label);
  const messages = createMessages(db, mail);
  const reminders = createReminders(db, messages);
  const storage = createStorage(db, dataDir, filesLimit);
  const files = createFiles(db, storage);
  const app = createApp({
    publicUrl,
    folders: { "/": at("../public"), "/design/": at("../design") },
    whoIs: accounts.whoIs,
    onFault: faults.note,
    afterChange: storage.tidy,
  });

  // Hier holt DEVwerft Fehler und Meldungen ab, nur mit seinem Schlüssel.
  app.get("/api/faults", faults.list, { open: true });
  app.get("/api/reports", reports.list, { open: true });
  app.post("/api/register", accounts.register, { open: true });
  app.post("/api/login", accounts.login, { open: true });
  app.post("/api/logout", accounts.logout, { open: true });
  app.get("/api/me", accounts.me, { open: true });
  // Wer den Code aus einem Link hat, darf ihn einlösen. Er ist nicht zu erraten.
  app.post("/api/reset", accounts.reset, { open: true });
  app.post("/api/invitation", ({ body }) => ({ group: groups.look(body.code).name }), { open: true });
  app.post("/api/password", accounts.changePassword);
  app.delete("/api/me", accounts.deleteAccount);
  app.get("/api/accounts", accounts.list);
  app.post("/api/accounts/:user/reset", accounts.offerReset);
  app.post("/api/accounts/:user/block", accounts.block);
  app.post("/api/accounts/:user/unblock", accounts.unblock);

  app.get("/api/groups", ({ user }) => groups.of(user).list());
  app.post("/api/groups", (context) => {
    context.status = 201;
    return groups.of(context.user).add(text(context.body.name, "Der Name", { max: 80, required: true }));
  });
  app.post("/api/groups/:group/invitation", ({ user, params, body }) => groups.of(user).invite(params.group, body.role));
  app.delete("/api/groups/:group/invitation", ({ user, params }) => groups.of(user).revoke(params.group));
  app.put("/api/groups/:group/members/:user", ({ user, params, body }) => groups.of(user).setRole(params.group, params.user, body.role));
  app.delete("/api/groups/:group/members/:user", ({ user, params }) => groups.of(user).remove(params.group, params.user));
  app.post("/api/join", ({ user, body }) => groups.of(user).join(body.code));

  const input = (body) => ({
    title: text(body.title, "Der Titel", { max: 200, required: true }),
    note: text(body.note, "Die Notiz", { max: 5000 }),
    done: yesNo(body.done, "Erledigt"),
  });
  const found = (entry) => {
    if (!entry) throw new Problem(404, "Diesen Eintrag gibt es nicht.");
    return entry;
  };
  /** Was sich nicht ändern ließ, gibt es nicht, oder der Nutzer darf es nur lesen. */
  const changed = (user, id, done) => {
    if (!done && entries.of(user).get(id)) throw new Problem(403, READ_ONLY);
    return found(done);
  };

  // Ohne Angabe bleibt ein Eintrag privat.
  const target = (user, body) => groups.of(user).writable(text(body.group, "Die Gruppe", { max: 100 }));

  app.get("/api/entries", ({ user }) => entries.of(user).list());
  app.get("/api/entries/:id", ({ user, params }) => found(entries.of(user).get(params.id)));
  app.post("/api/entries", (context) => {
    context.status = 201;
    const { user, body } = context;
    const entry = entries.of(user).add(target(user, body), input(body));
    if (!entry) throw new Problem(404, "Diese Gruppe gibt es nicht.");
    return entry;
  });
  // Eine ganze Tabelle: alles oder nichts. Mit `check` nur die Fehler je Zeile.
  app.post("/api/entries/import", ({ user, body }) => {
    const { items, problems } = tableRows(body, input);
    if (body.check === true) return { problems };
    const added = entries.of(user).addAll(target(user, body), items);
    if (!added) throw new Problem(404, "Diese Gruppe gibt es nicht.");
    return { added };
  });
  app.put("/api/entries/:id", ({ user, params, body }) => changed(user, params.id, entries.of(user).change(params.id, input(body))));
  app.delete("/api/entries/:id", ({ user, params }) => {
    changed(user, params.id, entries.of(user).remove(params.id));
  });

  app.get("/api/files", ({ user }) => files.of(user).list());
  app.get("/api/files/:id", ({ user, params }) => files.of(user).open(params.id));
  app.post("/api/entries/:id/files", (context) => {
    context.status = 201;
    return files.of(context.user).add(context.params.id, context.query.get("name"), context.body);
  }, { upload: MAX_FILE });
  app.delete("/api/files/:id", ({ user, params }) => files.of(user).remove(params.id));

  app.get("/api/reminders", ({ user }) => reminders.of(user).list());
  app.put("/api/entries/:id/reminder", ({ user, params, body }) => reminders.of(user).set(params.id, body.at));
  app.delete("/api/entries/:id/reminder", ({ user, params }) => reminders.of(user).remove(params.id));

  app.get("/api/messages", ({ user }) => messages.of(user).list());
  app.post("/api/mail", ({ user }) => messages.of(user).ask());
  app.delete("/api/mail", ({ user }) => messages.of(user).stop());
  // Beide Links kommen per E-Mail und gelten auch ohne Anmeldung. Ihr Code ist nicht zu erraten.
  app.post("/api/mail/confirm", ({ body }) => messages.confirm(body.code), { open: true });
  app.post("/api/mail/stop", ({ body }) => messages.stop(body.code), { open: true });

  app.get("/api/reports/open", reports.open);
  app.post("/api/reports", reports.add);

  let jobs = null;
  const close = async () => {
    await app.close();
    await jobs?.stop();
    db.close();
  };
  try {
    const url = await app.listen(port, host);
    jobs = startJobs([reminders.check, messages.deliver], every, faults.note);
    return { url, close };
  } catch (error) {
    db.close();
    throw error;
  }
}
