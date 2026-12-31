-- Rechte in Gruppen: 'owner' verwaltet, 'member' trägt ein, 'reader' liest nur mit.
CREATE TABLE members_new (
  group_id TEXT NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK (role IN ('owner', 'member', 'reader')),
  joined_at TEXT NOT NULL,
  PRIMARY KEY (group_id, user_id)
) STRICT;
INSERT INTO members_new SELECT group_id, user_id, role, joined_at FROM members;
DROP TABLE members;
ALTER TABLE members_new RENAME TO members;
CREATE INDEX members_by_user ON members (user_id);

-- Was darf, wer mit diesem Link in die Gruppe kommt?
ALTER TABLE invitations ADD COLUMN role TEXT NOT NULL DEFAULT 'member' CHECK (role IN ('member', 'reader'));

-- Gesperrte Konten bleiben samt Einträgen erhalten, nur hinein kommt damit niemand.
ALTER TABLE users ADD COLUMN blocked INTEGER NOT NULL DEFAULT 0 CHECK (blocked IN (0, 1));

-- Wer etwas eingetragen hat. So nimmt es mit, wer sein Konto löscht. Bei Älterem ist es unbekannt.
ALTER TABLE entries ADD COLUMN created_by TEXT REFERENCES users (id) ON DELETE SET NULL;
CREATE INDEX entries_by_creator ON entries (created_by);
