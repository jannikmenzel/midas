ALTER TABLE transactions ADD COLUMN mirror INTEGER NOT NULL DEFAULT 0;

UPDATE transactions SET mirror = 1
  WHERE source = 'manual'
    AND transfer_peer_id IS NOT NULL
    AND created_at = (SELECT p.created_at FROM transactions p WHERE p.id = transactions.transfer_peer_id);

ALTER TABLE accounts ADD COLUMN fints_fetched_at TEXT;

UPDATE accounts SET fints_fetched_at = (SELECT max(t.created_at) FROM transactions t WHERE t.account_id = accounts.id AND t.source = 'fints')
  WHERE EXISTS (SELECT 1 FROM transactions t WHERE t.account_id = accounts.id AND t.source = 'fints');
