mod accounts;
mod adapters;
mod assets;
mod bank;
mod benchmarks;
mod catalog;
mod categories;
mod commands;
mod contracts;
mod db;
mod depot_import;
mod detect;
mod fints;
mod i18n;
mod import;
mod matching;
mod migrations;
mod names;
mod networth;
mod quotes;
mod refunds;
mod reserve;
mod review;
mod rules;
mod schedule;
mod settings;
mod transactions;
mod transfers;
mod util;
mod wealthfolio;

use mid_core::{error, secrets};
use mid_core::{Config, Hooks, McpConfig, McpHooks, SyncKind, UpdaterConfig};

const MCP_INSTRUCTIONS: &str = "Midas is a local personal finance app. \
Money amounts are whole cents (€12.50 = 1250), negative amounts are money going out, dates are YYYY-MM-DD. \
Order quantities are units × 100,000,000 and price_micros is the price × 1,000,000. \
save_* tools create a record without id and update it with id; before changing a record, read it and send it back in full. \
Updates with missing fields are rejected. Imports and settings can only be changed inside the app.";

pub static CONFIG: Config = Config {
    name: "Midas",
    slug: "midas",
    identifier: "app.midas",
    version: env!("CARGO_PKG_VERSION"),
    migrations: migrations::ALL,
    sync: SyncKind::Database,
    mcp: McpConfig {
        instructions: MCP_INSTRUCTIONS,
        tools: commands::TOOLS,
        dispatch: commands::dispatch,
        full_writes: &[
            ("save_account", "input"),
            ("save_category", "input"),
            ("save_transaction", "input"),
            ("save_rule", "input"),
            ("save_contract", "input"),
            ("save_security", "input"),
            ("save_trade", "input"),
            ("save_valuation", "input"),
        ],
        hooks: McpHooks {
            hidden: None,
            before: None,
            after: None,
            note: None,
        },
    },
    updater: UpdaterConfig {
        latest: "https://github.com/jannikmenzel/midas/releases/latest/download/latest.json",
        apk: "https://github.com/jannikmenzel/midas/releases/download/v{version}/Midas_{version}_android_aarch64.apk",
        changelog: include_str!("../../CHANGELOG.md"),
    },
    hooks: Hooks {
        after_open: Some(refresh_rules),
        after_restore: None,
    },
};

fn refresh_rules(conn: &rusqlite::Connection) -> error::AppResult<()> {
    rules::refresh_if_stale(conn).map(|_| ())
}

pub fn init() {
    mid_core::init(&CONFIG);
}

pub fn run_mcp() {
    mid_core::mcp::run(&CONFIG)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init();
    let builder = mid_core::builder();
    #[cfg(all(desktop, not(debug_assertions)))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        mid_core::desktop::focus_main(app)
    }));
    builder
        .setup(|app| {
            mid_core::setup(app)?;
            tauri::Manager::manage(app, fints::Runs::default());
            Ok(())
        })
        .on_page_load(|webview, payload| {
            #[cfg(desktop)]
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Finished
            {
                mid_core::desktop::page_loaded(tauri::Manager::app_handle(webview));
            }
            #[cfg(mobile)]
            let _ = (webview, payload);
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .expect("error while running Midas")
        .run(|app, event| mid_core::on_event(app, &event));
}

#[cfg(test)]
mod tests {
    use mid_core::db::AppState;
    use mid_core::settings::{save_mcp_access, McpAccess};
    use serde_json::{json, Value};

    fn state() -> AppState {
        crate::db::state()
    }

    fn request(method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
    }

    fn call(state: &AppState, name: &str, arguments: Value) -> Value {
        mid_core::mcp::handle(
            state,
            &request(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            ),
        )
        .unwrap()["result"]
            .clone()
    }

    fn call_json(state: &AppState, name: &str, arguments: Value) -> Value {
        let r = call(state, name, arguments);
        assert_eq!(r["isError"], false, "{name}: {}", r["content"][0]["text"]);
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn tools(state: &AppState) -> Vec<Value> {
        mid_core::mcp::handle(state, &request("tools/list", json!({}))).unwrap()["result"]["tools"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn tool_names(state: &AppState) -> Vec<String> {
        tools(state)
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    }

    fn account(id: Option<&str>) -> Value {
        json!({
            "id": id, "name": "Giro", "kind": "checking", "institution": null, "iban": null,
            "currency": "EUR", "opening_balance_cents": 0, "color": "#4f7a8a", "in_net_worth": true, "archived": false,
        })
    }

    #[test]
    fn the_config_matches_tauri_conf() {
        let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], super::CONFIG.identifier);
        assert_eq!(conf["productName"], super::CONFIG.name);
        assert_eq!(conf["version"], super::CONFIG.version);
    }

    #[test]
    fn data_keeps_the_names_of_earlier_versions() {
        crate::init();
        let config = mid_core::config();
        assert_eq!(config.db_file(), "midas.db");
        assert_eq!(
            config.mcp_binary(),
            if cfg!(windows) {
                "midas-mcp.exe"
            } else {
                "midas-mcp"
            }
        );
        assert_eq!(config.data_dir_env(), "MIDAS_DATA_DIR");
        let dir = std::env::temp_dir().join(format!("midas-backup-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = mid_core::db::open(&dir.join("midas.db")).unwrap();
        crate::db::backup_before_import(&conn).unwrap();
        let names: Vec<String> = std::fs::read_dir(dir.join("backups"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("midas-before-import-"), "{}", names[0]);
        drop(conn);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_mcp_server_introduces_itself_as_midas() {
        let s = state();
        let r = mid_core::mcp::handle(&s, &request("initialize", json!({}))).unwrap();
        assert_eq!(r["result"]["serverInfo"]["name"], "midas");
        assert!(r["result"]["instructions"]
            .as_str()
            .unwrap()
            .starts_with("Midas is a local personal finance app."));
    }

    #[test]
    fn lists_tools_with_object_schemas_and_hides_app_only() {
        let s = state();
        let tools = tools(&s);
        let names = tool_names(&s);
        for name in [
            "list_transactions",
            "save_contract",
            "portfolio",
            "net_worth_history",
            "relink_refunds",
        ] {
            assert!(names.iter().any(|n| n == name), "{name} is exposed");
        }
        for name in [
            "save_settings",
            "save_mcp_access",
            "get_mcp_access",
            "csv_import",
            "trade_csv_import",
        ] {
            assert!(
                !names.iter().any(|n| n == name),
                "{name} must not be exposed"
            );
        }
        for t in &tools {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        }
        let read = tools.iter().find(|t| t["name"] == "list_accounts").unwrap();
        assert_eq!(read["annotations"]["readOnlyHint"], true);
        let delete = tools
            .iter()
            .find(|t| t["name"] == "delete_account")
            .unwrap();
        assert_eq!(delete["annotations"]["destructiveHint"], true);
    }

    #[test]
    fn app_only_tools_cannot_be_called() {
        let s = state();
        let r = call(
            &s,
            "save_mcp_access",
            json!({ "access": { "read_only": false } }),
        );
        assert_eq!(r["isError"], true);
    }

    #[test]
    fn creates_and_reads_records() {
        let s = state();
        let id = call_json(&s, "save_account", json!({ "input": account(None) }));
        let accounts = call_json(&s, "list_accounts", json!({}));
        assert!(accounts.as_array().unwrap().iter().any(|a| a["id"] == id));
    }

    #[test]
    fn accepts_stringified_object_arguments() {
        let s = state();
        let input = account(None).to_string();
        call_json(&s, "save_account", json!({ "input": input }));
    }

    #[test]
    fn rejects_incomplete_updates() {
        let s = state();
        let id = call_json(&s, "save_account", json!({ "input": account(None) }));
        let r = call(
            &s,
            "save_account",
            json!({ "input": { "id": id, "name": "Neu", "kind": "checking", "color": "#000000", "in_net_worth": true } }),
        );
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"].as_str().unwrap().contains("iban"));
        call_json(&s, "save_account", json!({ "input": account(id.as_str()) }));
    }

    #[test]
    fn relink_refunds_links_bookings_created_via_mcp() {
        let s = state();
        let account = call_json(&s, "save_account", json!({ "input": account(None) }));
        let tx = |date: &str, amount: i64| {
            json!({
                "id": null, "account_id": account, "date": date, "value_date": null,
                "amount_cents": amount, "counterparty": "Beispiel Shop", "counterparty_iban": null,
                "purpose": null, "note": null, "category_id": null, "contract_id": null,
                "status": "booked", "transfer_account_id": null,
            })
        };
        let payment = call_json(
            &s,
            "save_transaction",
            json!({ "input": tx("2026-03-01", -700) }),
        );
        let refund = call_json(
            &s,
            "save_transaction",
            json!({ "input": tx("2026-03-10", 700) }),
        );
        let linked = call_json(&s, "get_transaction", json!({ "id": refund["id"] }));
        assert_eq!(linked["refund_peer_id"], payment["id"]);
        s.conn()
            .unwrap()
            .execute(
                "UPDATE transactions SET refund_peer_id = NULL WHERE id IN (?1, ?2)",
                rusqlite::params![
                    payment["id"].as_str().unwrap(),
                    refund["id"].as_str().unwrap()
                ],
            )
            .unwrap();
        assert_eq!(call_json(&s, "relink_refunds", json!({})).as_u64(), Some(1));
        let linked = call_json(&s, "get_transaction", json!({ "id": refund["id"] }));
        assert_eq!(linked["refund_peer_id"], payment["id"]);
        assert_eq!(linked["category_id"], "refunds");
        assert_eq!(call_json(&s, "relink_refunds", json!({})).as_u64(), Some(0));
    }

    #[test]
    fn read_only_hides_and_refuses_changes() {
        let s = state();
        save_mcp_access(&s.conn().unwrap(), McpAccess { read_only: true }).unwrap();
        let names = tool_names(&s);
        assert!(names.iter().any(|n| n == "list_accounts"));
        assert!(!names
            .iter()
            .any(|n| n == "save_account" || n == "delete_transactions"));
        let r = call(&s, "save_account", json!({ "input": account(None) }));
        assert_eq!(r["isError"], true);
        assert!(call_json(&s, "list_accounts", json!({}))
            .as_array()
            .unwrap()
            .is_empty());
        let init = mid_core::mcp::handle(&s, &request("initialize", json!({}))).unwrap();
        assert!(init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("read-only"));
    }
}
