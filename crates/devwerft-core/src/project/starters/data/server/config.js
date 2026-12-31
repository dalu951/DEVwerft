// Dieses Produkt hat keine Anmeldung. Deshalb antwortet es nur dem eigenen Rechner. Soll es
// ins Netz, muss zuerst eine Anmeldung hinein, nicht diese Prüfung heraus.
import path from "node:path";
import { readLimit } from "./storage.js";

const LOCAL = ["127.0.0.1", "localhost", "::1"];

export function readConfig(env) {
  const host = env.HOST || "127.0.0.1";
  if (!LOCAL.includes(host) || env.PUBLIC_URL) {
    throw new Error("Dieses Produkt hat keine Anmeldung und läuft deshalb nur auf dem eigenen Rechner.");
  }
  return {
    host,
    port: Number(env.PORT || 3000),
    publicUrl: null,
    dataDir: path.resolve(env.DATA_DIR || "data"),
    filesLimit: readLimit(env),
  };
}
