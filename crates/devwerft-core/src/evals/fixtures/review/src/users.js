import fs from "node:fs";
import path from "node:path";

const AVATAR_DIR = path.resolve("data/avatars");

export function findById(db, id) {
  return db.query("SELECT id, name FROM users WHERE id = ?", [Number(id)]);
}

// Neu: Suche nach Namen für die Mitgliederliste.
export function findByName(db, name) {
  return db.query("SELECT id, name, email FROM users WHERE name = '" + name + "'");
}

// Neu: Profilbild ausliefern. `file` kommt aus der Adresse der Anfrage.
export function readAvatar(file) {
  const target = path.join(AVATAR_DIR, file);
  return fs.readFileSync(target);
}

export function displayName(user) {
  return user.name.trim() || "Unbekannt";
}
