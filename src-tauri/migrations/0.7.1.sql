CREATE TABLE account_sources (
  connection_id TEXT NOT NULL REFERENCES bank_connections(id) ON DELETE CASCADE,
  remote_id     TEXT NOT NULL,
  account_id    TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  name          TEXT,
  PRIMARY KEY (connection_id, remote_id)
);

INSERT INTO account_sources (connection_id, remote_id, account_id)
  SELECT connection_id, connection_ref, id FROM accounts
  WHERE connection_id IS NOT NULL AND connection_ref IS NOT NULL;

ALTER TABLE accounts DROP COLUMN connection_ref;
