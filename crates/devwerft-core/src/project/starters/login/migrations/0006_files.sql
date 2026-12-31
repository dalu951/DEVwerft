-- Fotos und Dateien an Einträgen. Ihr Inhalt liegt in data/files/ unter der Kennung.
CREATE TABLE files (
  id TEXT PRIMARY KEY,
  entry_id TEXT NOT NULL REFERENCES entries (id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  -- Die geprüfte Art, etwa jpg oder pdf.
  kind TEXT NOT NULL,
  bytes INTEGER NOT NULL,
  created_at TEXT NOT NULL,
  created_by TEXT REFERENCES users (id) ON DELETE SET NULL
) STRICT;

CREATE INDEX files_by_entry ON files (entry_id);
CREATE INDEX files_by_creator ON files (created_by);

-- Was gelöscht ist und dessen Inhalt noch weg muss. Das merkt sich die Datenbank bei jedem Löschen selbst,
-- auch wenn der Eintrag, die Gruppe oder das Konto verschwindet.
CREATE TABLE _files_gone (id TEXT PRIMARY KEY) STRICT;

CREATE TRIGGER files_gone AFTER DELETE ON files BEGIN
  INSERT OR IGNORE INTO _files_gone VALUES (OLD.id);
END;
