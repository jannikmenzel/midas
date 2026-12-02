CREATE TABLE account_history (
  account_id         TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  date               TEXT NOT NULL,
  value_cents        INTEGER NOT NULL,
  contribution_cents INTEGER NOT NULL,
  PRIMARY KEY (account_id, date)
);

CREATE TABLE benchmark_values (
  benchmark    TEXT NOT NULL,
  date         TEXT NOT NULL,
  value_micros INTEGER NOT NULL,
  PRIMARY KEY (benchmark, date)
);
