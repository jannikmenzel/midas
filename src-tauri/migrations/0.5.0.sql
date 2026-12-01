ALTER TABLE rules ADD COLUMN set_name TEXT;
ALTER TABLE rules ADD COLUMN origin TEXT NOT NULL DEFAULT 'manual' CHECK (origin IN ('manual', 'review', 'rename', 'learned'));
ALTER TABLE rules DROP COLUMN set_contract_id;

ALTER TABLE transactions ADD COLUMN name TEXT;
ALTER TABLE transactions ADD COLUMN category_source TEXT CHECK (category_source IN ('manual', 'transfer', 'rule', 'contract', 'merchant', 'keyword'));
ALTER TABLE transactions ADD COLUMN rule_id TEXT REFERENCES rules(id) ON DELETE SET NULL;
ALTER TABLE transactions ADD COLUMN creditor_id TEXT;
ALTER TABLE transactions ADD COLUMN mandate_ref TEXT;
ALTER TABLE transactions ADD COLUMN contract_locked INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transactions ADD COLUMN refund_peer_id TEXT REFERENCES transactions(id) ON DELETE SET NULL;
ALTER TABLE trades ADD COLUMN import_id TEXT REFERENCES imports(id) ON DELETE SET NULL;

UPDATE contracts SET currency = (
    SELECT currency FROM accounts WHERE accounts.id = contracts.account_id
) WHERE account_id IS NOT NULL;

UPDATE categories SET sort = sort + 1 WHERE kind = 'income' AND parent_id IS NULL AND sort >= 3;
INSERT OR IGNORE INTO categories (id, parent_id, name, kind, color, sort, builtin)
VALUES ('volunteer-income', NULL, 'Volunteer income', 'income', '#2b7c64', 3, 1);

CREATE INDEX transactions_rule ON transactions(rule_id);
CREATE INDEX transactions_import ON transactions(import_id);
CREATE INDEX trades_import ON trades(import_id);
