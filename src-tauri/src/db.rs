use rusqlite::Connection;

pub use mid_core::db::*;

use crate::error::AppResult;

pub fn backup_before_import(conn: &Connection) -> AppResult<()> {
    backup(conn, "import", 5)
}

pub fn backup_before_migration(conn: &Connection) -> AppResult<()> {
    backup(conn, "migration", 3)
}

pub fn backup_before_rollback(conn: &Connection) -> AppResult<()> {
    backup(conn, "rollback", 5)
}

#[cfg(test)]
pub fn open_in_memory() -> Connection {
    crate::init();
    mid_core::db::open_in_memory().expect("in-memory db")
}

#[cfg(test)]
pub fn state() -> AppState {
    AppState::new(open_in_memory(), std::env::temp_dir())
}
