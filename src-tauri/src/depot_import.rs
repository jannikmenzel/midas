use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::assets::{check_position, save_security, valid_isin, SecurityInput, QTY};
use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::import::{
    has, parse_date_any, parse_decimal, rows_of, summary, ImportResult, Skipped, MAX_CENTS,
};
use crate::util::{iso, new_id, now_ts};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, schemars::JsonSchema)]
pub struct TradeMapping {
    pub delimiter: String,
    pub decimal: String,
    pub header_row: Option<usize>,
    pub date_col: Option<usize>,
    pub kind_col: Option<usize>,
    pub isin_col: Option<usize>,
    pub name_col: Option<usize>,
    pub quantity_col: Option<usize>,
    pub price_col: Option<usize>,
    pub amount_col: Option<usize>,
    pub fees_col: Option<usize>,
    pub taxes_col: Option<usize>,
    #[serde(default)]
    pub format: Option<String>,
}

struct Field {
    words: &'static [&'static str],
    not: &'static [&'static str],
}

const DATE: Field = Field {
    words: &[
        "datum",
        "date",
        "handelstag",
        "schlusstag",
        "buchungstag",
        "ausführung",
    ],
    not: &["valuta", "wertstellung"],
};
const ISIN: Field = Field {
    words: &["isin", "identifier"],
    not: &[],
};
const KIND: Field = Field {
    words: &[
        "typ",
        "type",
        "transaktion",
        "vorgang",
        "orderart",
        "buchungsart",
        "geschäftsart",
        "art",
    ],
    not: &[
        "asset", "papier", "security", "währung", "waehrung", "currency", "konto", "karte",
    ],
};
const QUANTITY: Field = Field {
    words: &[
        "stück", "stueck", "anzahl", "menge", "shares", "quantity", "units", "nominal",
    ],
    not: &["preis", "price", "kurs"],
};
const PRICE: Field = Field {
    words: &["kurs", "preis", "price"],
    not: &[
        "avg",
        "durchschnitt",
        "einstand",
        "wechsel",
        "fx",
        "währung",
        "waehrung",
        "currency",
    ],
};
const FEES: Field = Field {
    words: &[
        "gebühr",
        "gebuehr",
        "fee",
        "provision",
        "kosten",
        "spesen",
        "entgelt",
    ],
    not: &[],
};
const TAXES: Field = Field {
    words: &["steuer", "tax"],
    not: &[],
};
const AMOUNT: Field = Field {
    words: &["amount", "betrag", "wert", "total", "summe", "gesamt"],
    not: &[
        "währung", "waehrung", "currency", "papier", "typ", "stellung", "kurs",
    ],
};
const NAME: Field = Field {
    words: &[
        "name",
        "wertpapier",
        "bezeichnung",
        "description",
        "beschreibung",
        "titel",
        "security",
        "instrument",
        "produkt",
    ],
    not: &["nick", "typ", "type", "isin", "wkn"],
};

const SELL: &[&str] = &["verkauf", "sell", "sale"];
const DIVIDEND: &[&str] = &["dividend", "ausschüttung", "ausschuettung", "distribution"];
const BUY: &[&str] = &[
    "kauf",
    "buy",
    "purchase",
    "sparplan",
    "savings plan",
    "saving plan",
];
const FAILED: &[&str] = &[
    "cancelled",
    "canceled",
    "storniert",
    "rejected",
    "abgelehnt",
    "expired",
    "abgelaufen",
    "failed",
    "fehlgeschlagen",
];
const MAX_QUANTITY: i64 = 1_000_000_000 * QTY as i64;

fn find(cells: &[String], used: &HashSet<usize>, field: &Field) -> Option<usize> {
    let free = |i: &usize| !used.contains(i);
    let exact = (0..cells.len())
        .filter(free)
        .find(|&i| field.words.contains(&cells[i].as_str()));
    exact.or_else(|| {
        field.words.iter().find_map(|w| {
            (0..cells.len())
                .filter(free)
                .find(|&i| cells[i].contains(w) && !has(&cells[i], field.not))
        })
    })
}

fn guess_decimal(rows: &[Vec<String>], start: usize, cols: &[Option<usize>]) -> char {
    let (mut comma, mut dot) = (0, 0);
    for r in rows.iter().skip(start) {
        for c in cols.iter().flatten() {
            let Some(cell) = r.get(*c) else { continue };
            let Some(i) = cell.rfind([',', '.']) else {
                continue;
            };
            let is_comma = &cell[i..=i] == ",";
            let digits = cell[i + 1..].chars().filter(|c| c.is_ascii_digit()).count();
            if digits != 3 || cell[..i].contains(if is_comma { '.' } else { ',' }) {
                if is_comma {
                    comma += 1;
                } else {
                    dot += 1;
                }
            }
        }
    }
    if dot > comma {
        '.'
    } else {
        ','
    }
}

pub(crate) fn guess_mapping(rows: &[Vec<String>]) -> TradeMapping {
    let lower = |r: &Vec<String>| r.iter().map(|c| c.to_lowercase()).collect::<Vec<_>>();
    let none = HashSet::new();
    let header = rows.iter().take(30).position(|r| {
        let cells = lower(r);
        cells.len() >= 3
            && find(&cells, &none, &DATE).is_some()
            && (find(&cells, &none, &ISIN).is_some() || find(&cells, &none, &QUANTITY).is_some())
    });
    let mut m = TradeMapping {
        header_row: header,
        ..Default::default()
    };
    if let Some(h) = header {
        let cells = lower(&rows[h]);
        let mut used = HashSet::new();
        let slots: [(&mut Option<usize>, &Field); 9] = [
            (&mut m.date_col, &DATE),
            (&mut m.isin_col, &ISIN),
            (&mut m.kind_col, &KIND),
            (&mut m.quantity_col, &QUANTITY),
            (&mut m.price_col, &PRICE),
            (&mut m.fees_col, &FEES),
            (&mut m.taxes_col, &TAXES),
            (&mut m.amount_col, &AMOUNT),
            (&mut m.name_col, &NAME),
        ];
        for (slot, field) in slots {
            *slot = find(&cells, &used, field);
            if let Some(i) = *slot {
                used.insert(i);
            }
        }
    }
    let start = header.map(|h| h + 1).unwrap_or(0);
    if m.isin_col.is_none() {
        m.isin_col = isin_by_content(rows, start, &m);
    }
    m.decimal = guess_decimal(
        rows,
        start,
        &[m.price_col, m.amount_col, m.quantity_col, m.fees_col],
    )
    .to_string();
    m
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawTrade {
    pub date: NaiveDate,
    pub kind: &'static str,
    pub isin: Option<String>,
    pub name: Option<String>,
    pub quantity: i64,
    pub price_micros: i64,
    pub amount_cents: i64,
    pub fees_cents: i64,
    pub taxes_cents: i64,
}

fn isin_by_content(rows: &[Vec<String>], start: usize, m: &TradeMapping) -> Option<usize> {
    let used = [
        m.date_col,
        m.kind_col,
        m.name_col,
        m.quantity_col,
        m.price_col,
        m.amount_col,
        m.fees_col,
        m.taxes_col,
    ];
    let width = rows.iter().skip(start).map(Vec::len).max().unwrap_or(0);
    (0..width)
        .filter(|c| !used.contains(&Some(*c)))
        .map(|c| {
            let cells: Vec<&String> = rows
                .iter()
                .skip(start)
                .take(200)
                .filter_map(|r| r.get(c))
                .filter(|v| !v.trim().is_empty())
                .collect();
            let hits = cells
                .iter()
                .filter(|v| valid_isin(&v.trim().to_uppercase()))
                .count();
            (c, hits, cells.len())
        })
        .filter(|(_, hits, total)| *hits > 0 && hits * 2 >= *total)
        .max_by_key(|(_, hits, _)| *hits)
        .map(|(c, _, _)| c)
}

fn classify(text: &str) -> Option<&'static str> {
    let t = text.to_lowercase().replace('_', " ");
    if has(&t, SELL) {
        Some("sell")
    } else if has(&t, DIVIDEND) {
        Some("dividend")
    } else if has(&t, BUY) {
        Some("buy")
    } else {
        None
    }
}

pub fn parse_with(
    rows: &[Vec<String>],
    m: &TradeMapping,
) -> AppResult<(Vec<RawTrade>, Vec<Skipped>)> {
    let date_col = m
        .date_col
        .ok_or_else(|| msg(tr!("Choose the date column", "Spalte für das Datum wählen")))?;
    if m.isin_col.is_none() && m.name_col.is_none() {
        return Err(msg(tr!(
            "Choose the column for ISIN or security",
            "Spalte für ISIN oder Wertpapier wählen"
        )));
    }
    let sep = m.decimal.chars().next().unwrap_or(',');
    let cell = |r: &Vec<String>, c: Option<usize>| {
        c.and_then(|c| r.get(c))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let num = |r: &Vec<String>, c: Option<usize>, decimals: u32| {
        cell(r, c).and_then(|v| parse_decimal(&v, decimals, Some(sep)))
    };
    let start = m.header_row.map(|h| h + 1).unwrap_or(0);
    let shown = [
        Some(date_col),
        m.kind_col,
        m.name_col,
        m.isin_col,
        m.quantity_col,
        m.amount_col,
    ];
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for (i, r) in rows.iter().enumerate().skip(start) {
        let mut skip = |reason: String| {
            skipped.push(Skipped {
                row: i + 1,
                reason,
                text: summary(r, &shown),
            })
        };
        let failed = r
            .iter()
            .any(|c| FAILED.contains(&c.to_lowercase().as_str()));
        let Some(date) = cell(r, Some(date_col)).and_then(|d| parse_date_any(&d)) else {
            skip(tr!("No date", "Kein Datum"));
            continue;
        };
        let raw_qty = num(r, m.quantity_col, 8).unwrap_or(0);
        let kind_text = cell(r, m.kind_col).unwrap_or_default();
        let kind = match m.kind_col {
            Some(_) => classify(&kind_text),
            None if raw_qty < 0 => Some("sell"),
            None => Some("buy"),
        };
        let isin = cell(r, m.isin_col)
            .map(|i| i.to_uppercase().replace(' ', ""))
            .filter(|i| valid_isin(i));
        let name = cell(r, m.name_col);
        if failed {
            skip(tr!("Cancelled or failed", "Storniert oder fehlgeschlagen"));
            continue;
        }
        let Some(kind) = kind else {
            skip(if kind_text.is_empty() {
                tr!("No order type", "Keine Orderart")
            } else {
                tr!(
                    "\"{kind_text}\" is not an order",
                    "\"{kind_text}\" ist keine Order"
                )
            });
            continue;
        };
        if isin.is_none() && name.is_none() {
            skip(tr!("No ISIN or security", "Keine ISIN und kein Wertpapier"));
            continue;
        }
        let quantity = raw_qty.abs();
        let amount = num(r, m.amount_col, 2).map(i64::abs).unwrap_or(0);
        let fees = num(r, m.fees_col, 2).map(i64::abs).unwrap_or(0);
        let taxes = num(r, m.taxes_col, 2).map(i64::abs).unwrap_or(0);
        if [amount, fees, taxes].iter().any(|v| *v > MAX_CENTS) || quantity > MAX_QUANTITY {
            skip(tr!("Amount implausible", "Betrag unplausibel"));
            continue;
        }
        let price = match kind {
            "dividend" => 0,
            _ => num(r, m.price_col, 6)
                .map(i64::abs)
                .filter(|p| *p > 0)
                .unwrap_or_else(|| {
                    let cash = if kind == "buy" {
                        amount - fees
                    } else {
                        amount + fees + taxes
                    };
                    if quantity > 0 && cash > 0 {
                        (cash as i128 * 10_000 * QTY / quantity as i128)
                            .try_into()
                            .unwrap_or(0)
                    } else {
                        0
                    }
                }),
        };
        let ok = match kind {
            "dividend" => amount > 0,
            _ => quantity > 0 && price > 0,
        };
        if !ok {
            skip(if kind == "dividend" {
                tr!("No amount", "Kein Betrag")
            } else {
                tr!("Quantity or price missing", "Stückzahl oder Kurs fehlt")
            });
            continue;
        }
        let dividend = kind == "dividend";
        out.push(RawTrade {
            date,
            kind,
            isin,
            name,
            quantity: if dividend { 0 } else { quantity },
            price_micros: price,
            amount_cents: if dividend { amount } else { 0 },
            fees_cents: fees,
            taxes_cents: taxes,
        });
    }
    Ok((out, skipped))
}

fn guess_kind(name: &str, crypto: bool) -> &'static str {
    let n = name.to_lowercase();
    if crypto {
        "crypto"
    } else if has(&n, &["etf", "ucits"]) {
        "etf"
    } else if has(&n, &["fonds", "fund"]) {
        "fund"
    } else {
        "stock"
    }
}

fn display_name(t: &RawTrade) -> String {
    t.name
        .clone()
        .or_else(|| t.isin.clone())
        .unwrap_or_default()
}

fn find_security(conn: &Connection, t: &RawTrade) -> AppResult<Option<String>> {
    Ok(match &t.isin {
        Some(isin) => conn
            .query_row("SELECT id FROM securities WHERE isin = ?1", params![isin], |r| r.get(0))
            .optional()?,
        None => conn
            .query_row(
                "SELECT id FROM securities WHERE name = ?1 COLLATE NOCASE ORDER BY created_at LIMIT 1",
                params![display_name(t)],
                |r| r.get(0),
            )
            .optional()?,
    })
}

fn resolve(
    conn: &Connection,
    cache: &mut HashMap<String, String>,
    t: &RawTrade,
    crypto: bool,
) -> AppResult<String> {
    let name = display_name(t);
    let key = t
        .isin
        .clone()
        .unwrap_or_else(|| format!("name:{}", name.to_lowercase()));
    if let Some(id) = cache.get(&key) {
        return Ok(id.clone());
    }
    let id = match find_security(conn, t)? {
        Some(id) => id,
        None => save_security(
            conn,
            SecurityInput {
                id: None,
                kind: guess_kind(&name, crypto).into(),
                name,
                isin: t.isin.clone(),
                symbol: None,
                currency: None,
            },
        )?,
    };
    cache.insert(key, id.clone());
    Ok(id)
}

fn close(a: i64, b: i64) -> bool {
    (a - b).abs() * 200 <= a.abs().max(b.abs())
}

fn duplicates(
    conn: &Connection,
    account_id: &str,
    rows: &[RawTrade],
    securities: &[Option<String>],
) -> AppResult<Vec<bool>> {
    let mut stmt = conn.prepare(
        "SELECT id, quantity, amount_cents FROM trades
         WHERE account_id = ?1 AND security_id = ?2 AND kind = ?3 AND date BETWEEN ?4 AND ?5
         ORDER BY abs(julianday(date) - julianday(?6)), id",
    )?;
    let mut claimed = HashSet::new();
    let mut found = vec![false; rows.len()];
    for days in [0, 3] {
        for (i, (t, security)) in rows.iter().zip(securities).enumerate() {
            let Some(security) = security.as_ref().filter(|_| !found[i]) else {
                continue;
            };
            let span = chrono::Duration::days(days);
            let candidates = stmt
                .query_map(
                    params![
                        account_id,
                        security,
                        t.kind,
                        iso(t.date - span),
                        iso(t.date + span),
                        iso(t.date)
                    ],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    },
                )?
                .collect::<Result<Vec<_>, _>>()?;
            let hit = candidates.into_iter().find(|(id, quantity, amount)| {
                !claimed.contains(id)
                    && if t.kind == "dividend" {
                        close(*amount, t.amount_cents)
                    } else {
                        close(*quantity, t.quantity)
                    }
            });
            if let Some((id, _, _)) = hit {
                claimed.insert(id);
                found[i] = true;
            }
        }
    }
    Ok(found)
}

fn fingerprint(t: &RawTrade, security: &str, n: usize) -> String {
    let key = format!(
        "{}|{}|{security}|{}|{}|{}|{n}",
        iso(t.date),
        t.kind,
        t.quantity,
        t.price_micros,
        t.amount_cents
    );
    Sha256::digest(key.as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn ingest(
    conn: &Connection,
    account_id: &str,
    rows: Vec<RawTrade>,
    skipped: usize,
) -> AppResult<ImportResult> {
    let kind: String = conn
        .query_row(
            "SELECT kind FROM accounts WHERE id = ?1",
            params![account_id],
            |r| r.get(0),
        )
        .map_err(|_| msg(tr!("Account not found", "Konto nicht gefunden")))?;
    let tx = conn.unchecked_transaction()?;
    let now = now_ts();
    let import_id = new_id();
    tx.execute(
        "INSERT INTO imports (id, account_id, source, file_name, created_at) VALUES (?1, ?2, 'broker', NULL, ?3)",
        params![import_id, account_id, now],
    )?;
    let mut cache = HashMap::new();
    let securities = rows
        .iter()
        .map(|row| resolve(&tx, &mut cache, row, kind == "crypto").map(Some))
        .collect::<AppResult<Vec<_>>>()?;
    let known = duplicates(&tx, account_id, &rows, &securities)?;
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut touched = HashSet::new();
    let (mut imported, mut duplicates) = (0, 0);
    for ((row, security), known) in rows.iter().zip(securities).zip(known) {
        let security = security.unwrap_or_default();
        let n = seen.entry(fingerprint(row, &security, 0)).or_insert(0);
        let external = fingerprint(row, &security, *n);
        *n += 1;
        if known {
            duplicates += 1;
            continue;
        }
        tx.execute(
            "INSERT INTO trades (id, account_id, security_id, date, kind, quantity, price_micros, amount_cents, fees_cents, taxes_cents,
                 source, external_id, import_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'csv', ?11, ?12, ?13)",
            params![new_id(), account_id, security, iso(row.date), row.kind, row.quantity, row.price_micros, row.amount_cents,
                row.fees_cents, row.taxes_cents, external, import_id, now],
        )?;
        touched.insert(security);
        imported += 1;
    }
    for security in &touched {
        if check_position(&tx, account_id, security).is_err() {
            let name: String = tx.query_row(
                "SELECT name FROM securities WHERE id = ?1",
                params![security],
                |r| r.get(0),
            )?;
            return Err(msg(tr!(
                "More {name} sold than held. Are older orders missing from the file?",
                "Von {name} wurde mehr verkauft als im Bestand. Fehlen ältere Orders in der Datei?"
            )));
        }
    }
    tx.execute(
        "UPDATE imports SET imported = ?2, duplicates = ?3 WHERE id = ?1",
        params![import_id, imported as i64, duplicates as i64],
    )?;
    tx.commit()?;
    Ok(ImportResult {
        imported,
        duplicates,
        skipped,
        ..Default::default()
    })
}

pub fn parse(rows: &[Vec<String>], m: &TradeMapping) -> AppResult<(Vec<RawTrade>, Vec<Skipped>)> {
    match &m.format {
        Some(id) => Ok((crate::adapters::by_id(id)?.orders)(rows)),
        None => parse_with(rows, m),
    }
}

pub fn trade_csv_import(
    conn: &Connection,
    account_id: String,
    bytes: Vec<u8>,
    mapping: TradeMapping,
) -> AppResult<ImportResult> {
    let (parsed, skipped) = parse(&rows_of(&bytes, &mapping.delimiter)?, &mapping)?;
    crate::db::backup_before_import(conn)?;
    ingest(conn, &account_id, parsed, skipped.len())
}

#[derive(Debug, Serialize)]
pub struct TradeDraftRow {
    pub date: String,
    pub kind: String,
    pub name: String,
    pub new_security: bool,
    pub quantity: i64,
    pub price_micros: i64,
    pub amount_cents: i64,
    pub duplicate: bool,
}

#[derive(Debug, Serialize)]
pub struct TradeDraft {
    pub rows: Vec<TradeDraftRow>,
    pub skipped: usize,
    pub skipped_rows: Vec<Skipped>,
}

pub fn trade_csv_draft(
    conn: &Connection,
    account_id: String,
    bytes: Vec<u8>,
    mapping: TradeMapping,
) -> AppResult<TradeDraft> {
    let (parsed, skipped) = parse(&rows_of(&bytes, &mapping.delimiter)?, &mapping)?;
    let securities = parsed
        .iter()
        .map(|t| find_security(conn, t))
        .collect::<AppResult<Vec<_>>>()?;
    let known = duplicates(conn, &account_id, &parsed, &securities)?;
    let rows = parsed
        .iter()
        .zip(securities)
        .zip(known)
        .map(|((t, security), duplicate)| TradeDraftRow {
            date: iso(t.date),
            kind: t.kind.into(),
            name: display_name(t),
            new_security: security.is_none(),
            quantity: t.quantity,
            price_micros: t.price_micros,
            amount_cents: if t.kind == "dividend" {
                t.amount_cents
            } else {
                crate::assets::value_cents(t.quantity, t.price_micros)
            },
            duplicate,
        })
        .collect();
    Ok(TradeDraft {
        rows,
        skipped: skipped.len(),
        skipped_rows: skipped,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct SecurityRef {
    pub name: String,
    pub isin: Option<String>,
    pub symbol: Option<String>,
    pub kind: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncedTrade {
    pub external_id: String,
    pub security: SecurityRef,
    pub date: NaiveDate,
    pub kind: &'static str,
    pub quantity: i64,
    pub price_micros: i64,
    pub amount_cents: i64,
    pub fees_cents: i64,
    pub taxes_cents: i64,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct MirrorResult {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
}

fn security_for(
    conn: &Connection,
    cache: &mut HashMap<String, String>,
    security: &SecurityRef,
    crypto: bool,
) -> AppResult<String> {
    let key = security
        .isin
        .clone()
        .unwrap_or_else(|| format!("name:{}", security.name.to_lowercase()));
    if let Some(id) = cache.get(&key) {
        return Ok(id.clone());
    }
    let found: Option<(String, Option<String>)> = match &security.isin {
        Some(isin) => conn
            .query_row(
                "SELECT id, symbol FROM securities WHERE isin = ?1",
                params![isin],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?,
        None => conn
            .query_row(
                "SELECT id, symbol FROM securities WHERE name = ?1 COLLATE NOCASE ORDER BY created_at LIMIT 1",
                params![security.name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?,
    };
    let id = match found {
        Some((id, symbol)) => {
            if symbol.is_none() && security.symbol.is_some() {
                conn.execute(
                    "UPDATE securities SET symbol = ?2 WHERE id = ?1",
                    params![id, security.symbol],
                )?;
            }
            id
        }
        None => save_security(
            conn,
            SecurityInput {
                id: None,
                name: security.name.clone(),
                isin: security.isin.clone(),
                symbol: security.symbol.clone(),
                kind: if crypto { "crypto" } else { security.kind }.into(),
                currency: None,
            },
        )?,
    };
    cache.insert(key, id.clone());
    Ok(id)
}

struct Stored {
    id: String,
    security_id: String,
    date: String,
    kind: String,
    quantity: i64,
    price_micros: i64,
    amount_cents: i64,
    fees_cents: i64,
    taxes_cents: i64,
}

fn stored(
    conn: &Connection,
    account_id: &str,
    source: &str,
    mirrored: bool,
) -> AppResult<Vec<(Option<String>, Stored)>> {
    let mut stmt = conn.prepare(
        "SELECT id, external_id, security_id, date, kind, quantity, price_micros, amount_cents, fees_cents, taxes_cents
         FROM trades WHERE account_id = ?1 AND (source = ?2) = ?3",
    )?;
    let rows = stmt
        .query_map(params![account_id, source, mirrored], |r| {
            Ok((
                r.get(1)?,
                Stored {
                    id: r.get(0)?,
                    security_id: r.get(2)?,
                    date: r.get(3)?,
                    kind: r.get(4)?,
                    quantity: r.get(5)?,
                    price_micros: r.get(6)?,
                    amount_cents: r.get(7)?,
                    fees_cents: r.get(8)?,
                    taxes_cents: r.get(9)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

fn unchanged(e: &Stored, t: &SyncedTrade, security: &str) -> bool {
    e.security_id == security
        && e.date == iso(t.date)
        && e.kind == t.kind
        && e.quantity == t.quantity
        && e.price_micros == t.price_micros
        && e.amount_cents == t.amount_cents
        && e.fees_cents == t.fees_cents
        && e.taxes_cents == t.taxes_cents
}

fn same_order(e: &Stored, t: &SyncedTrade, security: &str) -> bool {
    let near = NaiveDate::parse_from_str(&e.date, "%Y-%m-%d")
        .map(|d| (d - t.date).num_days().abs() <= 3)
        .unwrap_or(false);
    e.security_id == security
        && e.kind == t.kind
        && near
        && if t.kind == "dividend" {
            close(e.amount_cents, t.amount_cents)
        } else {
            close(e.quantity, t.quantity)
        }
}

fn overwrite(
    conn: &Connection,
    id: &str,
    t: &SyncedTrade,
    security: &str,
    source: &str,
) -> AppResult<()> {
    conn.execute(
        "UPDATE trades SET security_id = ?2, date = ?3, kind = ?4, quantity = ?5, price_micros = ?6, amount_cents = ?7,
             fees_cents = ?8, taxes_cents = ?9, source = ?10, external_id = ?11
         WHERE id = ?1",
        params![id, security, iso(t.date), t.kind, t.quantity, t.price_micros, t.amount_cents, t.fees_cents,
            t.taxes_cents, source, t.external_id],
    )?;
    Ok(())
}

pub fn mirror(
    conn: &Connection,
    account_id: &str,
    source: &str,
    trades: &[SyncedTrade],
    keep: &HashSet<String>,
) -> AppResult<MirrorResult> {
    let kind: String = conn
        .query_row(
            "SELECT kind FROM accounts WHERE id = ?1",
            params![account_id],
            |r| r.get(0),
        )
        .map_err(|_| msg(tr!("Account not found", "Konto nicht gefunden")))?;
    let tx = conn.unchecked_transaction()?;
    let mut result = MirrorResult::default();
    let mut cache = HashMap::new();
    let mut mirrored: HashMap<String, Stored> = stored(&tx, account_id, source, true)?
        .into_iter()
        .filter_map(|(external, e)| Some((external?, e)))
        .collect();
    let mut others: Vec<Stored> = stored(&tx, account_id, source, false)?
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    let now = now_ts();
    for t in trades {
        let security = security_for(&tx, &mut cache, &t.security, kind == "crypto")?;
        if let Some(e) = mirrored.remove(&t.external_id) {
            if !unchanged(&e, t, &security) {
                overwrite(&tx, &e.id, t, &security, source)?;
                result.updated += 1;
            }
        } else if let Some(i) = others.iter().position(|e| same_order(e, t, &security)) {
            let e = others.remove(i);
            overwrite(&tx, &e.id, t, &security, source)?;
            result.updated += 1;
        } else {
            tx.execute(
                "INSERT INTO trades (id, account_id, security_id, date, kind, quantity, price_micros, amount_cents, fees_cents,
                     taxes_cents, source, external_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![new_id(), account_id, security, iso(t.date), t.kind, t.quantity, t.price_micros, t.amount_cents,
                    t.fees_cents, t.taxes_cents, source, t.external_id, now],
            )?;
            result.added += 1;
        }
    }
    for (external, e) in &mirrored {
        if keep.contains(external) {
            continue;
        }
        tx.execute("DELETE FROM trades WHERE id = ?1", params![e.id])?;
        result.removed += 1;
    }
    let changed = result.added + result.updated + result.removed;
    if changed > 0 {
        tx.execute(
            "INSERT INTO imports (id, account_id, source, file_name, imported, duplicates, created_at)
             VALUES (?1, ?2, ?3, NULL, ?4, 0, ?5)",
            params![new_id(), account_id, source, changed as i64, now],
        )?;
    }
    tx.commit()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{list_securities, list_trades, portfolio};
    use crate::db::open_in_memory;
    use crate::import::read_rows;

    const SCALABLE: &str = "date;time;status;reference;description;assetType;type;isin;shares;price;amount;fee;tax;currency\n\
2026-01-15;10:01:02;Executed;\"SCAL1\";\"Vanguard FTSE All-World UCITS ETF\";Security;Savings plan;IE00BK5BQT80;1,234;112,40;-138,70;0,00;0,00;EUR\n\
2026-02-15;10:01:02;Executed;\"SCAL2\";\"Apple Inc.\";Security;Buy;US0378331005;2;180,00;-360,00;0,99;0,00;EUR\n\
2026-03-01;09:00:00;Cancelled;\"SCAL3\";\"Apple Inc.\";Security;Buy;US0378331005;5;180,00;-900,00;0,99;0,00;EUR\n\
2026-03-20;12:00:00;Executed;\"SCAL4\";\"Apple Inc.\";Security;Sell;US0378331005;1;200,00;200,00;0,99;3,50;EUR\n\
2026-04-01;08:00:00;Executed;\"SCAL5\";\"Apple Inc.\";Security;Distribution;US0378331005;;;0,50;0,00;0,10;EUR\n\
2026-04-02;08:00:00;Executed;\"SCAL6\";\"Einzahlung\";Cash;Deposit;;;;500,00;0,00;0,00;EUR\n";

    const PP: &str = "Datum;Typ;Wert;Buchungswährung;Bruttobetrag;Währung Bruttobetrag;Wechselkurs;Gebühren;Steuern;Stück;ISIN;WKN;Ticker-Symbol;Wertpapiername;Notiz\n\
2026-01-10T00:00;Kauf;1.001,00;EUR;;;;1,00;;10;IE00B4L5Y983;A0RPWH;;iShares Core MSCI World UCITS ETF;\n\
2026-02-10T00:00;Verkauf;495,00;EUR;;;;2,00;3,00;5;IE00B4L5Y983;A0RPWH;;iShares Core MSCI World UCITS ETF;\n";

    fn depot(conn: &Connection) {
        conn.execute(
            "INSERT INTO accounts (id, name, kind, created_at) VALUES ('depot', 'Depot', 'depot', '')",
            [],
        )
        .unwrap();
    }

    fn mapping(csv: &str) -> TradeMapping {
        crate::import::import_preview(&open_in_memory(), csv.as_bytes().to_vec())
            .unwrap()
            .orders
            .unwrap()
    }

    fn import(conn: &Connection, csv: &str) -> AppResult<ImportResult> {
        trade_csv_import(conn, "depot".into(), csv.as_bytes().to_vec(), mapping(csv))
    }

    #[test]
    fn guesses_broker_layout() {
        let m = mapping(SCALABLE);
        assert_eq!(m.delimiter, ";");
        assert_eq!(m.decimal, ",");
        assert_eq!(m.header_row, Some(0));
        assert_eq!(m.date_col, Some(0));
        assert_eq!(m.name_col, Some(4));
        assert_eq!(m.kind_col, Some(6));
        assert_eq!(m.isin_col, Some(7));
        assert_eq!(m.quantity_col, Some(8));
        assert_eq!(m.price_col, Some(9));
        assert_eq!(m.amount_col, Some(10));
        assert_eq!(m.fees_col, Some(11));
        assert_eq!(m.taxes_col, Some(12));
    }

    #[test]
    fn imports_orders_once_and_creates_securities() {
        let conn = open_in_memory();
        depot(&conn);
        let expected = |imported, duplicates| ImportResult {
            imported,
            duplicates,
            skipped: 2,
            ..Default::default()
        };
        assert_eq!(import(&conn, SCALABLE).unwrap(), expected(4, 0));
        assert_eq!(import(&conn, SCALABLE).unwrap(), expected(0, 4));

        let securities = list_securities(&conn).unwrap();
        assert_eq!(securities.len(), 2);
        let etf = securities
            .iter()
            .find(|s| s.isin.as_deref() == Some("IE00BK5BQT80"))
            .unwrap();
        assert_eq!(etf.kind, "etf");
        let trades = list_trades(&conn, None).unwrap();
        let plan = trades.iter().find(|t| t.date == "2026-01-15").unwrap();
        assert_eq!(plan.kind, "buy");
        assert_eq!(plan.quantity, 123_400_000);
        assert_eq!(plan.price_micros, 112_400_000);
        let dividend = trades.iter().find(|t| t.kind == "dividend").unwrap();
        assert_eq!(dividend.amount_cents, 50);
        assert_eq!(dividend.taxes_cents, 10);
        let apple = portfolio(&conn)
            .unwrap()
            .open
            .into_iter()
            .find(|h| h.name == "Apple Inc.")
            .unwrap();
        assert_eq!(apple.quantity, QTY as i64);
    }

    #[test]
    fn broker_import_is_logged_and_can_be_rolled_back() {
        let conn = open_in_memory();
        depot(&conn);
        import(&conn, SCALABLE).unwrap();
        let log = crate::import::list_imports(&conn).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].source, "broker");
        assert_eq!(log[0].imported, 4);
        assert_eq!(
            crate::import::rollback_import(&conn, log[0].id.clone()).unwrap(),
            4
        );
        assert!(list_trades(&conn, None).unwrap().is_empty());
        assert!(crate::import::list_imports(&conn).unwrap().is_empty());
    }

    #[test]
    fn derives_price_from_amount_without_price_column() {
        let conn = open_in_memory();
        depot(&conn);
        let m = mapping(PP);
        assert_eq!(m.amount_col, Some(2));
        assert_eq!(m.price_col, None);
        assert_eq!(m.name_col, Some(13));
        import(&conn, PP).unwrap();
        let trades = list_trades(&conn, None).unwrap();
        let buy = trades.iter().find(|t| t.kind == "buy").unwrap();
        assert_eq!(buy.price_micros, 100_000_000);
        assert_eq!(buy.fees_cents, 100);
        let sell = trades.iter().find(|t| t.kind == "sell").unwrap();
        assert_eq!(sell.price_micros, 100_000_000);
    }

    #[test]
    fn refuses_selling_more_than_held() {
        let conn = open_in_memory();
        depot(&conn);
        let csv =
            "Datum;Typ;ISIN;Name;Stück;Kurs\n01.03.2026;Verkauf;US0378331005;Apple;3;100,00\n";
        let err = import(&conn, csv).unwrap_err();
        assert!(err.to_string().contains("Apple"));
        assert!(list_trades(&conn, None).unwrap().is_empty());
        assert!(list_securities(&conn).unwrap().is_empty());
    }

    #[test]
    fn manual_orders_count_as_duplicates() {
        let conn = open_in_memory();
        depot(&conn);
        let csv = "Datum;Typ;ISIN;Name;Stück;Kurs\n10.01.2026;Kauf;US0378331005;Apple;2;100,00\n12.01.2026;Kauf;US0378331005;Apple;1;101,00\n";
        let draft =
            trade_csv_draft(&conn, "depot".into(), csv.as_bytes().to_vec(), mapping(csv)).unwrap();
        assert!(draft.rows.iter().all(|r| r.new_security && !r.duplicate));
        assert_eq!(draft.rows[0].amount_cents, 20_000);
        assert!(list_securities(&conn).unwrap().is_empty());
        import(
            &conn,
            "Datum;Typ;ISIN;Name;Stück;Kurs\n10.01.2026;Kauf;US0378331005;Apple;2;99,50\n",
        )
        .unwrap();
        let result = import(&conn, csv).unwrap();
        assert_eq!((result.imported, result.duplicates), (1, 1));
    }

    #[test]
    fn finds_isin_by_content_and_tolerates_rounding() {
        let conn = open_in_memory();
        depot(&conn);
        let csv = "\"datetime\",\"date\",\"category\",\"type\",\"name\",\"symbol\",\"shares\",\"price\",\"amount\",\"fee\"\n\
\"2024-10-14T12:02:12Z\",\"2024-10-14\",\"TRADING\",\"BUY\",\"Core MSCI World USD (Acc)\",\"IE00B4L5Y983\",\"0.7559560000\",\"99.214000\",\"-75.00\",\"-1.00\"\n\
\"2024-10-15T09:00:00Z\",\"2024-10-15\",\"CASH\",\"CUSTOMER_INPAYMENT\",\"\",\"\",\"\",\"\",\"100.00\",\"\"\n\
\"2024-11-04T12:02:12Z\",\"2024-11-04\",\"TRADING\",\"SAVINGS_PLAN\",\"Core MSCI World USD (Acc)\",\"IE00B4L5Y983\",\"0.3586760000\",\"97.581000\",\"-35.00\",\"\"\n";
        let m = mapping(csv);
        assert_eq!(m.isin_col, Some(5));
        assert_eq!(m.kind_col, Some(3));
        let security = save_security(
            &conn,
            SecurityInput {
                id: None,
                name: "iShares Core MSCI World".into(),
                isin: Some("IE00B4L5Y983".into()),
                symbol: None,
                kind: "etf".into(),
                currency: None,
            },
        )
        .unwrap();
        let mut manual = crate::assets::tests::trade(&security, "2024-11-05", "buy", 0.3587, 97.58);
        manual.account_id = "depot".into();
        crate::assets::save_trade(&conn, manual).unwrap();
        let draft = trade_csv_draft(&conn, "depot".into(), csv.as_bytes().to_vec(), m).unwrap();
        assert_eq!(draft.skipped, 1);
        assert_eq!(
            draft.rows.iter().map(|r| r.duplicate).collect::<Vec<_>>(),
            vec![false, true]
        );
        assert!(draft.rows.iter().all(|r| !r.new_security));
    }

    #[test]
    fn english_decimals_are_detected() {
        let csv = "date,type,isin,shares,price\n2026-01-10,buy,US0378331005,0.125,1234.50\n";
        let m = mapping(csv);
        assert_eq!(m.decimal, ".");
        let (rows, _) = parse_with(&read_rows(csv, b','), &m).unwrap();
        assert_eq!(rows[0].quantity, 12_500_000);
        assert_eq!(rows[0].price_micros, 1_234_500_000);
    }

    fn synced(id: &str, date: &str, quantity: i64) -> SyncedTrade {
        SyncedTrade {
            external_id: id.into(),
            security: SecurityRef {
                name: "Beispiel AG".into(),
                isin: Some("DE0000000009".into()),
                symbol: Some("BSP.DE".into()),
                kind: "stock",
            },
            date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
            kind: "buy",
            quantity,
            price_micros: 100_000_000,
            amount_cents: 0,
            fees_cents: 100,
            taxes_cents: 0,
        }
    }

    fn mirrored_trades(conn: &Connection) -> Vec<(String, i64, Option<String>)> {
        let mut stmt = conn
            .prepare("SELECT source, quantity, external_id FROM trades ORDER BY date")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn a_mirror_adds_updates_and_removes() {
        let conn = open_in_memory();
        depot(&conn);
        let none = HashSet::new();
        let first = [
            synced("a", "2026-11-11", QTY as i64 * 2),
            synced("b", "2026-11-12", QTY as i64),
        ];
        let done = mirror(&conn, "depot", "remote", &first, &none).unwrap();
        assert_eq!((done.added, done.updated, done.removed), (2, 0, 0));
        assert_eq!(
            mirror(&conn, "depot", "remote", &first, &none).unwrap(),
            MirrorResult::default()
        );
        let changed = mirror(
            &conn,
            "depot",
            "remote",
            &[synced("a", "2026-11-11", QTY as i64 * 3)],
            &none,
        )
        .unwrap();
        assert_eq!((changed.added, changed.updated, changed.removed), (0, 1, 1));
        assert_eq!(
            mirrored_trades(&conn),
            vec![("remote".into(), QTY as i64 * 3, Some("a".into()))]
        );
        let logged: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM imports WHERE source = 'remote'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(logged, 2);
    }

    #[test]
    fn orders_whose_security_is_unknown_stay() {
        let conn = open_in_memory();
        depot(&conn);
        mirror(
            &conn,
            "depot",
            "remote",
            &[synced("a", "2026-11-11", QTY as i64)],
            &HashSet::new(),
        )
        .unwrap();
        let keep = HashSet::from(["a".to_string()]);
        let done = mirror(&conn, "depot", "remote", &[], &keep).unwrap();
        assert_eq!(done.removed, 0);
        assert_eq!(mirrored_trades(&conn).len(), 1);
    }

    #[test]
    fn orders_from_a_csv_are_taken_over_instead_of_doubled() {
        let conn = open_in_memory();
        depot(&conn);
        let security = save_security(
            &conn,
            SecurityInput {
                id: None,
                name: "Beispiel AG".into(),
                isin: Some("DE0000000009".into()),
                symbol: None,
                kind: "stock".into(),
                currency: None,
            },
        )
        .unwrap();
        conn.execute(
            "INSERT INTO trades (id, account_id, security_id, date, kind, quantity, price_micros, source, created_at)
             VALUES ('csv-1', 'depot', ?1, '2026-11-12', 'buy', 200000000, 100000000, 'csv', '')",
            params![security],
        )
        .unwrap();
        let done = mirror(
            &conn,
            "depot",
            "remote",
            &[synced("a", "2026-11-11", 200_000_000)],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!((done.added, done.updated), (0, 1));
        assert_eq!(
            mirrored_trades(&conn),
            vec![("remote".into(), 200_000_000, Some("a".into()))]
        );
        let symbol: Option<String> = conn
            .query_row(
                "SELECT symbol FROM securities WHERE id = ?1",
                params![security],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(symbol.as_deref(), Some("BSP.DE"));
    }
}
