CREATE TABLE connections (
  id            TEXT PRIMARY KEY,
  kind          TEXT NOT NULL CHECK (kind IN ('fints', 'enable', 'wealthfolio')),
  name          TEXT NOT NULL,
  blz           TEXT,
  user_id       TEXT,
  url           TEXT,
  last_sync_at  TEXT,
  last_error    TEXT,
  created_at    TEXT NOT NULL
);

CREATE TEMP TABLE account_links AS SELECT id, connection_id FROM accounts WHERE connection_id IS NOT NULL;

INSERT INTO connections (id, kind, name, blz, user_id, last_sync_at, last_error, created_at)
  SELECT id, kind, name, blz, user_id, last_sync_at, last_error, created_at FROM bank_connections;

DROP TABLE bank_connections;

ALTER TABLE connections RENAME TO bank_connections;

ALTER TABLE accounts ADD COLUMN connection_ref TEXT;

UPDATE accounts SET connection_id = (SELECT l.connection_id FROM account_links l WHERE l.id = accounts.id)
  WHERE id IN (SELECT id FROM account_links);

DROP TABLE account_links;
