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
    migrate(target)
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
    }

    #[test]
    fn migration_is_idempotent() {
        let conn = open_in_memory();
        migrate(&conn).unwrap();
    }
}
