-- Jedes Konto hat eine eigene Gruppe nur für sich (personal = 1). In sie kommt niemand dazu.
CREATE TABLE groups (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  personal INTEGER NOT NULL DEFAULT 0 CHECK (personal IN (0, 1)),
  created_at TEXT NOT NULL
) STRICT;

CREATE TABLE members (
  group_id TEXT NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  role TEXT NOT NULL CHECK (role IN ('owner', 'member')),
  joined_at TEXT NOT NULL,
  PRIMARY KEY (group_id, user_id)
) STRICT;

CREATE INDEX members_by_user ON members (user_id);

-- Je Gruppe gilt höchstens ein Link. Ohne Gruppe ist es die Einladung des Betreibers.
CREATE TABLE invitations (
  token_hash TEXT PRIMARY KEY,
  group_id TEXT UNIQUE REFERENCES groups (id) ON DELETE CASCADE,
  uses_left INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
) STRICT;
