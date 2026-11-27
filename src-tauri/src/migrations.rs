use rusqlite::Connection;

use crate::error::AppResult;

pub struct Migration {
    pub sql: &'static str,
    pub data: Option<fn(&Connection) -> AppResult<()>>,
}

pub const ALL: &[Migration] = &[Migration {
    sql: include_str!("../migrations/0.1.0.sql"),
    data: None,
}];
