// Verbindet Seite, Adressen und Datenbank.
import { fileURLToPath } from "node:url";
import { tableRows, text, yesNo } from "./check.js";
import { openDatabase } from "./db.js";
import { entryStore } from "./entries.js";
import { Problem, createApp } from "./http.js";

const at = (place) => fileURLToPath(new URL(place, import.meta.url));

export async function startApp({ port, host, dataDir }) {
  const db = openDatabase(dataDir, at("../migrations"));
  const entries = entryStore(db);
  const app = createApp({ folders: { "/": at("../public"), "/design/": at("../design") } });

  const input = (body) => ({
    title: text(body.title, "Der Titel", { max: 200, required: true }),
    note: text(body.note, "Die Notiz", { max: 5000 }),
    done: yesNo(body.done, "Erledigt"),
  });
  const found = (entry) => {
    if (!entry) throw new Problem(404, "Diesen Eintrag gibt es nicht.");
    return entry;
  };

  app.get("/api/entries", () => entries.list());
  app.get("/api/entries/:id", ({ params }) => found(entries.get(params.id)));
  app.post("/api/entries", (context) => {
    context.status = 201;
    return entries.add(input(context.body));
  });
  // Eine ganze Tabelle: alles oder nichts. Mit `check` nur die Fehler je Zeile.
  app.post("/api/entries/import", ({ body }) => {
    const { items, problems } = tableRows(body, input);
    return body.check === true ? { problems } : { added: entries.addAll(items) };
  });
  app.put("/api/entries/:id", ({ params, body }) => found(entries.change(params.id, input(body))));
  app.delete("/api/entries/:id", ({ params }) => {
    found(entries.remove(params.id));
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
