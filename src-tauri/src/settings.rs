use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

pub fn get(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn set(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, PartialEq, schemars::JsonSchema)]
pub struct Settings {
    pub language: String,
    pub quotes_enabled: bool,
    #[serde(default)]
    pub quotes_refreshed_at: Option<String>,
    #[serde(default = "enabled")]
    pub check_updates: bool,
    #[serde(default)]
    pub onboarded: bool,
}

fn enabled() -> bool {
    true
}

pub fn get_settings(conn: &Connection) -> AppResult<Settings> {
    Ok(Settings {
        language: get(conn, "language")?.unwrap_or_else(|| "en".into()),
        quotes_enabled: get(conn, "quotes_enabled")?.as_deref() == Some("1"),
        quotes_refreshed_at: get(conn, "quotes_refreshed_at")?,
        check_updates: get(conn, "check_updates")?.as_deref() != Some("0"),
        onboarded: get(conn, "onboarded")?.as_deref() == Some("1"),
    })
}

pub fn save_settings(conn: &Connection, settings: Settings) -> AppResult<Settings> {
    let language = if settings.language == "de" {
        "de"
    } else {
        "en"
    };
    set(conn, "language", language)?;
    set(
        conn,
        "quotes_enabled",
        if settings.quotes_enabled { "1" } else { "0" },
    )?;
    set(
        conn,
        "check_updates",
        if settings.check_updates { "1" } else { "0" },
    )?;
    if settings.onboarded {
        set(conn, "onboarded", "1")?;
    }
    crate::i18n::set_language(language);
    get_settings(conn)
}

const MCP_KEY: &str = "mcp_access";

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, schemars::JsonSchema)]
pub struct McpAccess {
    pub read_only: bool,
}

pub fn load_mcp_access(conn: &Connection) -> AppResult<McpAccess> {
    Ok(match get(conn, MCP_KEY)? {
        None => McpAccess::default(),
        Some(json) => serde_json::from_str(&json).unwrap_or(McpAccess { read_only: true }),
    })
}

pub fn get_mcp_access(conn: &Connection) -> AppResult<McpAccess> {
    load_mcp_access(conn)
}

pub fn save_mcp_access(conn: &Connection, access: McpAccess) -> AppResult<McpAccess> {
    set(conn, MCP_KEY, &serde_json::to_string(&access)?)?;
    Ok(access)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn settings_round_trip() {
        let conn = open_in_memory();
        let s = get_settings(&conn).unwrap();
        assert_eq!((s.language.as_str(), s.quotes_enabled), ("en", false));
        assert!(s.check_updates);
        assert!(!s.onboarded);
        save_settings(
            &conn,
            Settings {
                language: "de".into(),
                quotes_enabled: true,
                quotes_refreshed_at: None,
                check_updates: false,
                onboarded: true,
            },
        )
        .unwrap();
        let s = get_settings(&conn).unwrap();
        assert_eq!((s.language.as_str(), s.quotes_enabled), ("de", true));
        assert!(!s.check_updates);
        assert!(s.onboarded);
        save_settings(
            &conn,
            Settings {
                onboarded: false,
                ..s
            },
        )
        .unwrap();
        assert!(get_settings(&conn).unwrap().onboarded);
        crate::i18n::set_language("en");
    }

    #[test]
    fn mcp_access_defaults_to_full_and_locks_down_when_broken() {
        let conn = open_in_memory();
        assert_eq!(get_mcp_access(&conn).unwrap(), McpAccess::default());
        save_mcp_access(&conn, McpAccess { read_only: true }).unwrap();
        assert_eq!(
            get_mcp_access(&conn).unwrap(),
            McpAccess { read_only: true }
        );
        set(&conn, MCP_KEY, "broken").unwrap();
        assert_eq!(
            get_mcp_access(&conn).unwrap(),
            McpAccess { read_only: true }
        );
    }
}
