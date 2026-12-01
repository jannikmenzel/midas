CREATE TABLE bank_connections (
  id            TEXT PRIMARY KEY,
  kind          TEXT NOT NULL CHECK (kind IN ('fints', 'enable')),
  name          TEXT NOT NULL,
  blz           TEXT,
  user_id       TEXT,
  last_sync_at  TEXT,
  last_error    TEXT,
  created_at    TEXT NOT NULL
);

ALTER TABLE accounts ADD COLUMN connection_id TEXT REFERENCES bank_connections(id) ON DELETE SET NULL;
