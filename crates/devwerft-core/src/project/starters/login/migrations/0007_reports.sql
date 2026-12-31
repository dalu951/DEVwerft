-- Meldungen über „Etwas stimmt nicht“, bis DEVwerft sie abholt. user_id bleibt hier: Es begrenzt, wie viel
-- jemand schickt, und nimmt die Meldungen mit, wenn das Konto gelöscht wird.
CREATE TABLE _reports (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  text TEXT NOT NULL,
  page TEXT,
  at INTEGER NOT NULL
) STRICT;

CREATE INDEX _reports_by_user ON _reports (user_id, at);
