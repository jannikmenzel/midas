ALTER TABLE transactions ADD COLUMN mirror INTEGER NOT NULL DEFAULT 0;

UPDATE transactions SET mirror = 1
  WHERE source = 'manual'
    AND transfer_peer_id IS NOT NULL
    AND created_at = (SELECT p.created_at FROM transactions p WHERE p.id = transactions.transfer_peer_id);
