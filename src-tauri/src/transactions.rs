use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::util::{clean, date_arg, iso, new_id, now_ts};

#[derive(Debug, Serialize)]
pub struct Transaction {
    pub id: String,
    pub account_id: String,
    pub account_name: String,
    pub account_color: String,
    pub date: String,
    pub value_date: Option<String>,
    pub amount_cents: i64,
    pub currency: String,
    pub counterparty: Option<String>,
    pub counterparty_iban: Option<String>,
    pub purpose: Option<String>,
    pub note: Option<String>,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub category_color: Option<String>,
    pub category_builtin: bool,
    pub category_kind: Option<String>,
    pub category_source: Option<String>,
    pub category_locked: bool,
    pub rule_id: Option<String>,
    pub rule_name: Option<String>,
    pub name: Option<String>,
    pub contract_id: Option<String>,
    pub contract_name: Option<String>,
    pub contract_locked: bool,
    pub transfer_peer_id: Option<String>,
    pub refund_peer_id: Option<String>,
    pub transfer_account_id: Option<String>,
    pub transfer_account_name: Option<String>,
    pub status: String,
    pub source: String,
    pub imported: bool,
    pub mirror: bool,
    pub learned: usize,
    pub renamed: usize,
}

const SELECT: &str = "SELECT t.id, t.account_id, a.name, a.color, t.date, t.value_date, t.amount_cents, t.currency, t.counterparty,
        t.counterparty_iban, t.purpose, t.note, t.category_id, c.name, c.color, COALESCE(c.builtin, 0), c.kind, t.contract_id, k.name,
        t.transfer_peer_id, p.account_id, pa.name, t.status, t.source, t.category_source, t.rule_id, r.name, t.name, t.refund_peer_id,
        t.category_locked, t.contract_locked, t.source <> 'manual', t.mirror
    FROM transactions t
    JOIN accounts a ON a.id = t.account_id
    LEFT JOIN categories c ON c.id = t.category_id
    LEFT JOIN contracts k ON k.id = t.contract_id
    LEFT JOIN transactions p ON p.id = t.transfer_peer_id
    LEFT JOIN accounts pa ON pa.id = p.account_id
    LEFT JOIN rules r ON r.id = t.rule_id";

fn row(r: &Row) -> rusqlite::Result<Transaction> {
    Ok(Transaction {
        id: r.get(0)?,
        account_id: r.get(1)?,
        account_name: r.get(2)?,
        account_color: r.get(3)?,
        date: r.get(4)?,
        value_date: r.get(5)?,
        amount_cents: r.get(6)?,
        currency: r.get(7)?,
        counterparty: r.get(8)?,
        counterparty_iban: r.get(9)?,
        purpose: r.get(10)?,
        note: r.get(11)?,
        category_id: r.get(12)?,
        category_name: r.get(13)?,
        category_color: r.get(14)?,
        category_builtin: r.get(15)?,
        category_kind: r.get(16)?,
        contract_id: r.get(17)?,
        contract_name: r.get(18)?,
        contract_locked: r.get(30)?,
        transfer_peer_id: r.get(19)?,
        refund_peer_id: r.get(28)?,
        transfer_account_id: r.get(20)?,
        transfer_account_name: r.get(21)?,
        status: r.get(22)?,
        source: r.get(23)?,
        category_source: r.get(24)?,
        category_locked: r.get(29)?,
        rule_id: r.get(25)?,
        rule_name: r.get(26)?,
        name: r.get(27)?,
        imported: r.get(31)?,
        mirror: r.get(32)?,
        learned: 0,
        renamed: 0,
    })
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct TransactionFilter {
    pub search: String,
    pub account_ids: Vec<String>,
    pub category_ids: Vec<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub kinds: Vec<String>,
    pub uncategorized: bool,
    pub contract_id: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct TransactionPage {
    pub items: Vec<Transaction>,
    pub total_count: i64,
    pub excluded_count: i64,
    pub income_cents: i64,
    pub expense_cents: i64,
}

pub const IS_TRANSFER: &str = "(t.transfer_peer_id IS NOT NULL OR EXISTS (SELECT 1 FROM categories tc WHERE tc.id = t.category_id AND tc.kind = 'transfer'))";
const IS_LIST_TRANSFER: &str = "(t.transfer_peer_id IS NOT NULL OR EXISTS (SELECT 1 FROM categories tc WHERE tc.id = t.category_id AND tc.kind = 'transfer' AND tc.id <> 'savings'))";
pub const IS_REFUND: &str = "(t.amount_cents > 0 AND (t.refund_peer_id IS NOT NULL OR coalesce(t.category_id, '') = 'refunds'))";

fn where_clause(f: &TransactionFilter) -> AppResult<(String, Vec<Value>)> {
    let mut parts: Vec<String> = Vec::new();
    let mut args: Vec<Value> = Vec::new();
    let arg = |v: Value, args: &mut Vec<Value>| {
        args.push(v);
        format!("?{}", args.len())
    };
    let search = f.search.trim();
    if !search.is_empty() {
        let p = arg(Value::Text(format!("%{search}%")), &mut args);
        parts.push(format!(
            "(t.counterparty LIKE {p} OR t.name LIKE {p} OR t.purpose LIKE {p} OR t.note LIKE {p} OR t.counterparty_iban LIKE {p})"
        ));
    }
    if !f.account_ids.is_empty() {
        let p = arg(
            Value::Text(serde_json::to_string(&f.account_ids)?),
            &mut args,
        );
        parts.push(format!(
            "t.account_id IN (SELECT value FROM json_each({p}))"
        ));
    }
    if !f.category_ids.is_empty() {
        let p = arg(
            Value::Text(serde_json::to_string(&f.category_ids)?),
            &mut args,
        );
        let none = if f.uncategorized {
            "t.category_id IS NULL OR "
        } else {
            ""
        };
        parts.push(format!(
            "({none}t.category_id IN (SELECT id FROM categories WHERE id IN (SELECT value FROM json_each({p})) OR parent_id IN (SELECT value FROM json_each({p}))))"
        ));
    }
    if let Some(from) = f.from.as_deref().filter(|s| !s.is_empty()) {
        let p = arg(Value::Text(iso(date_arg(from)?)), &mut args);
        parts.push(format!("t.date >= {p}"));
    }
    if let Some(to) = f.to.as_deref().filter(|s| !s.is_empty()) {
        let p = arg(Value::Text(iso(date_arg(to)?)), &mut args);
        parts.push(format!("t.date <= {p}"));
    }
    let mut kinds: Vec<String> = f
        .kinds
        .iter()
        .filter_map(|k| match k.as_str() {
            "in" => Some(format!("(t.amount_cents > 0 AND NOT {IS_LIST_TRANSFER})")),
            "out" => Some(format!("(t.amount_cents < 0 AND NOT {IS_LIST_TRANSFER})")),
            "transfer" => Some(IS_TRANSFER.to_string()),
            _ => None,
        })
        .collect();
    kinds.sort();
    kinds.dedup();
    if !kinds.is_empty() && kinds.len() < 3 {
        parts.push(format!("({})", kinds.join(" OR ")));
    }
    if f.uncategorized && f.category_ids.is_empty() {
        parts.push("t.category_id IS NULL".into());
    }
    if let Some(contract) = f.contract_id.as_deref().filter(|s| !s.is_empty()) {
        let p = arg(Value::Text(contract.to_string()), &mut args);
        parts.push(format!("t.contract_id = {p}"));
    }
    let clause = if parts.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", parts.join(" AND "))
    };
    Ok((clause, args))
}

pub fn list_transactions(
    conn: &Connection,
    filter: TransactionFilter,
) -> AppResult<TransactionPage> {
    let (clause, args) = where_clause(&filter)?;
    let (total_count, excluded_count, income_cents, expense_cents): (i64, i64, i64, i64) = conn.query_row(
        &format!(
            "SELECT COUNT(*),
                    COALESCE(SUM(CASE WHEN {IS_TRANSFER} THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN t.amount_cents > 0 AND NOT {IS_TRANSFER} AND NOT {IS_REFUND} THEN t.amount_cents END), 0),
                    COALESCE(SUM(CASE WHEN t.amount_cents < 0 AND NOT {IS_TRANSFER} THEN -t.amount_cents END), 0)
                    - COALESCE(SUM(CASE WHEN {IS_REFUND} THEN t.amount_cents END), 0)
             FROM transactions t{clause}"
        ),
        params_from_iter(args.iter()),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let limit = filter.limit.unwrap_or(100).clamp(1, 1000);
    let offset = filter.offset.unwrap_or(0).max(0);
    let mut stmt = conn.prepare(&format!("{SELECT}{clause} ORDER BY t.date DESC, t.created_at DESC, t.id LIMIT {limit} OFFSET {offset}"))?;
    let items = stmt
        .query_map(params_from_iter(args.iter()), row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(TransactionPage {
        items,
        total_count,
        excluded_count,
        income_cents,
        expense_cents,
    })
}

pub fn get_transaction(conn: &Connection, id: String) -> AppResult<Transaction> {
    conn.query_row(&format!("{SELECT} WHERE t.id = ?1"), params![id], row)
        .optional()?
        .ok_or_else(|| msg(tr!("Transaction not found", "Buchung nicht gefunden")))
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TransactionInput {
    pub id: Option<String>,
    pub account_id: String,
    pub date: String,
    pub value_date: Option<String>,
    pub amount_cents: i64,
    pub counterparty: Option<String>,
    pub counterparty_iban: Option<String>,
    pub purpose: Option<String>,
    pub note: Option<String>,
    pub category_id: Option<String>,
    pub contract_id: Option<String>,
    pub status: Option<String>,
    pub transfer_account_id: Option<String>,
    pub name: Option<String>,
}

struct Stored {
    category: Option<String>,
    locked: bool,
    contract: Option<String>,
    name: Option<String>,
    imported: bool,
    raw: Raw,
}

#[derive(PartialEq)]
struct Raw {
    account: String,
    date: String,
    value_date: Option<String>,
    amount: i64,
    counterparty: Option<String>,
    iban: Option<String>,
    purpose: Option<String>,
}

fn stored(conn: &Connection, id: &str) -> AppResult<Option<Stored>> {
    Ok(conn
        .query_row(
            "SELECT t.category_id, t.category_locked, t.contract_id, t.name, t.source <> 'manual',
                 t.account_id, t.date, t.value_date, t.amount_cents, t.counterparty, t.counterparty_iban, t.purpose
             FROM transactions t WHERE t.id = ?1",
            params![id],
            |r| {
                Ok(Stored {
                    category: r.get(0)?,
                    locked: r.get(1)?,
                    contract: r.get(2)?,
                    name: r.get(3)?,
                    imported: r.get(4)?,
                    raw: Raw {
                        account: r.get(5)?,
                        date: r.get(6)?,
                        value_date: r.get(7)?,
                        amount: r.get(8)?,
                        counterparty: clean(r.get(9)?),
                        iban: clean(r.get(10)?),
                        purpose: clean(r.get(11)?),
                    },
                })
            },
        )
        .optional()?)
}

fn named(conn: &Connection, name: &str, except: &str) -> AppResult<usize> {
    Ok(conn.query_row(
        "SELECT count(*) FROM transactions WHERE name = ?1 AND id <> ?2",
        params![name, except],
        |r| r.get::<_, i64>(0).map(|n| n as usize),
    )?)
}

fn currency_of(conn: &Connection, account_id: &str) -> AppResult<String> {
    conn.query_row(
        "SELECT currency FROM accounts WHERE id = ?1",
        params![account_id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| msg(tr!("Account not found", "Konto nicht gefunden")))
}

pub fn save_transaction(conn: &Connection, input: TransactionInput) -> AppResult<Transaction> {
    let date = iso(date_arg(&input.date)?);
    let value_date = match clean(input.value_date) {
        Some(v) => Some(iso(date_arg(&v)?)),
        None => None,
    };
    if input.amount_cents == 0 {
        return Err(msg(tr!("Amount is missing", "Betrag fehlt")));
    }
    let status = match input.status.as_deref() {
        Some("pending") => "pending",
        _ => "booked",
    };
    let currency = currency_of(conn, &input.account_id)?;
    let transfer_account = clean(input.transfer_account_id);
    if transfer_account.as_deref() == Some(input.account_id.as_str()) {
        return Err(msg(tr!(
            "Choose a different account for the transfer",
            "Für die Umbuchung ein anderes Konto wählen"
        )));
    }
    let category = clean(input.category_id)
        .or_else(|| transfer_account.as_ref().map(|_| "transfer".to_string()));
    if let Some(id) = &category {
        let kind: Option<String> = conn
            .query_row(
                "SELECT kind FROM categories WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        let fits = match kind.as_deref() {
            Some("income") => input.amount_cents > 0,
            Some("expense") => input.amount_cents < 0,
            Some("transfer") => true,
            _ => false,
        };
        if !fits {
            return Err(msg(tr!(
                "Category does not match the booking direction",
                "Kategorie passt nicht zur Buchungsrichtung"
            )));
        }
    }
    let stored = match &input.id {
        Some(id) => stored(conn, id)?,
        None => None,
    };
    let locked = match &stored {
        Some(s) if s.category == category => s.locked,
        Some(s) if s.category.is_some() && category.is_none() => true,
        _ => category.is_some(),
    };
    let taught = locked
        && category.is_some()
        && transfer_account.is_none()
        && stored.as_ref().is_none_or(|s| s.category != category);
    let contract = clean(input.contract_id);
    let contract_locked = stored.as_ref().is_some_and(|s| s.contract != contract);
    let (counterparty, iban, purpose, note) = (
        clean(input.counterparty),
        clean(input.counterparty_iban),
        clean(input.purpose),
        clean(input.note),
    );
    let raw = Raw {
        account: input.account_id.clone(),
        date: date.clone(),
        value_date: value_date.clone(),
        amount: input.amount_cents,
        counterparty: counterparty.clone(),
        iban: iban.clone(),
        purpose: purpose.clone(),
    };
    if stored.as_ref().is_some_and(|s| s.imported && s.raw != raw) {
        return Err(msg(tr!(
            "Bank data of imported bookings cannot be changed",
            "Bankdaten importierter Buchungen lassen sich nicht ändern"
        )));
    }
    let name = clean(input.name);
    let unname = name.is_none()
        && transfer_account.is_none()
        && stored.as_ref().is_some_and(|s| s.name.is_some());
    let rename = name.filter(|n| {
        transfer_account.is_none() && stored.as_ref().is_some_and(|s| s.name.as_ref() != Some(n))
    });
    let now = now_ts();
    let tx = conn.unchecked_transaction()?;
    let id = match input.id {
        Some(id) => {
            let changed = tx.execute(
                "UPDATE transactions SET account_id = ?2, date = ?3, value_date = ?4, amount_cents = ?5, currency = ?6, counterparty = ?7,
                     counterparty_iban = ?8, purpose = ?9, note = ?10, category_id = ?11, category_locked = ?12, contract_id = ?13,
                     contract_locked = CASE WHEN ?16 THEN 1 ELSE contract_locked END, status = ?14, updated_at = ?15
                 WHERE id = ?1",
                params![id, input.account_id, date, value_date, input.amount_cents, currency, counterparty, iban, purpose, note, category, locked, contract, status, now, contract_locked],
            )?;
            if changed == 0 {
                return Err(msg(tr!("Transaction not found", "Buchung nicht gefunden")));
            }
            id
        }
        None => {
            let id = new_id();
            tx.execute(
                "INSERT INTO transactions (id, account_id, date, value_date, amount_cents, currency, counterparty, counterparty_iban, purpose,
                     note, category_id, category_locked, contract_id, contract_locked, status, source, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0, ?14, 'manual', ?15, ?15)",
                params![id, input.account_id, date, value_date, input.amount_cents, currency, counterparty, iban, purpose, note, category, locked, contract, status, now],
            )?;
            id
        }
    };
    sync_peer(&tx, &id, transfer_account.as_deref())?;
    if transfer_account.is_none() {
        crate::rules::apply_to(&tx, std::slice::from_ref(&id))?;
    }
    crate::refunds::link_new(&tx, std::slice::from_ref(&id))?;
    let before = match &rename {
        Some(name) => named(&tx, name, &id)?,
        None => 0,
    };
    if let Some(name) = &rename {
        crate::rules::rename(&tx, &id, name)?;
    }
    if unname {
        crate::rules::unname(&tx, &id)?;
    }
    let taught = taught && crate::rules::teach(&tx, &id)?;
    let changed = if taught || rename.is_some() || unname {
        crate::rules::reapply(&tx)?
    } else {
        0
    };
    let renamed = match &rename {
        Some(name) => {
            let current: Option<String> = tx.query_row(
                "SELECT name FROM transactions WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            if current.as_ref() != Some(name) {
                return Err(msg(tr!(
                    "The name could not be applied to this booking",
                    "Der Name ließ sich für diese Buchung nicht übernehmen"
                )));
            }
            named(&tx, name, &id)?.saturating_sub(before)
        }
        None => 0,
    };
    tx.commit()?;
    Ok(Transaction {
        learned: if taught { changed } else { 0 },
        renamed,
        ..get_transaction(conn, id)?
    })
}

fn sync_peer(conn: &Connection, id: &str, transfer_account: Option<&str>) -> AppResult<()> {
    let (peer, own_mirror): (Option<String>, bool) = conn.query_row(
        "SELECT transfer_peer_id, mirror FROM transactions WHERE id = ?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if let Some(peer) = peer {
        let (peer_mirror, peer_manual, there): (bool, bool, String) = conn.query_row(
            "SELECT mirror, source = 'manual', account_id FROM transactions WHERE id = ?1",
            params![peer],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let follows = peer_mirror || (own_mirror && peer_manual);
        match transfer_account {
            None if peer_mirror => {
                conn.execute(
                    "UPDATE transactions SET transfer_peer_id = NULL WHERE id = ?1",
                    params![id],
                )?;
                conn.execute("DELETE FROM transactions WHERE id = ?1", params![peer])?;
                return Ok(());
            }
            Some(account) if follows => {
                let currency = currency_of(conn, account)?;
                conn.execute(
                    "UPDATE transactions SET account_id = ?2, currency = ?3, date = s.date, value_date = s.value_date, amount_cents = -s.amount_cents,
                         status = s.status, category_id = s.category_id, category_locked = 1, note = s.note, counterparty = s.counterparty,
                         purpose = s.purpose, updated_at = s.updated_at
                     FROM (SELECT * FROM transactions WHERE id = ?4) AS s
                     WHERE transactions.id = ?1",
                    params![peer, account, currency, id],
                )?;
                return Ok(());
            }
            Some(account) if account == there => return Ok(()),
            _ => release(conn, id, &peer)?,
        }
    }
    if let Some(account) = transfer_account {
        let currency = currency_of(conn, account)?;
        let peer = new_id();
        conn.execute(
            "INSERT INTO transactions (id, account_id, date, value_date, amount_cents, currency, counterparty, purpose, note, category_id,
                 category_locked, status, source, transfer_peer_id, mirror, created_at, updated_at)
             SELECT ?1, ?2, date, value_date, -amount_cents, ?3, counterparty, purpose, note, category_id, 1, status, 'manual', id, 1, created_at, updated_at
             FROM transactions WHERE id = ?4",
            params![peer, account, currency, id],
        )?;
        conn.execute(
            "UPDATE transactions SET transfer_peer_id = ?2 WHERE id = ?1",
            params![id, peer],
        )?;
    }
    Ok(())
}

pub(crate) fn release(conn: &Connection, id: &str, peer: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE transactions SET transfer_peer_id = NULL, mirror = 0 WHERE id IN (?1, ?2)",
        params![id, peer],
    )?;
    uncategorize_transfer(conn, peer)
}

pub(crate) fn uncategorize_transfer(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE transactions SET category_id = NULL, category_locked = 0, category_source = NULL
         WHERE id = ?1 AND category_id = 'transfer'",
        params![id],
    )?;
    crate::rules::apply_to(conn, &[id.to_string()])?;
    Ok(())
}

pub fn reset_transactions(conn: &Connection, ids: Vec<String>) -> AppResult<usize> {
    let tx = conn.unchecked_transaction()?;
    let json = serde_json::to_string(&ids)?;
    let changed = tx.execute(
        "UPDATE transactions SET name = NULL, category_id = NULL, category_source = NULL, rule_id = NULL,
             category_locked = 0, contract_id = NULL, contract_locked = 0, updated_at = ?2
         WHERE id IN (SELECT value FROM json_each(?1))",
        params![json, now_ts()],
    )?;
    crate::rules::apply_to(&tx, &ids)?;
    tx.commit()?;
    Ok(changed as usize)
}

pub fn reset_transaction(conn: &Connection, id: String) -> AppResult<()> {
    if reset_transactions(conn, vec![id])? == 0 {
        return Err(msg(tr!("Transaction not found", "Buchung nicht gefunden")));
    }
    Ok(())
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Deleted {
    pub deleted: Vec<String>,
    pub peers_deleted: Vec<String>,
    pub peers_unlinked: Vec<String>,
}

pub fn delete_transactions(conn: &Connection, ids: Vec<String>) -> AppResult<Deleted> {
    let tx = conn.unchecked_transaction()?;
    let mut out = Deleted::default();
    for id in &ids {
        let peer: Option<(String, bool)> = tx
            .query_row(
                "SELECT p.id, p.mirror FROM transactions t JOIN transactions p ON p.id = t.transfer_peer_id WHERE t.id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match peer {
            Some((peer, true)) => {
                let gone = tx.execute("DELETE FROM transactions WHERE id = ?1", params![peer])?;
                out.peers_deleted.extend((gone > 0).then_some(peer));
            }
            Some((peer, false)) => {
                release(&tx, id, &peer)?;
                out.peers_unlinked.push(peer);
            }
            None => {}
        }
        if tx.execute("DELETE FROM transactions WHERE id = ?1", params![id])? > 0 {
            out.deleted.push(id.clone());
        }
    }
    out.peers_unlinked.retain(|p| !out.deleted.contains(p));
    tx.commit()?;
    Ok(out)
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct BulkEdit {
    pub ids: Vec<String>,
    pub set_category: bool,
    pub category_id: Option<String>,
    pub set_contract: bool,
    pub contract_id: Option<String>,
}

pub fn bulk_edit(conn: &Connection, edit: BulkEdit) -> AppResult<usize> {
    let tx = conn.unchecked_transaction()?;
    let category = clean(edit.category_id);
    let contract = clean(edit.contract_id);
    let mut taught = Vec::new();
    for id in &edit.ids {
        if edit.set_category {
            tx.execute(
                "UPDATE transactions SET category_locked = CASE WHEN ?2 IS NOT NULL OR category_id IS NOT NULL THEN 1 ELSE category_locked END,
                     category_id = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, category, now_ts()],
            )?;
            if category.is_some() {
                taught.push(id.clone());
            }
        }
        if edit.set_contract {
            tx.execute(
                "UPDATE transactions SET contract_id = ?2, contract_locked = 1, updated_at = ?3 WHERE id = ?1",
                params![id, contract, now_ts()],
            )?;
        }
    }
    let mut learned = false;
    for id in taught {
        learned |= crate::rules::teach(&tx, &id)?;
    }
    if learned {
        crate::rules::reapply(&tx)?;
    } else if edit.set_category {
        crate::rules::apply_to(&tx, &edit.ids)?;
    }
    tx.commit()?;
    Ok(edit.ids.len())
}

#[derive(Debug, Serialize, PartialEq)]
pub struct CategorySpend {
    pub id: Option<String>,
    pub name: Option<String>,
    pub color: Option<String>,
    pub builtin: bool,
    pub cents: i64,
}

pub fn spending_by_category(
    conn: &Connection,
    from: String,
    to: String,
) -> AppResult<Vec<CategorySpend>> {
    let (from, to) = (iso(date_arg(&from)?), iso(date_arg(&to)?));
    let mut stmt = conn.prepare(&format!(
        "SELECT COALESCE(p.id, c.id), COALESCE(p.name, c.name), COALESCE(p.color, c.color), COALESCE(p.builtin, c.builtin, 0), SUM(-t.amount_cents)
         FROM transactions t
         LEFT JOIN categories c ON c.id = t.category_id
         LEFT JOIN categories p ON p.id = c.parent_id
         WHERE t.amount_cents < 0 AND t.date BETWEEN ?1 AND ?2 AND NOT {IS_TRANSFER}
         GROUP BY 1 ORDER BY 5 DESC"
    ))?;
    let rows = stmt.query_map(params![from, to], |r| {
        Ok(CategorySpend {
            id: r.get(0)?,
            name: r.get(1)?,
            color: r.get(2)?,
            builtin: r.get(3)?,
            cents: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Debug, Serialize, PartialEq)]
pub struct MonthFlow {
    pub month: String,
    pub income_cents: i64,
    pub expense_cents: i64,
}

pub fn cashflow(conn: &Connection, from: String, to: String) -> AppResult<Vec<MonthFlow>> {
    let (from, to) = (iso(date_arg(&from)?), iso(date_arg(&to)?));
    let mut stmt = conn.prepare(&format!(
        "SELECT substr(t.date, 1, 7),
                COALESCE(SUM(CASE WHEN t.amount_cents > 0 AND NOT {IS_REFUND} THEN t.amount_cents END), 0),
                COALESCE(SUM(CASE WHEN t.amount_cents < 0 THEN -t.amount_cents END), 0)
                - COALESCE(SUM(CASE WHEN {IS_REFUND} THEN t.amount_cents END), 0)
         FROM transactions t
         WHERE t.date BETWEEN ?1 AND ?2 AND NOT {IS_TRANSFER}
         GROUP BY 1 ORDER BY 1"
    ))?;
    let rows = stmt.query_map(params![from, to], |r| {
        Ok(MonthFlow {
            month: r.get(0)?,
            income_cents: r.get(1)?,
            expense_cents: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Debug, Serialize, PartialEq)]
pub struct CategoryFlow {
    pub month: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub color: Option<String>,
    pub builtin: bool,
    pub income_cents: i64,
    pub expense_cents: i64,
}

pub fn category_flow(conn: &Connection, from: String, to: String) -> AppResult<Vec<CategoryFlow>> {
    let (from, to) = (iso(date_arg(&from)?), iso(date_arg(&to)?));
    let mut stmt = conn.prepare(&format!(
        "SELECT substr(t.date, 1, 7), COALESCE(p.id, c.id), COALESCE(p.name, c.name), COALESCE(p.color, c.color), COALESCE(p.builtin, c.builtin, 0),
                COALESCE(SUM(CASE WHEN t.amount_cents > 0 AND NOT {IS_REFUND} THEN t.amount_cents END), 0),
                COALESCE(SUM(CASE WHEN t.amount_cents < 0 THEN -t.amount_cents END), 0)
         FROM transactions t
         LEFT JOIN categories c ON c.id = t.category_id
         LEFT JOIN categories p ON p.id = c.parent_id
         WHERE t.date BETWEEN ?1 AND ?2 AND NOT {IS_TRANSFER}
         GROUP BY 1, 2 ORDER BY 1, 2"
    ))?;
    let rows = stmt.query_map(params![from, to], |r| {
        Ok(CategoryFlow {
            month: r.get(0)?,
            id: r.get(1)?,
            name: r.get(2)?,
            color: r.get(3)?,
            builtin: r.get(4)?,
            income_cents: r.get(5)?,
            expense_cents: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Debug, Serialize, PartialEq)]
pub struct CounterpartyFlow {
    pub name: String,
    pub income_cents: i64,
    pub expense_cents: i64,
    pub count: i64,
}

pub fn top_counterparties(
    conn: &Connection,
    from: String,
    to: String,
) -> AppResult<Vec<CounterpartyFlow>> {
    let (from, to) = (iso(date_arg(&from)?), iso(date_arg(&to)?));
    let mut stmt = conn.prepare(&format!(
        "WITH g AS (
           SELECT MIN(coalesce(t.name, t.counterparty)) AS name,
                  COALESCE(SUM(CASE WHEN t.amount_cents > 0 AND NOT {IS_REFUND} THEN t.amount_cents END), 0) AS income,
                  COALESCE(SUM(CASE WHEN t.amount_cents < 0 THEN -t.amount_cents END), 0) AS expense,
                  COUNT(*) AS n
           FROM transactions t
           WHERE t.date BETWEEN ?1 AND ?2 AND coalesce(t.name, t.counterparty) IS NOT NULL AND NOT {IS_TRANSFER} AND NOT {IS_REFUND}
           GROUP BY coalesce(t.name, t.counterparty) COLLATE NOCASE
         ), r AS (
           SELECT *, ROW_NUMBER() OVER (ORDER BY income DESC) AS ri, ROW_NUMBER() OVER (ORDER BY expense DESC) AS re FROM g
         )
         SELECT name, income, expense, n FROM r
         WHERE (ri <= 10 AND income > 0) OR (re <= 10 AND expense > 0)
         ORDER BY income + expense DESC, name"
    ))?;
    let rows = stmt.query_map(params![from, to], |r| {
        Ok(CounterpartyFlow {
            name: r.get(0)?,
            income_cents: r.get(1)?,
            expense_cents: r.get(2)?,
            count: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn counterparties(conn: &Connection) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT coalesce(name, counterparty) AS n FROM transactions WHERE n IS NOT NULL GROUP BY n COLLATE NOCASE ORDER BY COUNT(*) DESC, n LIMIT 300",
    )?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::db::open_in_memory;

    pub fn account(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO accounts (id, name, kind, created_at) VALUES (?1, ?1, 'checking', '')",
            params![id],
        )
        .unwrap();
    }

    pub fn input(account: &str, date: &str, cents: i64, counterparty: &str) -> TransactionInput {
        TransactionInput {
            id: None,
            account_id: account.into(),
            date: date.into(),
            value_date: None,
            amount_cents: cents,
            counterparty: Some(counterparty.into()),
            counterparty_iban: None,
            purpose: None,
            note: None,
            category_id: None,
            contract_id: None,
            status: None,
            transfer_account_id: None,
            name: None,
        }
    }

    fn edit(tx: &Transaction) -> TransactionInput {
        TransactionInput {
            id: Some(tx.id.clone()),
            account_id: tx.account_id.clone(),
            date: tx.date.clone(),
            value_date: tx.value_date.clone(),
            amount_cents: tx.amount_cents,
            counterparty: tx.counterparty.clone(),
            counterparty_iban: tx.counterparty_iban.clone(),
            purpose: tx.purpose.clone(),
            note: tx.note.clone(),
            category_id: tx.category_id.clone(),
            contract_id: tx.contract_id.clone(),
            status: Some(tx.status.clone()),
            transfer_account_id: tx.transfer_account_id.clone(),
            name: tx.name.clone(),
        }
    }

    fn imported(conn: &Connection, input: TransactionInput) -> Transaction {
        let saved = save_transaction(conn, input).unwrap();
        conn.execute(
            "UPDATE transactions SET source = 'csv' WHERE id = ?1",
            params![saved.id],
        )
        .unwrap();
        get_transaction(conn, saved.id).unwrap()
    }

    #[test]
    fn imported_bookings_keep_their_bank_data() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let tx = imported(
            &conn,
            input("giro", "2026-02-01", -890, "Café Kranich 0815"),
        );
        assert!(tx.imported);
        let mut amount = edit(&tx);
        amount.amount_cents = -900;
        assert!(save_transaction(&conn, amount).is_err());
        let mut recipient = edit(&tx);
        recipient.counterparty = Some("Kranich".into());
        assert!(save_transaction(&conn, recipient).is_err());
        let mut category = edit(&tx);
        category.category_id = Some("hobbies".into());
        let saved = save_transaction(&conn, category).unwrap();
        assert_eq!(saved.category_id.as_deref(), Some("hobbies"));
        assert_eq!(saved.amount_cents, -890);
    }

    #[test]
    fn renaming_a_booking_names_the_others_from_that_recipient() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let first = save_transaction(
            &conn,
            input("giro", "2026-02-01", -890, "Café Kranich 0815"),
        )
        .unwrap();
        let second = save_transaction(
            &conn,
            input("giro", "2026-02-08", -1240, "CAFÉ KRANICH 0816"),
        )
        .unwrap();
        let income =
            save_transaction(&conn, input("giro", "2026-02-09", 500, "Café Kranich")).unwrap();
        let mut renamed = edit(&first);
        renamed.name = Some("Kranich".into());
        let saved = save_transaction(&conn, renamed).unwrap();
        assert_eq!(saved.name.as_deref(), Some("Kranich"));
        assert_eq!(saved.renamed, 1);
        assert_eq!(
            get_transaction(&conn, second.id).unwrap().name.as_deref(),
            Some("Kranich")
        );
        assert_ne!(
            get_transaction(&conn, income.id).unwrap().name.as_deref(),
            Some("Kranich")
        );
        let rule: (String, String) = conn
            .query_row("SELECT set_name, origin FROM rules", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(rule, ("Kranich".into(), "rename".into()));
        let again = save_transaction(&conn, edit(&saved)).unwrap();
        assert_eq!(again.renamed, 0);
        let mut cleared = edit(&again);
        cleared.name = None;
        let cleared = save_transaction(&conn, cleared).unwrap();
        assert_ne!(cleared.name.as_deref(), Some("Kranich"));
        assert!(cleared.name.is_some(), "falls back to the automatic name");
    }

    #[test]
    fn bookings_without_recipient_or_purpose_keep_their_name() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut row = input("giro", "2026-03-31", 125, "");
        row.counterparty = None;
        let tx = save_transaction(&conn, row).unwrap();
        let mut renamed = edit(&tx);
        renamed.name = Some("Erstattung Arbeitgeber".into());
        save_transaction(&conn, renamed).unwrap();
        crate::rules::reapply(&conn).unwrap();
        assert_eq!(
            get_transaction(&conn, tx.id).unwrap().name.as_deref(),
            Some("Erstattung Arbeitgeber")
        );
    }

    #[test]
    fn refunds_can_be_renamed() {
        let conn = open_in_memory();
        account(&conn, "pp");
        let payment = save_transaction(
            &conn,
            input(
                "pp",
                "2026-10-16",
                -14960,
                "MODEHAUS NORD powered by Beispiel Payments",
            ),
        )
        .unwrap();
        let mut back = input(
            "pp",
            "2026-10-28",
            14960,
            "MODEHAUS NORD powered by Beispiel Payments",
        );
        back.purpose = Some("Rückzahlung".into());
        back.category_id = Some("refunds".into());
        let refund = save_transaction(&conn, back).unwrap();
        crate::refunds::link_refunds(&conn, payment.id.clone(), refund.id.clone()).unwrap();
        let refund = get_transaction(&conn, refund.id).unwrap();
        let mut renamed = edit(&refund);
        renamed.name = Some("Modehaus Nord".into());
        let saved = save_transaction(&conn, renamed).unwrap();
        assert_eq!(saved.name.as_deref(), Some("Modehaus Nord"));
        assert_eq!(saved.category_id.as_deref(), Some("refunds"));
    }

    #[test]
    fn renaming_adjusts_the_rule_that_names_the_booking() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut row = input("giro", "2026-03-01", -1200, "Kiosk Sonne");
        row.purpose = Some("Kartenzahlung Filiale 12".into());
        let tx = save_transaction(&conn, row).unwrap();
        conn.execute(
            "INSERT INTO rules (id, name, enabled, sort, match_purpose, direction, set_name, origin, created_at)
             VALUES ('filiale', 'Filiale', 1, 1, 'Filiale 12', 'out', 'Filiale', 'manual', '')",
            [],
        )
        .unwrap();
        crate::rules::reapply(&conn).unwrap();
        let tx = get_transaction(&conn, tx.id).unwrap();
        assert_eq!(tx.name.as_deref(), Some("Filiale"));
        let mut renamed = edit(&tx);
        renamed.name = Some("Kiosk am Markt".into());
        let saved = save_transaction(&conn, renamed).unwrap();
        assert_eq!(saved.name.as_deref(), Some("Kiosk am Markt"));
        let set: String = conn
            .query_row("SELECT set_name FROM rules WHERE id = 'filiale'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(set, "Kiosk am Markt");
        let count: i64 = conn
            .query_row("SELECT count(*) FROM rules", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn imported_transfers_keep_the_other_side() {
        let conn = open_in_memory();
        account(&conn, "giro");
        account(&conn, "tagesgeld");
        let out = imported(&conn, input("giro", "2026-03-01", -50000, "Tagesgeld"));
        let back = imported(&conn, input("tagesgeld", "2026-03-01", 50000, "Giro"));
        for (a, b) in [(&out.id, &back.id), (&back.id, &out.id)] {
            conn.execute(
                "UPDATE transactions SET transfer_peer_id = ?2, category_id = 'transfer', category_source = 'transfer' WHERE id = ?1",
                params![a, b],
            )
            .unwrap();
        }
        let out = get_transaction(&conn, out.id).unwrap();
        save_transaction(&conn, edit(&out)).unwrap();
        let peer = get_transaction(&conn, back.id.clone()).unwrap();
        assert_eq!(peer.counterparty.as_deref(), Some("Giro"));
        assert_eq!(peer.transfer_peer_id.as_deref(), Some(out.id.as_str()));

        account(&conn, "depot");
        let mut elsewhere = edit(&out);
        elsewhere.transfer_account_id = Some("depot".into());
        let moved = save_transaction(&conn, elsewhere).unwrap();
        let mirror = get_transaction(&conn, moved.transfer_peer_id.clone().unwrap()).unwrap();
        assert_eq!(mirror.account_id, "depot");
        assert_eq!(mirror.source, "manual");
        let peer = get_transaction(&conn, back.id.clone()).unwrap();
        assert_eq!(peer.transfer_peer_id, None);
        assert_eq!(peer.counterparty.as_deref(), Some("Giro"));

        let out = get_transaction(&conn, out.id).unwrap();
        let mut expense = edit(&out);
        expense.transfer_account_id = None;
        expense.category_id = None;
        save_transaction(&conn, expense).unwrap();
        let peer = get_transaction(&conn, back.id).unwrap();
        assert_eq!(peer.transfer_peer_id, None);
        assert_ne!(peer.category_id.as_deref(), Some("transfer"));
        assert_eq!(peer.amount_cents, 50000);
    }

    #[test]
    fn saves_and_filters_by_category_tree() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut a = input("giro", "2026-03-01", -4500, "REWE");
        a.category_id = Some("groceries".into());
        save_transaction(&conn, a).unwrap();
        let mut b = input("giro", "2026-03-02", -9000, "Trattoria");
        b.category_id = Some("dining".into());
        b.note = Some("Urlaub".into());
        save_transaction(&conn, b).unwrap();
        save_transaction(&conn, input("giro", "2026-03-03", 250000, "Arbeitgeber")).unwrap();

        let food = list_transactions(
            &conn,
            TransactionFilter {
                category_ids: vec!["food".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(food.total_count, 2);
        assert_eq!(food.expense_cents, 13500);

        let search = list_transactions(
            &conn,
            TransactionFilter {
                search: "urlaub".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(search.total_count, 1);
        let incoming = list_transactions(
            &conn,
            TransactionFilter {
                kinds: vec!["in".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(incoming.income_cents, 250000);
    }

    #[test]
    fn savings_are_listed_as_bookings_but_left_out_of_statistics() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut saving = input("giro", "2026-03-01", -10000, "Sparplan");
        saving.category_id = Some("savings".into());
        save_transaction(&conn, saving).unwrap();

        let kinds = |k: &[&str]| TransactionFilter {
            kinds: k.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let page = list_transactions(&conn, kinds(&["in", "out"])).unwrap();
        assert_eq!(page.total_count, 1);
        assert_eq!(page.excluded_count, 1);
        assert_eq!(page.income_cents, 0);
        assert_eq!(page.expense_cents, 0);
        assert_eq!(
            list_transactions(&conn, kinds(&["out"]))
                .unwrap()
                .total_count,
            1
        );
        assert_eq!(
            list_transactions(&conn, kinds(&["in"]))
                .unwrap()
                .total_count,
            0
        );
        assert_eq!(
            list_transactions(&conn, kinds(&["transfer"]))
                .unwrap()
                .total_count,
            1
        );

        let from = "2026-01-01".to_string();
        let to = "2026-12-31".to_string();
        assert!(cashflow(&conn, from.clone(), to.clone())
            .unwrap()
            .is_empty());
        assert!(spending_by_category(&conn, from.clone(), to.clone())
            .unwrap()
            .is_empty());
        assert!(category_flow(&conn, from, to).unwrap().is_empty());
    }

    #[test]
    fn refunds_reduce_spending_instead_of_counting_as_income() {
        let conn = open_in_memory();
        account(&conn, "giro");
        save_transaction(&conn, input("giro", "2026-03-01", -1000, "Beispiel Shop")).unwrap();
        save_transaction(&conn, input("giro", "2026-03-10", 700, "Beispiel Shop")).unwrap();
        let mut known_refund = input("giro", "2026-03-15", 250, "Andere Erstattung");
        known_refund.category_id = Some("refunds".into());
        save_transaction(&conn, known_refund).unwrap();

        let page = list_transactions(&conn, TransactionFilter::default()).unwrap();
        assert_eq!((page.income_cents, page.expense_cents), (0, 50));
        let from = "2026-03-01".to_string();
        let to = "2026-03-31".to_string();
        let cashflow = cashflow(&conn, from.clone(), to.clone()).unwrap();
        assert_eq!(
            (cashflow[0].income_cents, cashflow[0].expense_cents),
            (0, 50)
        );
        let categories = category_flow(&conn, from.clone(), to.clone()).unwrap();
        assert!(categories.iter().all(|c| c.income_cents == 0));
        let counterparties = top_counterparties(&conn, from, to).unwrap();
        assert!(counterparties.iter().all(|c| c.income_cents == 0));
        assert!(counterparties.iter().all(|c| c.name != "Andere Erstattung"));
    }

    #[test]
    fn transfers_create_a_linked_peer_and_are_not_income_or_expense() {
        let conn = open_in_memory();
        account(&conn, "giro");
        account(&conn, "tagesgeld");
        let mut t = input("giro", "2026-03-01", -50000, "Sparen");
        t.transfer_account_id = Some("tagesgeld".into());
        let saved = save_transaction(&conn, t).unwrap();
        let peer = get_transaction(&conn, saved.transfer_peer_id.clone().unwrap()).unwrap();
        assert_eq!(peer.amount_cents, 50000);
        assert_eq!(peer.account_id, "tagesgeld");
        assert_eq!(saved.transfer_account_id.as_deref(), Some("tagesgeld"));

        let page = list_transactions(&conn, TransactionFilter::default()).unwrap();
        assert_eq!(page.total_count, 2);
        assert_eq!(page.excluded_count, 2);
        assert_eq!(page.income_cents + page.expense_cents, 0);
        save_transaction(&conn, input("giro", "2026-03-02", -1200, "Bäcker")).unwrap();
        let kinds = |k: &[&str]| TransactionFilter {
            kinds: k.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let page = list_transactions(&conn, kinds(&["in", "out"])).unwrap();
        assert_eq!(page.total_count, 1);
        assert_eq!(page.items[0].counterparty.as_deref(), Some("Bäcker"));
        assert_eq!(
            list_transactions(&conn, kinds(&["transfer"]))
                .unwrap()
                .total_count,
            2
        );
        assert_eq!(
            list_transactions(&conn, kinds(&["out", "transfer"]))
                .unwrap()
                .total_count,
            3
        );
        assert_eq!(
            list_transactions(&conn, kinds(&["in", "in", "out"]))
                .unwrap()
                .total_count,
            1
        );

        let mut edit = input("giro", "2026-03-05", -60000, "Sparen");
        edit.id = Some(saved.id.clone());
        edit.transfer_account_id = Some("tagesgeld".into());
        save_transaction(&conn, edit).unwrap();
        let peer = get_transaction(&conn, peer.id).unwrap();
        assert_eq!(
            (peer.amount_cents, peer.date.as_str()),
            (60000, "2026-03-05")
        );

        let deleted = delete_transactions(&conn, vec![saved.id.clone()]).unwrap();
        assert_eq!(deleted.deleted, [saved.id]);
        assert_eq!(deleted.peers_deleted, [peer.id]);
        assert!(deleted.peers_unlinked.is_empty());
    }

    fn bank_transfer(conn: &Connection) -> (Transaction, Transaction) {
        account(conn, "giro");
        account(conn, "tagesgeld");
        let out = imported(conn, input("giro", "2026-03-01", -50000, "Tagesgeld"));
        let mut linked = edit(&out);
        linked.transfer_account_id = Some("tagesgeld".into());
        let out = save_transaction(conn, linked).unwrap();
        let mirror = get_transaction(conn, out.transfer_peer_id.clone().unwrap()).unwrap();
        (out, mirror)
    }

    #[test]
    fn a_created_opposite_booking_is_not_locked() {
        let conn = open_in_memory();
        let (out, mirror) = bank_transfer(&conn);
        assert!(out.imported);
        assert!(mirror.mirror && !mirror.imported);
        let mut changed = edit(&mirror);
        changed.purpose = Some("Sparen März".into());
        let saved = save_transaction(&conn, changed).unwrap();
        assert_eq!(saved.purpose.as_deref(), Some("Sparen März"));
        assert_eq!(saved.transfer_peer_id.as_deref(), Some(out.id.as_str()));
    }

    #[test]
    fn deleting_keeps_a_real_booking_on_the_other_side() {
        let conn = open_in_memory();
        let (out, mirror) = bank_transfer(&conn);
        let deleted = delete_transactions(&conn, vec![mirror.id.clone()]).unwrap();
        assert_eq!(deleted.deleted, [mirror.id]);
        assert_eq!(deleted.peers_unlinked, std::slice::from_ref(&out.id));
        let out = get_transaction(&conn, out.id).unwrap();
        assert_eq!(out.transfer_peer_id, None);
        assert_ne!(out.category_id.as_deref(), Some("transfer"));
    }

    #[test]
    fn unsetting_the_transfer_on_a_created_booking_keeps_the_bank_booking() {
        let conn = open_in_memory();
        let (out, mirror) = bank_transfer(&conn);
        let mut plain = edit(&mirror);
        plain.transfer_account_id = None;
        plain.category_id = None;
        let plain = save_transaction(&conn, plain).unwrap();
        assert!(!plain.mirror);
        let out = get_transaction(&conn, out.id).unwrap();
        assert_eq!(out.transfer_peer_id, None);
        assert_eq!(out.amount_cents, -50000);
    }

    #[test]
    fn deleting_both_sides_of_a_linked_pair_deletes_each_once() {
        let conn = open_in_memory();
        let (out, mirror) = bank_transfer(&conn);
        let deleted = delete_transactions(&conn, vec![out.id.clone(), mirror.id.clone()]).unwrap();
        assert_eq!(deleted.deleted, [out.id]);
        assert_eq!(deleted.peers_deleted, [mirror.id]);
        assert!(deleted.peers_unlinked.is_empty());
    }

    #[test]
    fn bulk_edit_sets_category() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let a = save_transaction(&conn, input("giro", "2026-03-01", -100, "A")).unwrap();
        let b = save_transaction(&conn, input("giro", "2026-03-02", -200, "B")).unwrap();
        bulk_edit(
            &conn,
            BulkEdit {
                ids: vec![a.id.clone(), b.id.clone()],
                set_category: true,
                category_id: Some("travel".into()),
                ..Default::default()
            },
        )
        .unwrap();
        for id in [a.id, b.id] {
            assert_eq!(
                get_transaction(&conn, id).unwrap().category_id.as_deref(),
                Some("travel")
            );
        }
    }

    #[test]
    fn bulk_edit_links_and_unlinks_contract() {
        let conn = open_in_memory();
        account(&conn, "giro");
        conn.execute(
            "INSERT INTO contracts (id, name, amount_cents, frequency, first_due, created_at, updated_at)
             VALUES ('phone', 'Phone', -1999, 'monthly', '2026-01-01', 'x', 'x')",
            [],
        )
        .unwrap();
        let a = save_transaction(&conn, input("giro", "2026-03-01", -1999, "Telekom")).unwrap();
        let link = |contract: Option<&str>| BulkEdit {
            ids: vec![a.id.clone()],
            set_contract: true,
            contract_id: contract.map(Into::into),
            ..Default::default()
        };
        bulk_edit(&conn, link(Some("phone"))).unwrap();
        assert_eq!(
            get_transaction(&conn, a.id.clone())
                .unwrap()
                .contract_id
                .as_deref(),
            Some("phone")
        );
        bulk_edit(&conn, link(None)).unwrap();
        crate::rules::reapply(&conn).unwrap();
        assert_eq!(
            get_transaction(&conn, a.id.clone()).unwrap().contract_id,
            None
        );
    }

    #[test]
    fn reset_clears_locks_and_reruns_detection() {
        let conn = open_in_memory();
        account(&conn, "giro");
        conn.execute(
            "INSERT INTO contracts (id, name, account_id, amount_cents, frequency, first_due, match_counterparty, created_at, updated_at)
             VALUES ('pocket', 'Taschengeld', 'giro', 35000, 'monthly', '2026-01-01', 'Freiwilligendienst Nord', 'x', 'x')",
            [],
        )
        .unwrap();
        let a = save_transaction(
            &conn,
            input("giro", "2026-03-01", 35000, "Freiwilligendienst Nord e.V."),
        )
        .unwrap();
        bulk_edit(
            &conn,
            BulkEdit {
                ids: vec![a.id.clone()],
                set_contract: true,
                contract_id: Some("pocket".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!a.category_locked && !a.contract_locked);
        let before = get_transaction(&conn, a.id.clone()).unwrap();
        assert!(before.contract_locked);
        reset_transaction(&conn, a.id.clone()).unwrap();
        let after = get_transaction(&conn, a.id.clone()).unwrap();
        assert_eq!(after.contract_id.as_deref(), Some("pocket"));
        assert!(!after.contract_locked && !after.category_locked);
    }

    #[test]
    fn reset_many_clears_locks_on_all_transactions() {
        let conn = open_in_memory();
        account(&conn, "giro");
        conn.execute(
            "INSERT INTO contracts (id, name, account_id, amount_cents, frequency, first_due, match_counterparty, created_at, updated_at)
             VALUES ('pocket', 'Taschengeld', 'giro', 35000, 'monthly', '2026-01-01', 'Freiwilligendienst Nord', 'x', 'x')",
            [],
        )
        .unwrap();
        let a = save_transaction(
            &conn,
            input("giro", "2026-03-01", 35000, "Freiwilligendienst Nord e.V."),
        )
        .unwrap();
        let b = save_transaction(
            &conn,
            input("giro", "2026-04-01", 35000, "Freiwilligendienst Nord e.V."),
        )
        .unwrap();
        bulk_edit(
            &conn,
            BulkEdit {
                ids: vec![a.id.clone(), b.id.clone()],
                set_contract: true,
                contract_id: Some("pocket".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            reset_transactions(&conn, vec![a.id.clone(), b.id.clone()]).unwrap(),
            2
        );
        let locked: Vec<bool> = conn
            .prepare("SELECT contract_locked FROM transactions WHERE id IN (?1, ?2)")
            .unwrap()
            .query_map(params![a.id, b.id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(locked, vec![false, false]);
    }

    #[test]
    fn spending_rolls_up_to_parent_categories() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (cat, cents) in [("groceries", -3000), ("dining", -2000), ("rent", -90000)] {
            let mut t = input("giro", "2026-04-10", cents, "x");
            t.category_id = Some(cat.into());
            save_transaction(&conn, t).unwrap();
        }
        save_transaction(&conn, input("giro", "2026-04-11", -500, "y")).unwrap();
        let spend = spending_by_category(&conn, "2026-04-01".into(), "2026-04-30".into()).unwrap();
        assert_eq!(spend[0].id.as_deref(), Some("housing"));
        assert_eq!(spend[1].cents, 5000);
        assert_eq!(spend.last().unwrap().id, None);
        let flow = cashflow(&conn, "2026-01-01".into(), "2026-12-31".into()).unwrap();
        assert_eq!(
            flow,
            vec![MonthFlow {
                month: "2026-04".into(),
                income_cents: 0,
                expense_cents: 95500
            }]
        );
    }

    #[test]
    fn category_flow_splits_months_and_directions() {
        let conn = open_in_memory();
        account(&conn, "giro");
        account(&conn, "tagesgeld");
        conn.execute(
            "INSERT INTO categories (id, parent_id, name, kind, color) VALUES ('food-refund', 'food', 'Food refund', 'income', '#fff')",
            [],
        )
        .unwrap();
        for (date, cat, cents) in [
            ("2026-03-05", Some("groceries"), -3000),
            ("2026-03-20", Some("dining"), -1000),
            ("2026-03-25", Some("food-refund"), 500),
            ("2026-04-01", Some("salary"), 250000),
            ("2026-04-02", None, -700),
        ] {
            let mut t = input("giro", date, cents, &format!("{date}{cents}"));
            t.category_id = cat.map(Into::into);
            save_transaction(&conn, t).unwrap();
        }
        let mut transfer = input("giro", "2026-04-03", -10000, "me");
        transfer.transfer_account_id = Some("tagesgeld".into());
        save_transaction(&conn, transfer).unwrap();

        let flow = category_flow(&conn, "2026-01-01".into(), "2026-12-31".into()).unwrap();
        let pick = |month: &str, id: Option<&str>| {
            flow.iter()
                .find(|f| f.month == month && f.id.as_deref() == id)
                .map(|f| (f.income_cents, f.expense_cents))
        };
        assert_eq!(pick("2026-03", Some("food")), Some((500, 4000)));
        assert_eq!(pick("2026-04", Some("salary")), Some((250000, 0)));
        assert_eq!(pick("2026-04", None), Some((0, 700)));
        assert_eq!(flow.len(), 3);
    }

    #[test]
    fn top_counterparties_rank_by_volume_and_skip_transfers() {
        let conn = open_in_memory();
        account(&conn, "giro");
        account(&conn, "tagesgeld");
        for (who, cents) in [
            ("Rewe", -3000),
            ("rewe", -2000),
            ("Vermieter", -90000),
            ("Arbeitgeber", 250000),
        ] {
            save_transaction(&conn, input("giro", "2026-04-10", cents, who)).unwrap();
        }
        let mut transfer = input("giro", "2026-04-11", -50000, "Sparen");
        transfer.transfer_account_id = Some("tagesgeld".into());
        save_transaction(&conn, transfer).unwrap();

        let top = top_counterparties(&conn, "2026-04-01".into(), "2026-04-30".into()).unwrap();
        let names: Vec<_> = top.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Arbeitgeber", "Vermieter", "REWE"]);
        assert_eq!(top[2].expense_cents, 5000);
        assert_eq!(top[2].count, 2);
        assert_eq!(top[0].income_cents, 250000);
    }

    #[test]
    fn rejects_zero_amount_and_same_account_transfer() {
        let conn = open_in_memory();
        account(&conn, "giro");
        assert!(save_transaction(&conn, input("giro", "2026-01-01", 0, "x")).is_err());
        let mut t = input("giro", "2026-01-01", -10, "x");
        t.transfer_account_id = Some("giro".into());
        assert!(save_transaction(&conn, t).is_err());
    }
}

#[cfg(test)]
mod regression {
    use super::tests::{account, input};
    use super::*;
    use crate::db::open_in_memory;
    use crate::rules::{save_rule, RuleInput};

    #[test]
    fn edits_keep_rule_categories_unlocked_and_clearing_sticks() {
        let conn = open_in_memory();
        account(&conn, "giro");
        save_rule(
            &conn,
            RuleInput {
                id: None,
                name: "rewe".into(),
                enabled: true,
                match_counterparty: Some("rewe".into()),
                match_purpose: None,
                match_iban: None,
                match_account_id: None,
                direction: "any".into(),
                min_cents: None,
                max_cents: None,
                set_name: None,
                set_category_id: Some("groceries".into()),
            },
        )
        .unwrap();
        let t = save_transaction(&conn, input("giro", "2026-02-01", -100, "REWE")).unwrap();
        assert_eq!(t.category_id.as_deref(), Some("groceries"));

        let mut edit = input("giro", "2026-02-01", -100, "REWE");
        edit.id = Some(t.id.clone());
        edit.category_id = Some("groceries".into());
        edit.note = Some("Wocheneinkauf".into());
        save_transaction(&conn, edit).unwrap();
        let locked: bool = conn
            .query_row(
                "SELECT category_locked FROM transactions WHERE id = ?1",
                params![t.id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!locked);

        let mut clear = input("giro", "2026-02-01", -100, "REWE");
        clear.id = Some(t.id.clone());
        assert_eq!(save_transaction(&conn, clear).unwrap().category_id, None);
    }

    #[test]
    fn rejects_a_category_that_does_not_match_the_direction() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut income = input("giro", "2026-02-01", 1900, "Krankenkasse Nord");
        income.category_id = Some("insurance".into());
        assert!(save_transaction(&conn, income).is_err());

        let mut expense = input("giro", "2026-02-01", -1900, "Krankenkasse Nord");
        expense.category_id = Some("refunds".into());
        assert!(save_transaction(&conn, expense).is_err());
    }
}

#[cfg(test)]
mod bulk_clear {
    use super::tests::{account, input};
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn clearing_many_categories_sticks() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let t = save_transaction(&conn, input("giro", "2026-02-01", -1299, "NETFLIX.COM")).unwrap();
        assert_eq!(t.category_id.as_deref(), Some("streaming"));
        bulk_edit(
            &conn,
            BulkEdit {
                ids: vec![t.id.clone()],
                set_category: true,
                ..Default::default()
            },
        )
        .unwrap();
        crate::rules::apply_rules(&conn).unwrap();
        assert_eq!(get_transaction(&conn, t.id).unwrap().category_id, None);
    }
}

#[cfg(test)]
mod uncategorized_filter {
    use super::tests::{account, input};
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn uncategorized_combines_with_categories_as_or() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut a = input("giro", "2026-01-01", -100, "A");
        a.category_id = Some("groceries".into());
        save_transaction(&conn, a).unwrap();
        save_transaction(&conn, input("giro", "2026-01-02", -200, "B")).unwrap();
        let mut c = input("giro", "2026-01-03", -300, "C");
        c.category_id = Some("rent".into());
        save_transaction(&conn, c).unwrap();
        let both = TransactionFilter {
            category_ids: vec!["food".into()],
            uncategorized: true,
            ..Default::default()
        };
        assert_eq!(list_transactions(&conn, both).unwrap().total_count, 2);
        let only = TransactionFilter {
            uncategorized: true,
            ..Default::default()
        };
        assert_eq!(list_transactions(&conn, only).unwrap().total_count, 1);
    }
}
