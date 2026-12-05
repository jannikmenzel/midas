use rusqlite::Connection;
use serde::{Deserialize, Serialize};

pub use mid_core::settings::{
    flag, get, get_mcp_access, save_mcp_access, set, set_flag, McpAccess,
};

use crate::error::AppResult;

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
    let core = mid_core::settings::get_settings(conn)?;
    Ok(Settings {
        language: core.language,
        quotes_enabled: flag(conn, "quotes_enabled", false)?,
        quotes_refreshed_at: get(conn, "quotes_refreshed_at")?,
        check_updates: core.check_updates,
        onboarded: core.onboarded,
    })
}

pub fn save_settings(conn: &Connection, settings: Settings) -> AppResult<Settings> {
    set_flag(conn, "quotes_enabled", settings.quotes_enabled)?;
    mid_core::settings::save_settings(
        conn,
        mid_core::settings::CoreSettings {
            language: settings.language,
            check_updates: settings.check_updates,
            onboarded: settings.onboarded,
        },
    )?;
    get_settings(conn)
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
        mid_core::i18n::set_language("en");
    }
}
