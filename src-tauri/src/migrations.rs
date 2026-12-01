use rusqlite::Connection;

use crate::error::AppResult;

pub struct Migration {
    pub sql: &'static str,
    pub data: Option<fn(&Connection) -> AppResult<()>>,
}

fn migrate_0_5_0(conn: &Connection) -> AppResult<()> {
    crate::refunds::link_all(conn)?;
    crate::rules::learned_to_rules(conn)?;
    crate::names::reclean(conn)
}

pub const ALL: &[Migration] = &[
    Migration {
        sql: include_str!("../migrations/0.1.0.sql"),
        data: None,
    },
    Migration {
        sql: include_str!("../migrations/0.5.0.sql"),
        data: Some(migrate_0_5_0),
    },
    Migration {
        sql: include_str!("../migrations/0.6.0.sql"),
        data: None,
    },
];
