use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{json, Map, Value};

use crate::commands::{dispatch, unstring_json_args, Access, ToolSpec, TOOLS};
use crate::db::{self, AppState};
use crate::error::{msg, AppResult};
use crate::i18n::{self, tr};
use crate::settings::{self, load_mcp_access, McpAccess};

const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Midas is a local personal finance app. \
Money amounts are whole cents (€12.50 = 1250), negative amounts are money going out, dates are YYYY-MM-DD. \
Order quantities are units × 100,000,000 and price_micros is the price × 1,000,000. \
save_* tools create a record without id and update it with id; before changing a record, read it and send it back in full. \
Updates with missing fields are rejected. Imports and settings can only be changed inside the app.";

const READ_ONLY_NOTE: &str =
    " Access is read-only: the user turned off changes in Midas's settings.";

const FULL_WRITES: &[(&str, &str)] = &[
    ("save_account", "input"),
    ("save_category", "input"),
    ("save_transaction", "input"),
    ("save_rule", "input"),
    ("save_contract", "input"),
    ("save_security", "input"),
    ("save_trade", "input"),
    ("save_valuation", "input"),
];

fn data_dir() -> AppResult<PathBuf> {
    if let Some(dir) = std::env::var_os("MIDAS_DATA_DIR") {
        return Ok(PathBuf::from(dir));
    }
    let config: Value = serde_json::from_str(include_str!("../tauri.conf.json"))?;
    let identifier = config["identifier"].as_str().ok_or_else(|| {
        msg(tr!(
            "identifier missing in tauri.conf.json",
            "identifier fehlt in tauri.conf.json"
        ))
    })?;
    let base = if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    Ok(base
        .ok_or_else(|| {
            msg(tr!(
                "Cannot determine the data directory, set MIDAS_DATA_DIR",
                "Datenverzeichnis nicht ermittelbar, MIDAS_DATA_DIR setzen"
            ))
        })?
        .join(identifier))
}

fn open_state() -> AppResult<AppState> {
    let db_path = data_dir()?.join("midas.db");
    if !db_path.exists() {
        return Err(msg(tr!(
            "No Midas database found at {}. Please start the app once.",
            "Keine Midas-Datenbank unter {} gefunden. Bitte die App einmal starten.",
            db_path.display()
        )));
    }
    let conn = db::open(&db_path)?;
    i18n::set_language(&settings::get_settings(&conn)?.language);
    Ok(AppState::new(conn))
}

fn access_of(state: &AppState) -> McpAccess {
    state
        .conn()
        .ok()
        .and_then(|conn| load_mcp_access(&conn).ok())
        .unwrap_or(McpAccess { read_only: true })
}

fn refusal(access: McpAccess, tool: &ToolSpec) -> Option<String> {
    (access.read_only && tool.access != Access::Read && tool.access != Access::AppOnly).then(|| {
        tr!(
            "Midas only allows read-only access over MCP. The user can allow changes under Settings → General → MCP server.",
            "Midas erlaubt über MCP nur Lesezugriff. Änderungen lassen sich unter Einstellungen → Allgemein → MCP-Server erlauben."
        )
    })
}

fn tool_list(access: McpAccess) -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .filter(|t| t.access != Access::AppOnly && refusal(access, t).is_none())
        .map(|t| {
            let mut schema = (t.input_schema)();
            if let Some(obj) = schema.as_object_mut() {
                obj.remove("$schema");
                obj.remove("title");
            }
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": schema,
                "annotations": {
                    "readOnlyHint": t.access == Access::Read,
                    "destructiveHint": matches!(t.access, Access::Write | Access::Delete),
                    "openWorldHint": false,
                },
            })
        })
        .collect();
    json!({ "tools": tools })
}

fn missing_fields(schema: &Value, record: &Map<String, Value>) -> Vec<String> {
    let Some(fields) = schema["properties"].as_object() else {
        return Vec::new();
    };
    fields
        .keys()
        .filter(|field| !record.contains_key(*field))
        .cloned()
        .collect()
}

fn incomplete_update(name: &str, args: &Value) -> Option<String> {
    let (_, arg) = FULL_WRITES.iter().find(|(tool, _)| *tool == name)?;
    let record = args[arg].as_object()?;
    if record.get("id").is_none_or(Value::is_null) {
        return None;
    }
    let schema = (TOOLS.iter().find(|t| t.name == name)?.input_schema)();
    let missing = missing_fields(&schema["properties"][arg], record).join(", ");
    (!missing.is_empty()).then(|| {
        tr!(
            "Incomplete update, missing fields: {missing}. Read the record first and send every field, null clears one.",
            "Unvollständiges Update, es fehlen: {missing}. Den Datensatz zuerst lesen und alle Felder mitschicken, null leert ein Feld."
        )
    })
}

fn call_tool(state: &AppState, params: &Value) -> Value {
    let name = params["name"].as_str().unwrap_or_default();
    let args = match &params["arguments"] {
        Value::Null => json!({}),
        other => other.clone(),
    };
    let parsed = unstring_json_args(args.clone());
    let refused = TOOLS
        .iter()
        .find(|t| t.name == name)
        .and_then(|t| refusal(access_of(state), t))
        .or_else(|| incomplete_update(name, &parsed));
    let outcome = match refused {
        Some(reason) => Err(reason),
        None => dispatch(state, name, args),
    };
    match outcome {
        Ok(result) => json!({
            "content": [{ "type": "text", "text": serde_json::to_string(&result).unwrap_or_default() }],
            "isError": false,
        }),
        Err(e) => json!({
            "content": [{ "type": "text", "text": e }],
            "isError": true,
        }),
    }
}

fn instructions(access: McpAccess) -> String {
    let mut text = INSTRUCTIONS.to_string();
    if access.read_only {
        text.push_str(READ_ONLY_NOTE);
    }
    text
}

pub fn handle(state: &AppState, request: &Value) -> Option<Value> {
    let id = request.get("id")?.clone();
    let params = &request["params"];
    let result = match request["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let requested = params["protocolVersion"].as_str().unwrap_or_default();
            let version = PROTOCOL_VERSIONS
                .iter()
                .find(|v| **v == requested)
                .unwrap_or(&PROTOCOL_VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "midas", "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions(access_of(state)),
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tool_list(access_of(state))),
        "tools/call" => Ok(call_tool(state, params)),
        other => Err(json!({
            "code": -32601,
            "message": tr!("Method not supported: {other}", "Methode nicht unterstützt: {other}"),
        })),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
    })
}

pub fn serve_stdio() -> AppResult<()> {
    let state = open_state()?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(request) => handle(&state, &request),
            Err(e) => Some(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": { "code": -32700, "message": e.to_string() },
            })),
        };
        if let Some(response) = response {
            writeln!(stdout, "{response}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::save_mcp_access;

    fn state() -> AppState {
        AppState::new(db::open_in_memory())
    }

    fn request(method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
    }

    fn call(state: &AppState, name: &str, arguments: Value) -> Value {
        handle(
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

    fn tool_names(state: &AppState) -> Vec<String> {
        handle(state, &request("tools/list", json!({}))).unwrap()["result"]["tools"]
            .as_array()
            .unwrap()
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
    fn initialize_negotiates_version() {
        let s = state();
        let r = handle(
            &s,
            &request("initialize", json!({ "protocolVersion": "2025-03-26" })),
        )
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r["result"]["serverInfo"]["name"], "midas");
        let r = handle(
            &s,
            &request("initialize", json!({ "protocolVersion": "1999-01-01" })),
        )
        .unwrap();
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn notifications_get_no_response() {
        assert!(handle(
            &state(),
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
        )
        .is_none());
    }

    #[test]
    fn lists_tools_with_object_schemas_and_hides_app_only() {
        let s = state();
        let tools = handle(&s, &request("tools/list", json!({}))).unwrap()["result"]["tools"]
            .as_array()
            .unwrap()
            .clone();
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
        let init = handle(&s, &request("initialize", json!({}))).unwrap();
        assert!(init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("read-only"));
    }
}
