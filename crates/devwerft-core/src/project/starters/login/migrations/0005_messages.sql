-- Woran die App erinnern soll. Ist die Zeit da, wird daraus je Mitglied eine Nachricht.
CREATE TABLE reminders (
  entry_id TEXT PRIMARY KEY REFERENCES entries (id) ON DELETE CASCADE,
  remind_at INTEGER NOT NULL
) STRICT;

CREATE INDEX reminders_by_time ON reminders (remind_at);

-- Nachrichten an ein Konto. shown: nur in der App, waiting: soll als E-Mail hinaus, handed: dem
-- Mailserver übergeben, aber noch nicht bestätigt, sent: angenommen, failed: abgelehnt oder zu alt.
CREATE TABLE messages (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
  subject TEXT NOT NULL,
  body TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('shown', 'waiting', 'handed', 'sent', 'failed')),
  next_at INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
) STRICT;

CREATE INDEX messages_by_user ON messages (user_id, created_at);
CREATE INDEX messages_by_state ON messages (state, next_at);

-- Wer E-Mails möchte. Erst mit confirmed_at gehört die Adresse nachweislich zum Konto. Der Code zum
-- Abbestellen steht lesbar da, weil er in jede E-Mail kommt. Mehr als abbestellen kann er nicht.
CREATE TABLE mail_consents (
  user_id TEXT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
  stop_token TEXT NOT NULL UNIQUE,
  confirm_token_hash TEXT UNIQUE,
  confirm_until INTEGER NOT NULL DEFAULT 0,
  asked_at INTEGER NOT NULL DEFAULT 0,
  confirmed_at TEXT
) STRICT;

-- Wie viele E-Mails an einem Tag hinausgingen, für die Obergrenze.
CREATE TABLE _mail_days (
  day TEXT PRIMARY KEY,
  sent INTEGER NOT NULL
) STRICT;
