INSERT OR IGNORE INTO settings (key, value)
  SELECT 'onboarded', '1' WHERE EXISTS (SELECT 1 FROM accounts);
