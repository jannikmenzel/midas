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
    accounts_of, bookings, orders, security_of, valuations, with_securities, Order,
    WealthfolioAccount,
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
    pub names: BTreeMap<String, String>,
    pub blocked: Vec<String>,
    pub history_missing: bool,
}

fn info(conn: &Connection) -> AppResult<WealthfolioInfo> {
    let link = connection(conn)?;
    let id = link.as_ref().map(|l| l.id.clone());
    let mut stmt = conn.prepare(
        "SELECT remote_id, account_id, name FROM account_sources WHERE connection_id = ?1",
    )?;
    let sources = stmt
        .query_map(params![id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let names = sources
        .iter()
        .filter_map(|(remote, _, name)| Some((remote.clone(), name.clone()?)))
        .collect();
    let links = sources
        .into_iter()
        .map(|(remote, account, _)| (remote, account))
        .collect();
    let mut stmt = conn.prepare(
        "SELECT id FROM accounts WHERE connection_id IS NOT NULL AND connection_id IS NOT ?1",
    )?;
    let blocked = stmt
        .query_map(params![id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let history_missing: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM accounts a WHERE a.id IN (SELECT account_id FROM account_sources WHERE connection_id = ?1)
           AND a.kind IN ('depot', 'crypto')
           AND coalesce((SELECT max(h.date) FROM account_history h WHERE h.account_id = a.id), '') < ?2)",
        params![id, iso(crate::util::today() - chrono::Duration::days(3))],
        |r| r.get(0),
    )?;
    Ok(WealthfolioInfo {
        history_missing,
        has_key: link.is_some() && crate::secrets::read(SECRET)?.is_some(),
        url: link.as_ref().map(|l| l.url.clone()).unwrap_or_default(),
        synced_at: link.as_ref().and_then(|l| l.synced_at.clone()),
        error: link.and_then(|l| l.error).filter(|e| !e.is_empty()),
        links,
        names,
        blocked,
    })
}

fn forget_history(
    conn: &Connection,
    where_clause: &str,
    args: impl rusqlite::Params,
) -> AppResult<()> {
    conn.execute(
        &format!("DELETE FROM account_history WHERE account_id IN (SELECT id FROM accounts WHERE {where_clause})"),
        args,
    )?;
    Ok(())
}

fn disconnect(conn: &Connection) -> AppResult<()> {
    if let Some(link) = connection(conn)? {
        forget_history(conn, "connection_id = ?1", params![link.id])?;
        conn.execute(
            "DELETE FROM account_sources WHERE connection_id = ?1",
            params![link.id],
        )?;
        conn.execute(
            "UPDATE accounts SET connection_id = NULL WHERE connection_id = ?1",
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

pub fn link(
    conn: &Connection,
    wealthfolio_id: &str,
    name: Option<&str>,
    account_id: Option<&str>,
) -> AppResult<()> {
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
    let previous: Option<String> = conn
        .query_row(
            "SELECT account_id FROM account_sources WHERE connection_id = ?1 AND remote_id = ?2",
            params![wf.id, wealthfolio_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(previous) = previous {
        forget_history(conn, "id = ?1", params![previous])?;
        conn.execute(
            "DELETE FROM account_sources WHERE connection_id = ?1 AND remote_id = ?2",
            params![wf.id, wealthfolio_id],
        )?;
        conn.execute(
            "UPDATE accounts SET connection_id = NULL WHERE id = ?1
               AND NOT EXISTS (SELECT 1 FROM account_sources WHERE account_id = ?1)",
            params![previous],
        )?;
    }
    if let Some(account_id) = account_id {
        forget_history(conn, "id = ?1", params![account_id])?;
        conn.execute(
            "INSERT INTO account_sources (connection_id, remote_id, account_id, name) VALUES (?1, ?2, ?3, ?4)",
            params![wf.id, wealthfolio_id, account_id, name],
        )?;
        conn.execute(
            "UPDATE accounts SET connection_id = ?2 WHERE id = ?1",
            params![account_id, wf.id],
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
        let state = app.state::<AppState>();
        let (url, key) = credentials(&state)?;
        let mut client = Client::connect(&url, &key)?;
        let accounts = client.tool("get_accounts", json!({ "displayMode": "compact" }));
        client.close();
        let accounts = accounts_of(&accounts?);
        let conn = state.conn()?;
        for a in &accounts {
            conn.execute(
                "UPDATE account_sources SET name = ?2 WHERE remote_id = ?1 AND name IS NOT ?2",
                params![a.id, a.name],
            )?;
        }
        Ok(accounts)
    })
    .await
}

#[tauri::command]
pub fn link_wealthfolio(
    app: AppHandle,
    wealthfolio_id: String,
    name: Option<String>,
    account_id: Option<String>,
) -> AppResult<WealthfolioInfo> {
    let state = app.state::<AppState>();
    let conn = state.conn()?;
    link(
        &conn,
        &wealthfolio_id,
        name.as_deref(),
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
    pub history: usize,
    pub balance: Option<BalanceCheck>,
}

#[derive(Debug, Default, Serialize)]
pub struct SyncSummary {
    pub accounts: Vec<AccountSync>,
}

struct Target {
    account_id: String,
    account_name: String,
    remotes: Vec<String>,
    depot: bool,
    currency: String,
    from: Option<String>,
    history_from: String,
}

fn targets(conn: &Connection) -> AppResult<Vec<Target>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, a.kind, a.currency, group_concat(s.remote_id, char(31)),
                (SELECT max(t.date) FROM transactions t WHERE t.account_id = a.id),
                (SELECT max(h.date) FROM account_history h WHERE h.account_id = a.id)
         FROM accounts a
         JOIN account_sources s ON s.account_id = a.id
         JOIN bank_connections c ON c.id = s.connection_id
         WHERE c.kind = 'wealthfolio'
         GROUP BY a.id
         ORDER BY a.name",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let kind: String = r.get(2)?;
            let last: Option<String> = r.get(5)?;
            let depot = kind == "depot" || kind == "crypto";
            let history: Option<String> = r.get(6)?;
            let mut remotes: Vec<String> = r
                .get::<_, String>(4)?
                .split('\u{1f}')
                .map(str::to_string)
                .collect();
            remotes.sort();
            Ok(Target {
                account_id: r.get(0)?,
                account_name: r.get(1)?,
                currency: r.get(3)?,
                remotes,
                depot,
                from: last
                    .filter(|_| !depot)
                    .and_then(|d| chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok())
                    .map(|d| iso(d - chrono::Duration::days(crate::bank::OVERLAP_DAYS))),
                history_from: history
                    .and_then(|d| chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok())
                    .map(|d| iso(d - chrono::Duration::days(crate::bank::OVERLAP_DAYS)))
                    .unwrap_or_else(|| "2000-01-01".into()),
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

fn next_page(
    start: chrono::NaiveDate,
    last: Option<chrono::NaiveDate>,
    truncated: bool,
    today: chrono::NaiveDate,
) -> Option<chrono::NaiveDate> {
    let last = last?;
    (truncated && last >= start && last < today).then(|| last + chrono::Duration::days(1))
}

fn valuation_history(client: &mut Client, remote: &str, from: &str) -> AppResult<History> {
    let today = crate::util::today();
    let mut out: History = Vec::new();
    let mut start = crate::util::parse_date(from).unwrap_or_default();
    loop {
        let result = client.tool(
            "get_valuation_history",
            json!({ "accountId": remote, "startDate": iso(start), "endDate": iso(today) }),
        )?;
        let page = valuations(&result);
        let truncated = result.get("truncated").and_then(Value::as_bool) == Some(true);
        let last = page.last().map(|v| v.0);
        out.extend(page);
        match next_page(start, last, truncated, today) {
            Some(next) => start = next,
            None => return Ok(out),
        }
    }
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

type History = Vec<(chrono::NaiveDate, i64, i64)>;

fn combine(mut parts: Vec<History>) -> History {
    if parts.len() == 1 {
        return parts.pop().unwrap_or_default();
    }
    for part in &mut parts {
        part.sort_by_key(|v| v.0);
    }
    let days: std::collections::BTreeSet<chrono::NaiveDate> =
        parts.iter().flatten().map(|v| v.0).collect();
    let mut cursor = vec![0; parts.len()];
    let mut last = vec![(0, 0); parts.len()];
    days.into_iter()
        .map(|day| {
            for (i, part) in parts.iter().enumerate() {
                while let Some(&(d, value, contribution)) = part.get(cursor[i]) {
                    if d > day {
                        break;
                    }
                    last[i] = (value, contribution);
                    cursor[i] += 1;
                }
            }
            let value = last.iter().map(|v| v.0).sum();
            let contribution = last.iter().map(|v| v.1).sum();
            (day, value, contribution)
        })
        .collect()
}

enum Fetched {
    Depot(Vec<Order>, usize, History),
    Cash(Parsed),
}

fn store_history(conn: &Connection, account_id: &str, history: &History) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    for (day, value, contribution) in history {
        tx.execute(
            "INSERT INTO account_history (account_id, date, value_cents, contribution_cents) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id, date) DO UPDATE SET value_cents = excluded.value_cents, contribution_cents = excluded.contribution_cents",
            params![account_id, iso(*day), value, contribution],
        )?;
    }
    tx.commit()?;
    Ok(())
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
        fetched.push(if t.depot {
            let (mut all, mut skipped, mut histories) = (Vec::new(), 0, Vec::new());
            for remote in &t.remotes {
                let (found, left) = orders(&activities(&mut client, remote, None)?);
                load_securities(&mut client, &found, &mut securities)?;
                all.extend(found);
                skipped += left;
                histories.push(valuation_history(&mut client, remote, &t.history_from)?);
            }
            Fetched::Depot(all, skipped, combine(histories))
        } else {
            let mut parsed = Parsed::default();
            for remote in &t.remotes {
                let part = bookings(
                    &activities(&mut client, remote, t.from.as_deref())?,
                    &t.currency,
                );
                parsed.rows.extend(part.rows);
                parsed.skipped += part.skipped;
                parsed.other_currency += part.other_currency;
                parsed.balance = part.balance.filter(|_| t.remotes.len() == 1);
            }
            Fetched::Cash(parsed)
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
            Fetched::Depot(orders, skipped, history) => {
                let (trades, unknown) = with_securities(orders, &securities);
                let done = mirror(&conn, &t.account_id, SOURCE, &trades, &unknown)?;
                store_history(&conn, &t.account_id, &history)?;
                AccountSync {
                    history: history.len(),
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
        assert!(link(&conn, "wf-cash", None, Some("bank")).is_err());
        link(&conn, "wf-cash", None, Some("giro")).unwrap();
        let state = info(&conn).unwrap();
        assert_eq!(state.links.get("wf-cash").map(String::as_str), Some("giro"));
        assert_eq!(state.blocked, vec!["bank".to_string()]);
        assert!(crate::bank::list_connections(&conn)
            .unwrap()
            .iter()
            .all(|c| c.kind == "fints"));
        link(&conn, "wf-cash", None, None).unwrap();
        assert!(info(&conn).unwrap().links.is_empty());
    }

    #[test]
    fn deleting_an_account_or_disconnecting_drops_its_link() {
        let conn = open_in_memory();
        setup(&conn);
        link(&conn, "wf-cash", None, Some("giro")).unwrap();
        conn.execute("DELETE FROM accounts WHERE id = 'giro'", [])
            .unwrap();
        assert!(info(&conn).unwrap().links.is_empty());
        crate::transactions::tests::account(&conn, "giro");
        link(&conn, "wf-cash", None, Some("giro")).unwrap();
        disconnect(&conn).unwrap();
        let after = info(&conn).unwrap();
        assert!(after.links.is_empty());
        assert_eq!(after.url, "");
    }

    #[test]
    fn several_wealthfolio_accounts_go_into_one_account() {
        let conn = open_in_memory();
        setup(&conn);
        crate::transactions::tests::account(&conn, "zins");
        link(&conn, "wf-brokerage", Some("Brokerage"), Some("giro")).unwrap();
        link(&conn, "wf-zins", Some("Zinsprodukte"), Some("zins")).unwrap();
        link(&conn, "wf-zins", Some("Zinsprodukte"), Some("giro")).unwrap();
        let state = info(&conn).unwrap();
        assert_eq!(state.links.len(), 2);
        assert!(state.links.values().all(|a| a == "giro"));
        assert_eq!(
            state.names.get("wf-zins").map(String::as_str),
            Some("Zinsprodukte")
        );
        let freed: Option<String> = conn
            .query_row(
                "SELECT connection_id FROM accounts WHERE id = 'zins'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(freed, None);
        let found = targets(&conn).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].remotes, vec!["wf-brokerage", "wf-zins"]);
        link(&conn, "wf-brokerage", None, None).unwrap();
        assert_eq!(targets(&conn).unwrap()[0].remotes, vec!["wf-zins"]);
    }

    #[test]
    fn combined_history_carries_each_account_forward() {
        let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let brokerage = vec![
            (day("2026-01-01"), 1000, 900),
            (day("2026-01-02"), 1100, 900),
            (day("2026-01-03"), 1200, 900),
        ];
        let bonds = vec![(day("2026-01-02"), 500, 500)];
        assert_eq!(
            combine(vec![brokerage.clone(), bonds]),
            vec![
                (day("2026-01-01"), 1000, 900),
                (day("2026-01-02"), 1600, 1400),
                (day("2026-01-03"), 1700, 1400),
            ]
        );
        assert_eq!(combine(vec![brokerage.clone()]), brokerage);
    }

    #[test]
    fn history_paging_stops_when_the_server_repeats_itself() {
        let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let today = day("2026-12-02");
        let start = day("2026-01-01");
        assert_eq!(
            next_page(start, Some(day("2026-06-30")), true, today),
            Some(day("2026-07-01"))
        );
        assert_eq!(
            next_page(start, Some(day("2026-06-30")), false, today),
            None
        );
        assert_eq!(next_page(start, Some(today), true, today), None);
        assert_eq!(next_page(start, None, true, today), None);
        assert_eq!(
            next_page(day("2026-07-01"), Some(day("2026-06-30")), true, today),
            None
        );
    }

    #[test]
    fn history_is_upserted_and_dropped_with_the_link() {
        let conn = open_in_memory();
        setup(&conn);
        let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let count = |conn: &Connection| -> i64 {
            conn.query_row("SELECT COUNT(*) FROM account_history", [], |r| r.get(0))
                .unwrap()
        };
        conn.execute("UPDATE accounts SET kind = 'depot' WHERE id = 'giro'", [])
            .unwrap();
        link(&conn, "wf-depot", None, Some("giro")).unwrap();
        assert!(info(&conn).unwrap().history_missing);
        store_history(&conn, "giro", &vec![(day("2026-01-01"), 100, 100)]).unwrap();
        assert!(info(&conn).unwrap().history_missing);
        store_history(&conn, "giro", &vec![(crate::util::today(), 100, 100)]).unwrap();
        assert!(!info(&conn).unwrap().history_missing);
        conn.execute("DELETE FROM account_history", []).unwrap();
        store_history(
            &conn,
            "giro",
            &vec![(day("2026-01-01"), 100, 100), (day("2026-01-02"), 101, 100)],
        )
        .unwrap();
        store_history(&conn, "giro", &vec![(day("2026-01-02"), 102, 100)]).unwrap();
        let value: i64 = conn
            .query_row(
                "SELECT value_cents FROM account_history WHERE date = '2026-01-02'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!((count(&conn), value), (2, 102));
        link(&conn, "wf-depot", None, None).unwrap();
        assert_eq!(count(&conn), 0);
        link(&conn, "wf-depot", None, Some("giro")).unwrap();
        store_history(&conn, "giro", &vec![(day("2026-01-01"), 100, 100)]).unwrap();
        disconnect(&conn).unwrap();
        assert_eq!(count(&conn), 0);
    }
}
