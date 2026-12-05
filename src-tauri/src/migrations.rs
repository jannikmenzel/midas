use rusqlite::{Connection, OptionalExtension};

use mid_core::Migration;

use crate::error::AppResult;

fn migrate_0_5_0(conn: &Connection) -> AppResult<()> {
    crate::refunds::link_all(conn)?;
    crate::rules::learned_to_rules(conn)?;
    crate::names::reclean(conn)
}

fn migrate_connections(conn: &Connection) -> AppResult<()> {
    let setting = |key: &str| -> AppResult<Option<String>> {
        Ok(conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    };
    if let Some(url) = setting("wealthfolio.url")?.filter(|u| !u.is_empty()) {
        let id = crate::util::new_id();
        conn.execute(
            "INSERT INTO bank_connections (id, kind, name, url, last_sync_at, last_error, created_at)
             VALUES (?1, 'wealthfolio', 'Wealthfolio', ?2, ?3, ?4, ?5)",
            rusqlite::params![
                id,
                url,
                setting("wealthfolio.synced_at")?,
                setting("wealthfolio.error")?,
                crate::util::now_ts()
            ],
        )?;
        let links: std::collections::BTreeMap<String, String> = setting("wealthfolio.links")?
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        for (account_id, remote) in links {
            conn.execute(
                "UPDATE accounts SET connection_id = ?2, connection_ref = ?3 WHERE id = ?1 AND connection_id IS NULL",
                rusqlite::params![account_id, id, remote],
            )?;
        }
    }
    conn.execute("DELETE FROM settings WHERE key LIKE 'wealthfolio.%'", [])?;
    Ok(())
}

pub const ALL: &[Migration] = &[
    Migration::sql(include_str!("../migrations/0.1.0.sql")),
    Migration::with_data(include_str!("../migrations/0.5.0.sql"), migrate_0_5_0),
    Migration::sql(include_str!("../migrations/0.6.0.sql")),
    Migration::with_data(
        include_str!("../migrations/0.6.0-connections.sql"),
        migrate_connections,
    ),
    Migration::sql(include_str!("../migrations/0.7.0.sql")),
    Migration::sql(include_str!("../migrations/0.7.1.sql")),
    Migration::sql(include_str!("../migrations/0.8.0.sql")),
    Migration::sql(include_str!("../migrations/0.8.2.sql")),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wealthfolio_settings_become_a_connection() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &ALL[..3] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO accounts (id, name, kind, created_at) VALUES ('depot', 'Depot', 'depot', ''), ('giro', 'Giro', 'checking', '');
             INSERT INTO bank_connections (id, kind, name, blz, user_id, created_at) VALUES ('fints', 'fints', 'Bank', '12345678', 'kunde', '');
             UPDATE accounts SET connection_id = 'fints' WHERE id = 'giro';
             INSERT INTO settings (key, value) VALUES
               ('wealthfolio.url', 'https://wf.example.com'),
               ('wealthfolio.links', '{\"depot\":\"wf-1\",\"giro\":\"wf-2\"}'),
               ('wealthfolio.synced_at', '2026-12-01T10:00:00Z');",
        )
        .unwrap();
        conn.execute_batch(ALL[3].sql).unwrap();
        (ALL[3].data.unwrap())(&conn).unwrap();
        let (kind, url, synced): (String, String, String) = conn
            .query_row(
                "SELECT c.kind, c.url, c.last_sync_at FROM accounts a JOIN bank_connections c ON c.id = a.connection_id WHERE a.id = 'depot'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (kind.as_str(), url.as_str(), synced.as_str()),
            (
                "wealthfolio",
                "https://wf.example.com",
                "2026-12-01T10:00:00Z"
            )
        );
        let giro: (String, Option<String>) = conn
            .query_row(
                "SELECT connection_id, connection_ref FROM accounts WHERE id = 'giro'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(giro, ("fints".to_string(), None));
        let left: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM settings WHERE key LIKE 'wealthfolio.%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
        let broken: i64 = conn
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(broken, 0);
    }

    #[test]
    fn wealthfolio_links_move_to_their_own_table() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &ALL[..5] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO bank_connections (id, kind, name, created_at) VALUES ('wf', 'wealthfolio', 'Wealthfolio', '');
             INSERT INTO accounts (id, name, kind, created_at, connection_id, connection_ref)
               VALUES ('depot', 'Depot', 'depot', '', 'wf', 'wf-1'), ('giro', 'Giro', 'checking', '', NULL, NULL);",
        )
        .unwrap();
        conn.execute_batch(ALL[5].sql).unwrap();
        let links: Vec<(String, String)> = conn
            .prepare("SELECT remote_id, account_id FROM account_sources")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(links, vec![("wf-1".to_string(), "depot".to_string())]);
    }

    #[test]
    fn databases_with_accounts_count_as_onboarded() {
        let onboarded = |with_account: bool| {
            let conn = Connection::open_in_memory().unwrap();
            for migration in &ALL[..6] {
                conn.execute_batch(migration.sql).unwrap();
            }
            if with_account {
                conn.execute_batch("INSERT INTO accounts (id, name, kind, created_at) VALUES ('giro', 'Giro', 'checking', '');")
                    .unwrap();
            }
            conn.execute_batch(ALL[6].sql).unwrap();
            crate::settings::get_settings(&conn).unwrap().onboarded
        };
        assert!(onboarded(true));
        assert!(!onboarded(false));
    }

    #[test]
    fn migrates_and_seeds_categories() {
        let conn = crate::db::open_in_memory();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version as usize, ALL.len());
        let parents: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE parent_id IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let children: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE parent_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(parents >= 20);
        assert!(children >= 20);
        let income: Vec<String> = conn
            .prepare("SELECT id FROM categories WHERE kind = 'income' AND parent_id IS NULL ORDER BY sort")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            income[..4],
            [
                "salary",
                "business-income",
                "volunteer-income",
                "investment-income"
            ]
        );
    }

    #[test]
    fn migration_is_idempotent() {
        let conn = crate::db::open_in_memory();
        mid_core::db::migrate(&conn, ALL).unwrap();
    }

    #[test]
    fn migration_sets_existing_contract_currency_from_its_account() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn.execute_batch(ALL[0].sql).unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, name, kind, currency, created_at)
             VALUES ('usd', 'USD', 'checking', 'USD', '2026-01-01');
             INSERT INTO contracts (id, name, account_id, amount_cents, currency, frequency, first_due, created_at, updated_at)
             VALUES ('contract', 'Example', 'usd', -500, 'EUR', 'monthly', '2026-01-01', '2026-01-01', '2026-01-01');",
        )
        .unwrap();
        conn.execute_batch(ALL[1].sql).unwrap();
        let currency: String = conn
            .query_row(
                "SELECT currency FROM contracts WHERE id = 'contract'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(currency, "USD");
    }
}
