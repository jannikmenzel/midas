use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::{msg, AppResult};
use crate::i18n::tr;

use crate::migrations::ALL as MIGRATIONS;

pub struct AppState {
    db: Mutex<Connection>,
}

impl AppState {
    pub fn new(conn: Connection) -> Self {
        Self {
            db: Mutex::new(conn),
        }
    }

    pub fn conn(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.db.lock().map_err(|_| {
            msg(tr!(
                "Database is locked, please restart the app",
                "Datenbank ist blockiert, bitte die App neu starten"
            ))
        })
    }
}

pub fn open(path: &Path) -> AppResult<Connection> {
    let conn = Connection::open(path)?;
    configure(&conn)?;
    migrate(&conn)?;
    crate::rules::refresh_if_stale(&conn)?;
    Ok(conn)
}

#[cfg(test)]
pub fn open_in_memory() -> Connection {
    let conn = Connection::open_in_memory().expect("in-memory db");
    configure(&conn).expect("configure");
    migrate(&conn).expect("migrate");
    conn
}

pub fn restore(source: &Connection, target: &mut Connection) -> AppResult<()> {
    let version: i64 = source.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version as usize > MIGRATIONS.len() {
        return Err(msg(tr!(
            "This data comes from a newer version of Midas. Please update Midas on this device first.",
            "Diese Daten stammen von einer neueren Midas-Version. Bitte zuerst Midas auf diesem Gerät aktualisieren."
        )));
    }
    let check: String = source.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(msg(tr!(
            "The synced data is damaged",
            "Die synchronisierten Daten sind beschädigt"
        )));
    }
    rusqlite::backup::Backup::new(source, target)?.run_to_completion(
        256,
        std::time::Duration::ZERO,
        None,
    )?;
    configure(target)?;
    migrate(target)?;
    crate::rules::refresh_if_stale(target)?;
    Ok(())
}

const IMPORT_BACKUPS: usize = 5;
const IMPORT_BACKUP_PREFIX: &str = "midas-before-import-";
const MIGRATION_BACKUPS: usize = 3;
const MIGRATION_BACKUP_PREFIX: &str = "midas-before-migration-";
const ROLLBACK_BACKUPS: usize = 5;
const ROLLBACK_BACKUP_PREFIX: &str = "midas-before-rollback-";

pub fn backup_before_import(conn: &Connection) -> AppResult<()> {
    backup(conn, IMPORT_BACKUP_PREFIX, IMPORT_BACKUPS)
}

pub fn backup_before_migration(conn: &Connection) -> AppResult<()> {
    backup(conn, MIGRATION_BACKUP_PREFIX, MIGRATION_BACKUPS)
}

pub fn backup_before_rollback(conn: &Connection) -> AppResult<()> {
    backup(conn, ROLLBACK_BACKUP_PREFIX, ROLLBACK_BACKUPS)
}

fn backup(conn: &Connection, prefix: &str, keep: usize) -> AppResult<()> {
    let Some(path) = conn.path().filter(|p| !p.is_empty()) else {
        return Ok(());
    };
    let dir = Path::new(path)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups");
    std::fs::create_dir_all(&dir)?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S%3f");
    let file = dir.join(format!("{prefix}{stamp}.db"));
    conn.execute("VACUUM INTO ?1", [file.to_string_lossy()])?;
    let mut old: Vec<_> = std::fs::read_dir(&dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".db"))
        })
        .collect();
    old.sort();
    let surplus = old.len().saturating_sub(keep);
    for p in old.into_iter().take(surplus) {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

fn configure(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

fn migrate(conn: &Connection) -> AppResult<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version as usize >= MIGRATIONS.len() {
        return Ok(());
    }
    if version > 0 {
        backup_before_migration(conn)?;
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = (|| -> AppResult<()> {
        for (i, migration) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(migration.sql)?;
            if let Some(data) = migration.data {
                data(&tx)?;
            }
            tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
            let broken: i64 =
                tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                    r.get(0)
                })?;
            if broken > 0 {
                return Err(msg(tr!(
                    "Migration {} created {broken} invalid references",
                    "Migration {} hat {broken} ungültige Verknüpfungen erzeugt",
                    i + 1
                )));
            }
            tx.commit()?;
        }
        Ok(())
    })();
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_database_is_backed_up_before_it_is_migrated() {
        let dir = std::env::temp_dir().join(format!("midas-migrate-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("midas.db");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(MIGRATIONS[0].sql).unwrap();
            old.execute_batch("PRAGMA user_version = 1").unwrap();
        }
        let conn = open(&path).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version as usize, MIGRATIONS.len());
        let backups: Vec<String> = std::fs::read_dir(dir.join("backups"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(backups.len(), 1);
        assert!(backups[0].starts_with("midas-before-migration-"));
        drop(conn);
        let fresh = dir.join("fresh.db");
        drop(open(&fresh).unwrap());
        assert_eq!(
            std::fs::read_dir(dir.join("backups")).unwrap().count(),
            1,
            "a new database needs no backup"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn migrates_and_seeds_categories() {
        let conn = open_in_memory();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version as usize, MIGRATIONS.len());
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
        let conn = open_in_memory();
        migrate(&conn).unwrap();
    }

    #[test]
    fn migration_sets_existing_contract_currency_from_its_account() {
        let conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        conn.execute_batch(MIGRATIONS[0].sql).unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, name, kind, currency, created_at)
             VALUES ('usd', 'USD', 'checking', 'USD', '2026-01-01');
             INSERT INTO contracts (id, name, account_id, amount_cents, currency, frequency, first_due, created_at, updated_at)
             VALUES ('contract', 'Example', 'usd', -500, 'EUR', 'monthly', '2026-01-01', '2026-01-01', '2026-01-01');",
        )
        .unwrap();
        conn.execute_batch(MIGRATIONS[1].sql).unwrap();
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
