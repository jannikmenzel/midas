use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::util::{clean, date_arg, iso, new_id, now_ts, required};

pub const QTY: i128 = 100_000_000;
const CENTS_DIVISOR: i128 = 1_000_000_000_000;

fn div_round(n: i128, d: i128) -> i128 {
    if d == 0 {
        return 0;
    }
    let half = d.abs() / 2;
    if (n >= 0) == (d > 0) {
        (n.abs() + half) / d.abs()
    } else {
        -((n.abs() + half) / d.abs())
    }
}

pub fn value_cents(quantity: i64, price_micros: i64) -> i64 {
    div_round(quantity as i128 * price_micros as i128, CENTS_DIVISOR) as i64
}

#[derive(Debug, Clone)]
pub struct TradeRow {
    pub account_id: String,
    pub security_id: String,
    pub date: String,
    pub kind: String,
    pub quantity: i64,
    pub price_micros: i64,
    pub amount_cents: i64,
    pub fees_cents: i64,
    pub taxes_cents: i64,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Position {
    pub quantity: i64,
    pub cost_cents: i64,
    pub realized_cents: i64,
    pub dividends_cents: i64,
    pub last_price_micros: i64,
}

impl Position {
    pub fn apply(&mut self, t: &TradeRow) -> AppResult<()> {
        match t.kind.as_str() {
            "buy" => {
                self.cost_cents += value_cents(t.quantity, t.price_micros) + t.fees_cents;
                self.quantity += t.quantity;
                self.last_price_micros = t.price_micros;
            }
            "sell" => {
                if t.quantity > self.quantity {
                    return Err(msg(tr!(
                        "You cannot sell more than you hold",
                        "Du kannst nicht mehr verkaufen, als du besitzt"
                    )));
                }
                let part = div_round(
                    self.cost_cents as i128 * t.quantity as i128,
                    self.quantity as i128,
                ) as i64;
                let proceeds =
                    value_cents(t.quantity, t.price_micros) - t.fees_cents - t.taxes_cents;
                self.realized_cents += proceeds - part;
                self.cost_cents -= part;
                self.quantity -= t.quantity;
                self.last_price_micros = t.price_micros;
            }
            "dividend" => self.dividends_cents += t.amount_cents - t.taxes_cents - t.fees_cents,
            "split" => {
                self.quantity = div_round(self.quantity as i128 * t.quantity as i128, QTY) as i64;
                if self.last_price_micros > 0 {
                    self.last_price_micros =
                        div_round(self.last_price_micros as i128 * QTY, t.quantity as i128) as i64;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

pub fn positions(trades: &[TradeRow]) -> HashMap<(String, String), Position> {
    let mut out: HashMap<(String, String), Position> = HashMap::new();
    for t in trades {
        let _ = out
            .entry((t.account_id.clone(), t.security_id.clone()))
            .or_default()
            .apply(t);
    }
    out
}

pub fn load_trades(conn: &Connection) -> AppResult<Vec<TradeRow>> {
    let mut stmt = conn.prepare(
        "SELECT account_id, security_id, date, kind, quantity, price_micros, amount_cents, fees_cents, taxes_cents
         FROM trades ORDER BY date, CASE kind WHEN 'split' THEN 0 WHEN 'buy' THEN 1 ELSE 2 END, created_at, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TradeRow {
            account_id: r.get(0)?,
            security_id: r.get(1)?,
            date: r.get(2)?,
            kind: r.get(3)?,
            quantity: r.get(4)?,
            price_micros: r.get(5)?,
            amount_cents: r.get(6)?,
            fees_cents: r.get(7)?,
            taxes_cents: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Debug, Serialize)]
pub struct Security {
    pub id: String,
    pub name: String,
    pub isin: Option<String>,
    pub symbol: Option<String>,
    pub kind: String,
    pub currency: String,
    pub price_micros: Option<i64>,
    pub price_date: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SecurityInput {
    pub id: Option<String>,
    pub name: String,
    pub isin: Option<String>,
    pub symbol: Option<String>,
    pub kind: String,
    pub currency: Option<String>,
}

pub fn list_securities(conn: &Connection) -> AppResult<Vec<Security>> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.name, s.isin, s.symbol, s.kind, s.currency,
                (SELECT price_micros FROM prices p WHERE p.security_id = s.id ORDER BY date DESC LIMIT 1),
                (SELECT date FROM prices p WHERE p.security_id = s.id ORDER BY date DESC LIMIT 1)
         FROM securities s ORDER BY s.name COLLATE NOCASE",
    )?;
    let items = stmt
        .query_map([], |r| {
            Ok(Security {
                id: r.get(0)?,
                name: r.get(1)?,
                isin: r.get(2)?,
                symbol: r.get(3)?,
                kind: r.get(4)?,
                currency: r.get(5)?,
                price_micros: r.get(6)?,
                price_date: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(items)
}

pub fn valid_isin(isin: &str) -> bool {
    if isin.len() != 12
        || !isin.chars().all(|c| c.is_ascii_alphanumeric())
        || !isin[..2].chars().all(|c| c.is_ascii_alphabetic())
    {
        return false;
    }
    let digits: String = isin
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                c.to_string()
            } else {
                (c as u32 - 'A' as u32 + 10).to_string()
            }
        })
        .collect();
    let sum: u32 = digits
        .chars()
        .rev()
        .enumerate()
        .map(|(i, c)| {
            let d = c.to_digit(10).unwrap_or(0);
            if i % 2 == 1 {
                let x = d * 2;
                x / 10 + x % 10
            } else {
                d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

pub fn save_security(conn: &Connection, input: SecurityInput) -> AppResult<String> {
    let name = required(&input.name, &tr!("Name", "Name"))?;
    if !matches!(
        input.kind.as_str(),
        "stock" | "etf" | "fund" | "bond" | "crypto" | "commodity" | "other"
    ) {
        return Err(msg(tr!("Unknown asset type", "Unbekannte Anlageart")));
    }
    let isin = clean(input.isin).map(|i| i.to_uppercase().replace(' ', ""));
    if let Some(isin) = &isin {
        if !valid_isin(isin) {
            return Err(msg(tr!(
                "The ISIN {isin} is not valid",
                "Die ISIN {isin} ist ungültig"
            )));
        }
        let taken: Option<String> = conn
            .query_row(
                "SELECT id FROM securities WHERE isin = ?1",
                params![isin],
                |r| r.get(0),
            )
            .optional()?;
        if taken.is_some() && taken != input.id {
            return Err(msg(tr!(
                "A security with this ISIN already exists",
                "Ein Wertpapier mit dieser ISIN gibt es schon"
            )));
        }
    }
    let currency = clean(input.currency)
        .unwrap_or_else(|| "EUR".into())
        .to_uppercase();
    let symbol = clean(input.symbol).map(|s| s.to_uppercase());
    if let Some(symbol) = symbol.as_deref().filter(|s| !valid_symbol(s)) {
        return Err(msg(tr!(
            "The ticker {symbol} is not valid",
            "Das Kürzel {symbol} ist ungültig"
        )));
    }
    let id = match input.id {
        Some(id) => {
            conn.execute(
                "UPDATE securities SET name = ?2, isin = ?3, symbol = ?4, kind = ?5, currency = ?6 WHERE id = ?1",
                params![id, name, isin, symbol, input.kind, currency],
            )?;
            id
        }
        None => {
            let id = new_id();
            conn.execute(
                "INSERT INTO securities (id, name, isin, symbol, kind, currency, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, name, isin, symbol, input.kind, currency, now_ts()],
            )?;
            id
        }
    };
    Ok(id)
}

pub fn delete_security(conn: &Connection, id: String) -> AppResult<()> {
    conn.execute("DELETE FROM securities WHERE id = ?1", params![id])?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Trade {
    pub id: String,
    pub account_id: String,
    pub account_name: String,
    pub security_id: String,
    pub security_name: String,
    pub date: String,
    pub kind: String,
    pub quantity: i64,
    pub price_micros: i64,
    pub amount_cents: i64,
    pub fees_cents: i64,
    pub taxes_cents: i64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
pub struct TradeInput {
    pub id: Option<String>,
    pub account_id: String,
    pub security_id: String,
    pub date: String,
    pub kind: String,
    #[serde(default)]
    pub quantity: i64,
    #[serde(default)]
    pub price_micros: i64,
    #[serde(default)]
    pub amount_cents: i64,
    #[serde(default)]
    pub fees_cents: i64,
    #[serde(default)]
    pub taxes_cents: i64,
    pub note: Option<String>,
}

pub fn list_trades(conn: &Connection, security_id: Option<String>) -> AppResult<Vec<Trade>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.account_id, a.name, t.security_id, s.name, t.date, t.kind, t.quantity, t.price_micros, t.amount_cents, t.fees_cents,
                t.taxes_cents, t.note
         FROM trades t JOIN accounts a ON a.id = t.account_id JOIN securities s ON s.id = t.security_id
         WHERE ?1 IS NULL OR t.security_id = ?1
         ORDER BY t.date DESC, t.created_at DESC",
    )?;
    let rows = stmt.query_map(params![security_id], |r| {
        Ok(Trade {
            id: r.get(0)?,
            account_id: r.get(1)?,
            account_name: r.get(2)?,
            security_id: r.get(3)?,
            security_name: r.get(4)?,
            date: r.get(5)?,
            kind: r.get(6)?,
            quantity: r.get(7)?,
            price_micros: r.get(8)?,
            amount_cents: r.get(9)?,
            fees_cents: r.get(10)?,
            taxes_cents: r.get(11)?,
            note: r.get(12)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn check_trade(input: &TradeInput) -> AppResult<()> {
    let ok = match input.kind.as_str() {
        "buy" | "sell" => input.quantity > 0 && input.price_micros > 0,
        "dividend" => input.amount_cents > 0,
        "split" => input.quantity > 0,
        _ => return Err(msg(tr!("Unknown order type", "Unbekannte Orderart"))),
    };
    if !ok {
        return Err(msg(match input.kind.as_str() {
            "dividend" => tr!("Enter the dividend amount", "Betrag der Dividende angeben"),
            "split" => tr!("Enter the split ratio", "Verhältnis des Splits angeben"),
            _ => tr!("Enter quantity and price", "Stückzahl und Kurs angeben"),
        }));
    }
    if input.fees_cents < 0 || input.taxes_cents < 0 {
        return Err(msg(tr!(
            "Fees and taxes cannot be negative",
            "Gebühren und Steuern dürfen nicht negativ sein"
        )));
    }
    Ok(())
}

pub fn save_trade(conn: &Connection, input: TradeInput) -> AppResult<String> {
    check_trade(&input)?;
    let date = iso(date_arg(&input.date)?);
    let note = clean(input.note.clone());
    let tx = conn.unchecked_transaction()?;
    let previous = match &input.id {
        Some(id) => pair_of(&tx, id)?,
        None => None,
    };
    let id = match &input.id {
        Some(id) => {
            tx.execute(
                "UPDATE trades SET account_id = ?2, security_id = ?3, date = ?4, kind = ?5, quantity = ?6, price_micros = ?7, amount_cents = ?8,
                     fees_cents = ?9, taxes_cents = ?10, note = ?11
                 WHERE id = ?1",
                params![id, input.account_id, input.security_id, date, input.kind, input.quantity, input.price_micros, input.amount_cents, input.fees_cents, input.taxes_cents, note],
            )?;
            id.clone()
        }
        None => {
            let id = new_id();
            tx.execute(
                "INSERT INTO trades (id, account_id, security_id, date, kind, quantity, price_micros, amount_cents, fees_cents, taxes_cents, note, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![id, input.account_id, input.security_id, date, input.kind, input.quantity, input.price_micros, input.amount_cents, input.fees_cents, input.taxes_cents, note, now_ts()],
            )?;
            id
        }
    };
    check_position(&tx, &input.account_id, &input.security_id)?;
    if let Some((account, security)) = previous {
        check_position(&tx, &account, &security)?;
    }
    tx.commit()?;
    Ok(id)
}

fn pair_of(conn: &Connection, id: &str) -> AppResult<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT account_id, security_id FROM trades WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub(crate) fn check_position(conn: &Connection, account: &str, security: &str) -> AppResult<()> {
    let mut pos = Position::default();
    for t in load_trades(conn)?
        .iter()
        .filter(|t| t.account_id == account && t.security_id == security)
    {
        pos.apply(t)?;
    }
    Ok(())
}

pub fn delete_trade(conn: &Connection, id: String) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    let pair = pair_of(&tx, &id)?;
    tx.execute("DELETE FROM trades WHERE id = ?1", params![id])?;
    if let Some((account, security)) = pair {
        check_position(&tx, &account, &security)?;
    }
    tx.commit()?;
    Ok(())
}

pub fn valid_symbol(symbol: &str) -> bool {
    (1..=20).contains(&symbol.len())
        && symbol.chars().all(|c| {
            c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '.' | '^' | '=' | '-')
        })
}

#[derive(Debug, Serialize)]
pub struct Price {
    pub date: String,
    pub price_micros: i64,
    pub source: String,
}

pub fn list_prices(conn: &Connection, security_id: String) -> AppResult<Vec<Price>> {
    let mut stmt = conn.prepare(
        "SELECT date, price_micros, source FROM prices WHERE security_id = ?1 ORDER BY date DESC",
    )?;
    let rows = stmt.query_map(params![security_id], |r| {
        Ok(Price {
            date: r.get(0)?,
            price_micros: r.get(1)?,
            source: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn store_price(
    conn: &Connection,
    security_id: &str,
    date: &str,
    price_micros: i64,
    source: &str,
) -> AppResult<()> {
    if price_micros <= 0 {
        return Err(msg(tr!(
            "Enter a price above zero",
            "Einen Kurs über null angeben"
        )));
    }
    conn.execute(
        "INSERT INTO prices (security_id, date, price_micros, source) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(security_id, date) DO UPDATE SET price_micros = excluded.price_micros, source = excluded.source",
        params![security_id, iso(date_arg(date)?), price_micros, source],
    )?;
    Ok(())
}

pub fn save_price(
    conn: &Connection,
    security_id: String,
    date: String,
    price_micros: i64,
) -> AppResult<()> {
    store_price(conn, &security_id, &date, price_micros, "manual")
}

pub fn delete_price(conn: &Connection, security_id: String, date: String) -> AppResult<()> {
    conn.execute(
        "DELETE FROM prices WHERE security_id = ?1 AND date = ?2",
        params![security_id, date],
    )?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Valuation {
    pub id: String,
    pub account_id: String,
    pub date: String,
    pub value_cents: i64,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ValuationInput {
    pub id: Option<String>,
    pub account_id: String,
    pub date: String,
    pub value_cents: i64,
    pub note: Option<String>,
}

pub fn list_valuations(conn: &Connection, account_id: String) -> AppResult<Vec<Valuation>> {
    let mut stmt = conn.prepare("SELECT id, account_id, date, value_cents, note FROM valuations WHERE account_id = ?1 ORDER BY date DESC")?;
    let rows = stmt.query_map(params![account_id], |r| {
        Ok(Valuation {
            id: r.get(0)?,
            account_id: r.get(1)?,
            date: r.get(2)?,
            value_cents: r.get(3)?,
            note: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn save_valuation(conn: &Connection, input: ValuationInput) -> AppResult<String> {
    let date = iso(date_arg(&input.date)?);
    let note = clean(input.note);
    match input.id {
        Some(id) => {
            conn.execute(
                "UPDATE valuations SET date = ?2, value_cents = ?3, note = ?4 WHERE id = ?1",
                params![id, date, input.value_cents, note],
            )?;
            Ok(id)
        }
        None => {
            let id = new_id();
            conn.execute(
                "INSERT INTO valuations (id, account_id, date, value_cents, note) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, input.account_id, date, input.value_cents, note],
            )?;
            Ok(id)
        }
    }
}

pub fn delete_valuation(conn: &Connection, id: String) -> AppResult<()> {
    conn.execute("DELETE FROM valuations WHERE id = ?1", params![id])?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Holding {
    pub account_id: String,
    pub account_name: String,
    pub security_id: String,
    pub name: String,
    pub isin: Option<String>,
    pub kind: String,
    pub currency: String,
    pub quantity: i64,
    pub cost_cents: i64,
    pub avg_price_micros: i64,
    pub price_micros: i64,
    pub price_date: Option<String>,
    pub value_cents: i64,
    pub unrealized_cents: i64,
    pub unrealized_pct: Option<f64>,
    pub realized_cents: i64,
    pub dividends_cents: i64,
    pub day_change_cents: Option<i64>,
    pub weight_pct: f64,
}

#[derive(Debug, Serialize)]
pub struct Slice {
    pub key: String,
    pub value_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct Portfolio {
    pub open: Vec<Holding>,
    pub closed: Vec<Holding>,
    pub value_cents: i64,
    pub cost_cents: i64,
    pub unrealized_cents: i64,
    pub realized_cents: i64,
    pub dividends_cents: i64,
    pub by_kind: Vec<Slice>,
}

pub fn portfolio(conn: &Connection) -> AppResult<Portfolio> {
    let trades = load_trades(conn)?;
    let securities: HashMap<String, Security> = list_securities(conn)?
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect();
    let accounts: HashMap<String, String> = conn
        .prepare("SELECT id, name FROM accounts")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut prev_stmt = conn.prepare("SELECT price_micros FROM prices WHERE security_id = ?1 ORDER BY date DESC LIMIT 1 OFFSET 1")?;
    let mut open = Vec::new();
    let mut closed = Vec::new();
    for ((account_id, security_id), pos) in positions(&trades) {
        let Some(sec) = securities.get(&security_id) else {
            continue;
        };
        let price = sec.price_micros.unwrap_or(pos.last_price_micros);
        let value = value_cents(pos.quantity, price);
        let prev: Option<i64> = prev_stmt
            .query_row(params![security_id], |r| r.get(0))
            .optional()?;
        let h = Holding {
            account_name: accounts.get(&account_id).cloned().unwrap_or_default(),
            account_id,
            security_id: security_id.clone(),
            name: sec.name.clone(),
            isin: sec.isin.clone(),
            kind: sec.kind.clone(),
            currency: sec.currency.clone(),
            quantity: pos.quantity,
            cost_cents: pos.cost_cents,
            avg_price_micros: if pos.quantity > 0 {
                div_round(pos.cost_cents as i128 * CENTS_DIVISOR, pos.quantity as i128) as i64
            } else {
                0
            },
            price_micros: price,
            price_date: sec.price_date.clone(),
            value_cents: value,
            unrealized_cents: value - pos.cost_cents,
            unrealized_pct: (pos.cost_cents > 0)
                .then(|| (value - pos.cost_cents) as f64 / pos.cost_cents as f64 * 100.0),
            realized_cents: pos.realized_cents,
            dividends_cents: pos.dividends_cents,
            day_change_cents: sec
                .price_micros
                .and(prev)
                .map(|p| value - value_cents(pos.quantity, p)),
            weight_pct: 0.0,
        };
        if pos.quantity > 0 {
            open.push(h);
        } else {
            closed.push(h);
        }
    }
    let value: i64 = open.iter().map(|h| h.value_cents).sum();
    for h in &mut open {
        h.weight_pct = if value > 0 {
            h.value_cents as f64 / value as f64 * 100.0
        } else {
            0.0
        };
    }
    open.sort_by_key(|h| std::cmp::Reverse(h.value_cents));
    closed.sort_by(|a, b| a.name.cmp(&b.name));
    let mut kinds: HashMap<String, i64> = HashMap::new();
    for h in &open {
        *kinds.entry(h.kind.clone()).or_default() += h.value_cents;
    }
    let mut by_kind: Vec<Slice> = kinds
        .into_iter()
        .map(|(key, value_cents)| Slice { key, value_cents })
        .collect();
    by_kind.sort_by_key(|s| std::cmp::Reverse(s.value_cents));
    let all = open.iter().chain(closed.iter());
    Ok(Portfolio {
        value_cents: value,
        cost_cents: open.iter().map(|h| h.cost_cents).sum(),
        unrealized_cents: open.iter().map(|h| h.unrealized_cents).sum(),
        realized_cents: all.clone().map(|h| h.realized_cents).sum(),
        dividends_cents: all.map(|h| h.dividends_cents).sum(),
        open,
        closed,
        by_kind,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::db::open_in_memory;

    pub fn depot(conn: &Connection) -> String {
        conn.execute("INSERT INTO accounts (id, name, kind, created_at) VALUES ('depot', 'Depot', 'depot', '')", []).unwrap();
        save_security(
            conn,
            SecurityInput {
                id: None,
                name: "MSCI World".into(),
                isin: Some("IE00B4L5Y983".into()),
                symbol: None,
                kind: "etf".into(),
                currency: None,
            },
        )
        .unwrap()
    }

    pub fn trade(security: &str, date: &str, kind: &str, qty: f64, price: f64) -> TradeInput {
        TradeInput {
            id: None,
            account_id: "depot".into(),
            security_id: security.into(),
            date: date.into(),
            kind: kind.into(),
            quantity: (qty * QTY as f64).round() as i64,
            price_micros: (price * 1_000_000.0).round() as i64,
            amount_cents: 0,
            fees_cents: 0,
            taxes_cents: 0,
            note: None,
        }
    }

    #[test]
    fn value_uses_fixed_point_units() {
        assert_eq!(value_cents(150_000_000, 12_340_000), 1851);
        assert_eq!(value_cents(100_000_000, 50_000_000), 5000);
    }

    #[test]
    fn isin_checksum() {
        assert!(valid_isin("IE00B4L5Y983"));
        assert!(valid_isin("US0378331005"));
        assert!(!valid_isin("US0378331006"));
        assert!(!valid_isin("12345"));
    }

    #[test]
    fn average_cost_realized_gain_and_dividends() {
        let conn = open_in_memory();
        let s = depot(&conn);
        let mut buy = trade(&s, "2026-01-10", "buy", 10.0, 100.0);
        buy.fees_cents = 100;
        save_trade(&conn, buy).unwrap();
        save_trade(&conn, trade(&s, "2026-02-10", "buy", 10.0, 80.0)).unwrap();
        save_trade(&conn, trade(&s, "2026-03-10", "sell", 5.0, 120.0)).unwrap();
        let mut div = trade(&s, "2026-04-01", "dividend", 0.0, 0.0);
        div.amount_cents = 1500;
        div.taxes_cents = 400;
        save_trade(&conn, div).unwrap();
        save_price(&conn, s.clone(), "2026-11-20".into(), 110_000_000).unwrap();
        save_price(&conn, s.clone(), "2026-11-23".into(), 112_000_000).unwrap();

        let p = portfolio(&conn).unwrap();
        let h = &p.open[0];
        assert_eq!(h.quantity, 15 * QTY as i64);
        assert_eq!(h.cost_cents, 135_075);
        assert_eq!(h.realized_cents, 60_000 - 45_025);
        assert_eq!(h.dividends_cents, 1100);
        assert_eq!(h.value_cents, 168_000);
        assert_eq!(h.unrealized_cents, 168_000 - 135_075);
        assert_eq!(h.avg_price_micros, 90_050_000);
        assert_eq!(h.day_change_cents, Some(3000));
        assert_eq!(h.weight_pct, 100.0);
        assert_eq!(p.by_kind[0].key, "etf");
    }

    #[test]
    fn rejects_overselling_and_applies_splits() {
        let conn = open_in_memory();
        let s = depot(&conn);
        save_trade(&conn, trade(&s, "2026-01-10", "buy", 2.0, 100.0)).unwrap();
        assert!(save_trade(&conn, trade(&s, "2026-01-11", "sell", 3.0, 100.0)).is_err());
        assert_eq!(list_trades(&conn, Some(s.clone())).unwrap().len(), 1);
        save_trade(&conn, trade(&s, "2026-02-01", "split", 4.0, 0.0)).unwrap();
        let p = portfolio(&conn).unwrap();
        assert_eq!(p.open[0].quantity, 8 * QTY as i64);
        assert_eq!(p.open[0].value_cents, 20_000);
    }

    #[test]
    fn fully_sold_positions_are_closed() {
        let conn = open_in_memory();
        let s = depot(&conn);
        save_trade(&conn, trade(&s, "2026-01-10", "buy", 1.0, 100.0)).unwrap();
        save_trade(&conn, trade(&s, "2026-01-20", "sell", 1.0, 150.0)).unwrap();
        let p = portfolio(&conn).unwrap();
        assert!(p.open.is_empty());
        assert_eq!(p.closed[0].realized_cents, 5000);
        assert_eq!(p.realized_cents, 5000);
    }
}

#[cfg(test)]
mod regression {
    use super::tests::{depot, trade};
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn deleting_a_buy_needed_by_a_sell_is_refused() {
        let conn = open_in_memory();
        let s = depot(&conn);
        let buy = save_trade(&conn, trade(&s, "2026-01-10", "buy", 2.0, 100.0)).unwrap();
        save_trade(&conn, trade(&s, "2026-02-10", "sell", 2.0, 110.0)).unwrap();
        assert!(delete_trade(&conn, buy.clone()).is_err());
        assert_eq!(list_trades(&conn, None).unwrap().len(), 2);
        let mut smaller = trade(&s, "2026-01-10", "buy", 1.0, 100.0);
        smaller.id = Some(buy);
        assert!(save_trade(&conn, smaller).is_err());
    }

    #[test]
    fn tickers_are_restricted() {
        assert!(valid_symbol("EUNL.DE"));
        assert!(valid_symbol("BTC-EUR"));
        assert!(valid_symbol("^GDAXI"));
        assert!(!valid_symbol("A/../x"));
        assert!(!valid_symbol("X?range=max"));
        assert!(!valid_symbol(""));
    }
}
