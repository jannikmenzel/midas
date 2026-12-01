mod client;
mod mapping;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::db::AppState;
use crate::depot_import::{mirror, SecurityRef};
use crate::error::{msg, AppError, AppResult};
use crate::i18n::tr;
use crate::import::{ingest_synced, BalanceCheck, Parsed};
use crate::util::{iso, new_id, now_ts};
use client::{normalize_url, Client};
use mapping::{
    accounts_of, bookings, orders, security_of, with_securities, Order, WealthfolioAccount,
};

const SECRET: &str = "wealthfolio-key";
const SOURCE: &str = "wealthfolio";
const PAGE_SIZE: u64 = 200;

static RUNNING: Mutex<()> = Mutex::new(());

struct Link {
    id: String,
    url: String,
    synced_at: Option<String>,
    error: Option<String>,
}

fn connection(conn: &Connection) -> AppResult<Option<Link>> {
    Ok(conn
        .query_row(
            "SELECT id, coalesce(url, ''), last_sync_at, last_error FROM bank_connections
             WHERE kind = 'wealthfolio' ORDER BY created_at LIMIT 1",
            [],
            |r| {
                Ok(Link {
                    id: r.get(0)?,
                    url: r.get(1)?,
                    synced_at: r.get(2)?,
                    error: r.get(3)?,
                })
            },
        )
        .optional()?)
}

#[derive(Debug, Serialize)]
pub struct WealthfolioInfo {
    pub url: String,
    pub has_key: bool,
    pub synced_at: Option<String>,
    pub error: Option<String>,
    pub links: BTreeMap<String, String>,
    pub blocked: Vec<String>,
}

fn info(conn: &Connection) -> AppResult<WealthfolioInfo> {
    let link = connection(conn)?;
    let id = link.as_ref().map(|l| l.id.clone());
    let mut stmt = conn.prepare(
        "SELECT id, connection_ref FROM accounts WHERE connection_id = ?1 AND connection_ref IS NOT NULL",
    )?;
    let links = stmt
        .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT id FROM accounts WHERE connection_id IS NOT NULL AND connection_id IS NOT ?1",
    )?;
    let blocked = stmt
        .query_map(params![id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(WealthfolioInfo {
        has_key: link.is_some() && crate::secrets::read(SECRET)?.is_some(),
        url: link.as_ref().map(|l| l.url.clone()).unwrap_or_default(),
        synced_at: link.as_ref().and_then(|l| l.synced_at.clone()),
        error: link.and_then(|l| l.error).filter(|e| !e.is_empty()),
        links,
        blocked,
    })
}

fn disconnect(conn: &Connection) -> AppResult<()> {
    if let Some(link) = connection(conn)? {
        conn.execute(
            "UPDATE accounts SET connection_id = NULL, connection_ref = NULL WHERE connection_id = ?1",
            params![link.id],
        )?;
        conn.execute(
            "DELETE FROM bank_connections WHERE id = ?1",
            params![link.id],
        )?;
    }
    Ok(())
}

fn remember(conn: &Connection, url: &str) -> AppResult<()> {
    match connection(conn)? {
        Some(link) => conn.execute(
            "UPDATE bank_connections SET url = ?2, last_error = NULL WHERE id = ?1",
            params![link.id, url],
        )?,
        None => conn.execute(
            "INSERT INTO bank_connections (id, kind, name, url, created_at) VALUES (?1, 'wealthfolio', 'Wealthfolio', ?2, ?3)",
            params![new_id(), url, now_ts()],
        )?,
    };
    Ok(())
}

pub fn link(conn: &Connection, wealthfolio_id: &str, account_id: Option<&str>) -> AppResult<()> {
    let wf = connection(conn)?.ok_or_else(|| {
        msg(tr!(
            "Connect Wealthfolio in the settings first",
            "Verbinde zuerst Wealthfolio in den Einstellungen"
        ))
    })?;
    if let Some(account_id) = account_id {
        let current: Option<String> = conn
            .query_row(
                "SELECT connection_id FROM accounts WHERE id = ?1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| msg(tr!("Account not found", "Konto nicht gefunden")))?;
        if current.is_some_and(|c| c != wf.id) {
            return Err(msg(tr!(
                "This account is already fetched over bank sync",
                "Dieses Konto wird schon per Bankabruf abgerufen"
            )));
        }
    }
    conn.execute(
        "UPDATE accounts SET connection_id = NULL, connection_ref = NULL WHERE connection_id = ?1 AND connection_ref = ?2",
        params![wf.id, wealthfolio_id],
    )?;
    if let Some(account_id) = account_id {
        conn.execute(
            "UPDATE accounts SET connection_id = ?2, connection_ref = ?3 WHERE id = ?1",
            params![account_id, wf.id, wealthfolio_id],
        )?;
    }
    Ok(())
}

fn credentials(state: &AppState) -> AppResult<(String, String)> {
    let url = {
        let conn = state.conn()?;
        connection(&conn)?.map(|l| l.url).unwrap_or_default()
    };
    let key = crate::secrets::read(SECRET)?.unwrap_or_default();
    if url.is_empty() || key.is_empty() {
        return Err(msg(tr!(
            "Connect Wealthfolio in the settings first",
            "Verbinde zuerst Wealthfolio in den Einstellungen"
        )));
    }
    Ok((url, key))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| AppError::Msg(e.to_string()))?
}

#[tauri::command]
pub fn wealthfolio_info(app: AppHandle) -> AppResult<WealthfolioInfo> {
    let state = app.state::<AppState>();
    let conn = state.conn()?;
    info(&conn)
}

#[tauri::command]
pub async fn save_wealthfolio(
    app: AppHandle,
    url: String,
    key: Option<String>,
) -> AppResult<WealthfolioInfo> {
    blocking(move || {
        let state = app.state::<AppState>();
        if url.trim().is_empty() {
            crate::secrets::remove(SECRET)?;
            let conn = state.conn()?;
            disconnect(&conn)?;
            return info(&conn);
        }
        let url = normalize_url(&url)?;
        let key = match key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
            Some(key) => key,
            None => crate::secrets::read(SECRET)?
                .ok_or_else(|| msg(tr!("Enter the API key", "Gib den API-Key ein")))?,
        };
        let mut client = Client::connect(&url, &key)?;
        let checked = client.tool("get_accounts", json!({ "displayMode": "compact" }));
        client.close();
        checked?;
        crate::secrets::write(SECRET, &key)?;
        let conn = state.conn()?;
        remember(&conn, &url)?;
        info(&conn)
    })
    .await
}

#[tauri::command]
pub async fn wealthfolio_accounts(app: AppHandle) -> AppResult<Vec<WealthfolioAccount>> {
    blocking(move || {
        let (url, key) = credentials(&app.state::<AppState>())?;
        let mut client = Client::connect(&url, &key)?;
        let accounts = client.tool("get_accounts", json!({ "displayMode": "compact" }));
        client.close();
        Ok(accounts_of(&accounts?))
    })
    .await
}

#[tauri::command]
pub fn link_wealthfolio(
    app: AppHandle,
    wealthfolio_id: String,
    account_id: Option<String>,
) -> AppResult<WealthfolioInfo> {
    let state = app.state::<AppState>();
    let conn = state.conn()?;
    link(
        &conn,
        &wealthfolio_id,
        account_id.as_deref().filter(|a| !a.is_empty()),
    )?;
    info(&conn)
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct AccountSync {
    pub account_id: String,
    pub account_name: String,
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub skipped: usize,
    pub balance: Option<BalanceCheck>,
}

#[derive(Debug, Default, Serialize)]
pub struct SyncSummary {
    pub accounts: Vec<AccountSync>,
}

struct Target {
    account_id: String,
    account_name: String,
    remote: String,
    depot: bool,
    currency: String,
    from: Option<String>,
}

fn targets(conn: &Connection) -> AppResult<Vec<Target>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, a.kind, a.currency, a.connection_ref,
                (SELECT max(t.date) FROM transactions t WHERE t.account_id = a.id)
         FROM accounts a JOIN bank_connections c ON c.id = a.connection_id
         WHERE c.kind = 'wealthfolio' AND a.connection_ref IS NOT NULL",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let kind: String = r.get(2)?;
            let last: Option<String> = r.get(5)?;
            let depot = kind == "depot" || kind == "crypto";
            Ok(Target {
                account_id: r.get(0)?,
                account_name: r.get(1)?,
                currency: r.get(3)?,
                remote: r.get(4)?,
                depot,
                from: last
                    .filter(|_| !depot)
                    .and_then(|d| chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok())
                    .map(|d| iso(d - chrono::Duration::days(crate::bank::OVERLAP_DAYS))),
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

fn activities(client: &mut Client, remote: &str, from: Option<&str>) -> AppResult<Vec<Value>> {
    let mut out = Vec::new();
    let mut page = 1;
    loop {
        let mut args = json!({ "accountId": remote, "page": page, "pageSize": PAGE_SIZE });
        if let Some(from) = from {
            args["dateFrom"] = json!(from);
        }
        let result = client.tool("search_activities", args)?;
        out.extend(
            result
                .get("activities")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        let pages = result
            .get("totalPages")
            .and_then(Value::as_u64)
            .unwrap_or(1);
        if page >= pages {
            break;
        }
        page += 1;
    }
    Ok(out)
}

fn load_securities(
    client: &mut Client,
    orders: &[Order],
    securities: &mut HashMap<String, SecurityRef>,
) -> AppResult<()> {
    let wanted: HashSet<&String> = orders.iter().map(|o| &o.asset_id).collect();
    for asset_id in wanted {
        if securities.contains_key(asset_id) {
            continue;
        }
        if let Some(security) =
            security_of(&client.tool("get_asset", json!({ "assetId": asset_id }))?)
        {
            securities.insert(asset_id.clone(), security);
        }
    }
    Ok(())
}

enum Fetched {
    Depot(Vec<Order>, usize),
    Cash(Parsed),
}

pub(crate) fn run(state: &AppState, url: &str, key: &str) -> AppResult<SyncSummary> {
    let Ok(_running) = RUNNING.try_lock() else {
        return Ok(SyncSummary::default());
    };
    let targets = targets(&*state.conn()?)?;
    if targets.is_empty() {
        return Ok(SyncSummary::default());
    }
    let mut client = Client::connect(url, key)?;
    let mut securities = HashMap::new();
    let mut fetched = Vec::new();
    let result = targets.iter().try_for_each(|t| {
        let list = activities(&mut client, &t.remote, t.from.as_deref())?;
        fetched.push(if t.depot {
            let (orders, skipped) = orders(&list);
            load_securities(&mut client, &orders, &mut securities)?;
            Fetched::Depot(orders, skipped)
        } else {
            Fetched::Cash(bookings(&list, &t.currency))
        });
        Ok::<_, AppError>(())
    });
    client.close();
    result?;
    let conn = state.conn()?;
    let mut summary = SyncSummary::default();
    for (t, data) in targets.iter().zip(fetched) {
        let base = AccountSync {
            account_id: t.account_id.clone(),
            account_name: t.account_name.clone(),
            ..Default::default()
        };
        summary.accounts.push(match data {
            Fetched::Depot(orders, skipped) => {
                let (trades, unknown) = with_securities(orders, &securities);
                let done = mirror(&conn, &t.account_id, SOURCE, &trades, &unknown)?;
                AccountSync {
                    added: done.added,
                    updated: done.updated,
                    removed: done.removed,
                    skipped: skipped + unknown.len(),
                    ..base
                }
            }
            Fetched::Cash(parsed) => {
                let done = ingest_synced(&conn, &t.account_id, SOURCE, parsed)?;
                AccountSync {
                    added: done.imported,
                    skipped: done.skipped + done.other_currency,
                    balance: done.balance,
                    ..base
                }
            }
        });
    }
    conn.execute(
        "UPDATE bank_connections SET last_sync_at = ?1, last_error = NULL WHERE kind = 'wealthfolio'",
        params![now_ts()],
    )?;
    Ok(summary)
}

#[tauri::command]
pub async fn wealthfolio_sync(app: AppHandle) -> AppResult<SyncSummary> {
    blocking(move || {
        let state = app.state::<AppState>();
        let result = credentials(&state).and_then(|(url, key)| run(&state, &url, &key));
        if let Err(e) = &result {
            state.conn()?.execute(
                "UPDATE bank_connections SET last_error = ?1 WHERE kind = 'wealthfolio'",
                params![e.to_string()],
            )?;
        }
        result
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn setup(conn: &Connection) {
        crate::transactions::tests::account(conn, "giro");
        crate::transactions::tests::account(conn, "bank");
        remember(conn, "https://wf.example.com").unwrap();
        conn.execute(
            "INSERT INTO bank_connections (id, kind, name, blz, user_id, created_at) VALUES ('fints', 'fints', 'Bank', '12345678', 'kunde', '')",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE accounts SET connection_id = 'fints' WHERE id = 'bank'",
            [],
        )
        .unwrap();
    }

    #[test]
    fn an_account_has_one_source() {
        let conn = open_in_memory();
        setup(&conn);
        assert!(link(&conn, "wf-cash", Some("bank")).is_err());
        link(&conn, "wf-cash", Some("giro")).unwrap();
        let state = info(&conn).unwrap();
        assert_eq!(state.links.get("giro").map(String::as_str), Some("wf-cash"));
        assert_eq!(state.blocked, vec!["bank".to_string()]);
        assert!(crate::bank::list_connections(&conn)
            .unwrap()
            .iter()
            .all(|c| c.kind == "fints"));
        link(&conn, "wf-cash", None).unwrap();
        assert!(info(&conn).unwrap().links.is_empty());
    }

    #[test]
    fn deleting_an_account_or_disconnecting_drops_its_link() {
        let conn = open_in_memory();
        setup(&conn);
        link(&conn, "wf-cash", Some("giro")).unwrap();
        conn.execute("DELETE FROM accounts WHERE id = 'giro'", [])
            .unwrap();
        assert!(info(&conn).unwrap().links.is_empty());
        crate::transactions::tests::account(&conn, "giro");
        link(&conn, "wf-cash", Some("giro")).unwrap();
        disconnect(&conn).unwrap();
        let after = info(&conn).unwrap();
        assert!(after.links.is_empty());
        assert_eq!(after.url, "");
    }
}
