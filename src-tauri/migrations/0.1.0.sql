CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE accounts (
  id                    TEXT PRIMARY KEY,
  name                  TEXT NOT NULL,
  kind                  TEXT NOT NULL CHECK (kind IN ('checking', 'savings', 'credit_card', 'cash', 'depot', 'crypto', 'loan', 'property', 'vehicle', 'other')),
  institution           TEXT,
  iban                  TEXT,
  currency              TEXT NOT NULL DEFAULT 'EUR',
  opening_balance_cents INTEGER NOT NULL DEFAULT 0,
  color                 TEXT NOT NULL DEFAULT '#7d879c',
  in_net_worth          INTEGER NOT NULL DEFAULT 1,
  archived              INTEGER NOT NULL DEFAULT 0,
  sort                  INTEGER NOT NULL DEFAULT 0,
  created_at            TEXT NOT NULL
);

CREATE TABLE categories (
  id        TEXT PRIMARY KEY,
  parent_id TEXT REFERENCES categories(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  kind      TEXT NOT NULL CHECK (kind IN ('expense', 'income', 'transfer')),
  color     TEXT NOT NULL,
  sort      INTEGER NOT NULL DEFAULT 0,
  builtin   INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE contracts (
  id                 TEXT PRIMARY KEY,
  name               TEXT NOT NULL,
  category_id        TEXT REFERENCES categories(id) ON DELETE SET NULL,
  account_id         TEXT REFERENCES accounts(id) ON DELETE SET NULL,
  amount_cents       INTEGER NOT NULL,
  currency           TEXT NOT NULL DEFAULT 'EUR',
  frequency          TEXT NOT NULL CHECK (frequency IN ('weekly', 'biweekly', 'monthly', 'quarterly', 'half_yearly', 'yearly', 'custom')),
  interval_days      INTEGER,
  first_due          TEXT NOT NULL,
  start_date         TEXT,
  min_term_months    INTEGER,
  renewal_months     INTEGER,
  notice_value       INTEGER,
  notice_unit        TEXT CHECK (notice_unit IN ('days', 'weeks', 'months')),
  status             TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'paused', 'cancelled')),
  end_date           TEXT,
  contract_number    TEXT,
  customer_number    TEXT,
  match_counterparty TEXT,
  note               TEXT,
  created_at         TEXT NOT NULL,
  updated_at         TEXT NOT NULL
);

CREATE TABLE imports (
  id         TEXT PRIMARY KEY,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  source     TEXT NOT NULL,
  file_name  TEXT,
  imported   INTEGER NOT NULL DEFAULT 0,
  duplicates INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
);

CREATE TABLE transactions (
  id                TEXT PRIMARY KEY,
  account_id        TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  date              TEXT NOT NULL,
  value_date        TEXT,
  amount_cents      INTEGER NOT NULL,
  currency          TEXT NOT NULL DEFAULT 'EUR',
  counterparty      TEXT,
  counterparty_iban TEXT,
  purpose           TEXT,
  note              TEXT,
  category_id       TEXT REFERENCES categories(id) ON DELETE SET NULL,
  category_locked   INTEGER NOT NULL DEFAULT 0,
  contract_id       TEXT REFERENCES contracts(id) ON DELETE SET NULL,
  transfer_peer_id  TEXT REFERENCES transactions(id) ON DELETE SET NULL,
  status            TEXT NOT NULL DEFAULT 'booked' CHECK (status IN ('booked', 'pending')),
  source            TEXT NOT NULL DEFAULT 'manual',
  external_id       TEXT,
  import_id         TEXT REFERENCES imports(id) ON DELETE SET NULL,
  created_at        TEXT NOT NULL,
  updated_at        TEXT NOT NULL
);

CREATE INDEX transactions_date ON transactions(date);
CREATE INDEX transactions_account ON transactions(account_id, date);
CREATE INDEX transactions_category ON transactions(category_id);
CREATE INDEX transactions_contract ON transactions(contract_id);
CREATE UNIQUE INDEX transactions_external ON transactions(account_id, source, external_id) WHERE external_id IS NOT NULL;

CREATE TABLE rules (
  id                 TEXT PRIMARY KEY,
  name               TEXT NOT NULL,
  enabled            INTEGER NOT NULL DEFAULT 1,
  sort               INTEGER NOT NULL DEFAULT 0,
  match_counterparty TEXT,
  match_purpose      TEXT,
  match_iban         TEXT,
  match_account_id   TEXT REFERENCES accounts(id) ON DELETE CASCADE,
  direction          TEXT NOT NULL DEFAULT 'any' CHECK (direction IN ('any', 'in', 'out')),
  min_cents          INTEGER,
  max_cents          INTEGER,
  set_category_id    TEXT REFERENCES categories(id) ON DELETE SET NULL,
  set_contract_id    TEXT REFERENCES contracts(id) ON DELETE SET NULL,
  created_at         TEXT NOT NULL
);

CREATE TABLE securities (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  isin       TEXT UNIQUE,
  symbol     TEXT,
  kind       TEXT NOT NULL CHECK (kind IN ('stock', 'etf', 'fund', 'bond', 'crypto', 'commodity', 'other')),
  currency   TEXT NOT NULL DEFAULT 'EUR',
  created_at TEXT NOT NULL
);

CREATE TABLE trades (
  id           TEXT PRIMARY KEY,
  account_id   TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  security_id  TEXT NOT NULL REFERENCES securities(id) ON DELETE CASCADE,
  date         TEXT NOT NULL,
  kind         TEXT NOT NULL CHECK (kind IN ('buy', 'sell', 'dividend', 'split')),
  quantity     INTEGER NOT NULL DEFAULT 0,
  price_micros INTEGER NOT NULL DEFAULT 0,
  amount_cents INTEGER NOT NULL DEFAULT 0,
  fees_cents   INTEGER NOT NULL DEFAULT 0,
  taxes_cents  INTEGER NOT NULL DEFAULT 0,
  note         TEXT,
  source       TEXT NOT NULL DEFAULT 'manual',
  external_id  TEXT,
  created_at   TEXT NOT NULL
);
CREATE INDEX trades_security ON trades(security_id, date);

CREATE TABLE prices (
  security_id  TEXT NOT NULL REFERENCES securities(id) ON DELETE CASCADE,
  date         TEXT NOT NULL,
  price_micros INTEGER NOT NULL,
  source       TEXT NOT NULL DEFAULT 'manual',
  PRIMARY KEY (security_id, date)
);

CREATE TABLE valuations (
  id          TEXT PRIMARY KEY,
  account_id  TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  date        TEXT NOT NULL,
  value_cents INTEGER NOT NULL,
  note        TEXT
);
CREATE INDEX valuations_account ON valuations(account_id, date);

INSERT INTO categories (id, parent_id, name, kind, color, sort, builtin) VALUES
  ('housing', NULL, 'Housing', 'expense', '#8a6a4f', 1, 1),
  ('rent', 'housing', 'Rent', 'expense', '#8a6a4f', 1, 1),
  ('utilities', 'housing', 'Energy & utilities', 'expense', '#8a6a4f', 2, 1),
  ('internet-phone', 'housing', 'Internet & phone', 'expense', '#8a6a4f', 3, 1),
  ('household', 'housing', 'Household & furnishing', 'expense', '#8a6a4f', 4, 1),
  ('food', NULL, 'Food & drink', 'expense', '#c27c3a', 2, 1),
  ('groceries', 'food', 'Groceries', 'expense', '#c27c3a', 1, 1),
  ('dining', 'food', 'Restaurants & cafés', 'expense', '#c27c3a', 2, 1),
  ('delivery', 'food', 'Delivery', 'expense', '#c27c3a', 3, 1),
  ('mobility', NULL, 'Mobility', 'expense', '#4f7a8a', 3, 1),
  ('fuel', 'mobility', 'Fuel & charging', 'expense', '#4f7a8a', 1, 1),
  ('public-transport', 'mobility', 'Public transport', 'expense', '#4f7a8a', 2, 1),
  ('car', 'mobility', 'Car & maintenance', 'expense', '#4f7a8a', 3, 1),
  ('sharing', 'mobility', 'Taxi & sharing', 'expense', '#4f7a8a', 4, 1),
  ('insurance', NULL, 'Insurance', 'expense', '#5d6b99', 4, 1),
  ('subscriptions', NULL, 'Subscriptions', 'expense', '#8c5a8f', 5, 1),
  ('streaming', 'subscriptions', 'Streaming', 'expense', '#8c5a8f', 1, 1),
  ('software', 'subscriptions', 'Software & apps', 'expense', '#8c5a8f', 2, 1),
  ('memberships', 'subscriptions', 'Memberships', 'expense', '#8c5a8f', 3, 1),
  ('shopping', NULL, 'Shopping', 'expense', '#b5566a', 6, 1),
  ('clothing', 'shopping', 'Clothing', 'expense', '#b5566a', 1, 1),
  ('electronics', 'shopping', 'Electronics', 'expense', '#b5566a', 2, 1),
  ('online-shopping', 'shopping', 'Online shopping', 'expense', '#b5566a', 3, 1),
  ('leisure', NULL, 'Leisure', 'expense', '#3f8a6e', 7, 1),
  ('sports', 'leisure', 'Sports & fitness', 'expense', '#3f8a6e', 1, 1),
  ('travel', 'leisure', 'Travel', 'expense', '#3f8a6e', 2, 1),
  ('culture', 'leisure', 'Events & culture', 'expense', '#3f8a6e', 3, 1),
  ('hobbies', 'leisure', 'Hobbies', 'expense', '#3f8a6e', 4, 1),
  ('health', NULL, 'Health & care', 'expense', '#c25b4a', 8, 1),
  ('pharmacy', 'health', 'Pharmacy', 'expense', '#c25b4a', 1, 1),
  ('doctor', 'health', 'Doctor', 'expense', '#c25b4a', 2, 1),
  ('personal-care', 'health', 'Personal care', 'expense', '#c25b4a', 3, 1),
  ('education', NULL, 'Education', 'expense', '#6b7f3a', 9, 1),
  ('family', NULL, 'Family & kids', 'expense', '#a3842c', 10, 1),
  ('pets', NULL, 'Pets', 'expense', '#7d6650', 11, 1),
  ('gifts-donations', NULL, 'Gifts & donations', 'expense', '#9a5f7a', 12, 1),
  ('taxes', NULL, 'Taxes', 'expense', '#636360', 13, 1),
  ('fees', NULL, 'Fees & interest', 'expense', '#636360', 14, 1),
  ('cash-withdrawal', NULL, 'Cash withdrawal', 'expense', '#7d879c', 15, 1),
  ('other-expense', NULL, 'Other expenses', 'expense', '#9b9b97', 16, 1),
  ('salary', NULL, 'Salary', 'income', '#2b7c64', 1, 1),
  ('business-income', NULL, 'Business income', 'income', '#2b7c64', 2, 1),
  ('investment-income', NULL, 'Interest & dividends', 'income', '#2b7c64', 3, 1),
  ('benefits', NULL, 'Benefits & allowances', 'income', '#2b7c64', 4, 1),
  ('refunds', NULL, 'Refunds', 'income', '#2b7c64', 5, 1),
  ('rental-income', NULL, 'Rental income', 'income', '#2b7c64', 6, 1),
  ('other-income', NULL, 'Other income', 'income', '#2b7c64', 7, 1),
  ('transfer', NULL, 'Transfer', 'transfer', '#7d879c', 1, 1),
  ('savings', NULL, 'Savings & investing', 'transfer', '#a3842c', 2, 1);
