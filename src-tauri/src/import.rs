use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::util::{fold, iso, new_id, now_ts};

#[derive(Debug, Clone, PartialEq)]
pub struct RawTransaction {
    pub date: NaiveDate,
    pub value_date: Option<NaiveDate>,
    pub amount_cents: i64,
    pub counterparty: Option<String>,
    pub iban: Option<String>,
    pub purpose: Option<String>,
    pub creditor: Option<String>,
    pub mandate: Option<String>,
    pub order: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BalanceCheck {
    pub date: String,
    pub file_cents: i64,
    pub midas_cents: i64,
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct ImportResult {
    pub imported: usize,
    pub duplicates: usize,
    pub skipped: usize,
    pub contracts: usize,
    pub transfers: usize,
    pub other_currency: usize,
    pub balance: Option<BalanceCheck>,
    pub to_review: usize,
    pub new_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ImportLogEntry {
    pub id: String,
    pub account_id: String,
    pub account_name: String,
    pub source: String,
    pub file_name: Option<String>,
    pub created_at: String,
    pub imported: i64,
    pub duplicates: i64,
}

#[derive(Debug, Serialize)]
pub struct ImportLogPage {
    pub items: Vec<ImportLogEntry>,
    pub total_count: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Skipped {
    pub row: usize,
    pub reason: String,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub rows: Vec<RawTransaction>,
    pub skipped: usize,
    pub other_currency: usize,
    pub balance: Option<(NaiveDate, i64)>,
    pub skipped_rows: Vec<Skipped>,
}

pub(crate) fn summary(r: &[String], cols: &[Option<usize>]) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for c in cols.iter().flatten() {
        if let Some(v) = r.get(*c).map(|v| v.trim()).filter(|v| !v.is_empty()) {
            if !parts.contains(&v) {
                parts.push(v);
            }
        }
    }
    if parts.is_empty() {
        parts = r
            .iter()
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .collect();
    }
    let text = parts.join(" · ");
    match text.char_indices().nth(140) {
        Some((i, _)) => format!("{}...", &text[..i]),
        None => text,
    }
}

fn account_currency(conn: &Connection, account_id: &str) -> AppResult<String> {
    conn.query_row(
        "SELECT currency FROM accounts WHERE id = ?1",
        params![account_id],
        |r| r.get(0),
    )
    .map_err(|_| msg(tr!("Account not found", "Konto nicht gefunden")))
}

fn balance_on(conn: &Connection, account_id: &str, date: NaiveDate) -> AppResult<i64> {
    Ok(conn.query_row(
        "SELECT a.opening_balance_cents + coalesce((SELECT SUM(amount_cents) FROM transactions WHERE account_id = a.id AND date <= ?2), 0)
         FROM accounts a WHERE a.id = ?1",
        params![account_id, iso(date)],
        |r| r.get(0),
    )?)
}

fn fingerprint(t: &RawTransaction, n: usize) -> String {
    let key = format!(
        "{}|{}|{}|{}|{n}",
        iso(t.date),
        t.amount_cents,
        t.counterparty
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_lowercase(),
        t.purpose
            .as_deref()
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    );
    Sha256::digest(key.as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn normalized(text: &str) -> String {
    fold(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn name_matches(left: &str, right: &str) -> bool {
    left == right
        || left.starts_with(&format!("{right} "))
        || right.starts_with(&format!("{left} "))
}

fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase()
}

fn named_in(row: &RawTransaction, known_name: &str) -> bool {
    let wanted: Vec<String> = crate::names::key(known_name)
        .split(' ')
        .map(str::to_string)
        .collect();
    if !wanted.iter().any(|w| w.chars().count() >= 3) {
        return false;
    }
    let text = format!(
        "{} {}",
        row.counterparty.as_deref().unwrap_or_default(),
        row.purpose.as_deref().unwrap_or_default()
    );
    let have: HashSet<String> = fold(&text).split_whitespace().map(str::to_string).collect();
    wanted.iter().all(|w| have.contains(w))
}

fn names_in(row: &RawTransaction, known: &str) -> bool {
    let wanted = crate::names::key(row.counterparty.as_deref().unwrap_or_default());
    let have: HashSet<&str> = known.split_whitespace().collect();
    wanted.split(' ').any(|w| w.chars().count() >= 3) && wanted.split(' ').all(|w| have.contains(w))
}

fn same_booking(
    row: &RawTransaction,
    known_name: &str,
    known_purpose: &str,
    known_iban: &str,
    known_kind: &str,
) -> bool {
    let incoming_name = crate::names::key(row.counterparty.as_deref().unwrap_or_default());
    let known_key = crate::names::key(known_name);
    let same_name = !incoming_name.is_empty()
        && !known_key.is_empty()
        && name_matches(&incoming_name, &known_key);
    let incoming_purpose = normalized(row.purpose.as_deref().unwrap_or_default());
    let known_purpose = normalized(known_purpose);
    let same_purpose = !incoming_purpose.is_empty() && incoming_purpose == known_purpose;
    let known_iban = squash(known_iban);
    let same_iban = known_iban.len() >= 15
        && (row.iban.as_deref().map(squash) == Some(known_iban.clone())
            || squash(row.purpose.as_deref().unwrap_or_default()).contains(&known_iban));
    let known_text = fold(&format!("{known_name} {known_purpose}"));
    same_name
        || same_purpose
        || same_iban
        || named_in(row, known_name)
        || names_in(row, &known_text)
        || (row.order && known_kind == "transfer")
}

const TOLERANCE_DAYS: i64 = 3;

fn duplicates(
    conn: &Connection,
    account_id: &str,
    rows: &[RawTransaction],
) -> AppResult<Vec<bool>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, coalesce(t.name, ''), coalesce(t.counterparty, ''), coalesce(t.purpose, ''), coalesce(t.counterparty_iban, ''),
                coalesce((SELECT c.kind FROM categories c WHERE c.id = t.category_id), '')
         FROM transactions t WHERE t.account_id = ?1 AND t.amount_cents = ?2 AND t.date BETWEEN ?3 AND ?4
         ORDER BY abs(julianday(t.date) - julianday(?5)), t.id",
    )?;
    let mut found = vec![false; rows.len()];
    let mut claimed = HashSet::new();
    for days in [0, TOLERANCE_DAYS] {
        let span = Duration::days(days);
        for (row, flag) in rows.iter().zip(&mut found) {
            if *flag {
                continue;
            }
            let existing = stmt.query_map(
                params![
                    account_id,
                    row.amount_cents,
                    iso(row.date - span),
                    iso(row.date + span),
                    iso(row.date)
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                },
            )?;
            for entry in existing {
                let (id, name, counterparty, purpose, iban, kind) = entry?;
                if claimed.contains(&id) {
                    continue;
                }
                if [name.as_str(), counterparty.as_str()]
                    .iter()
                    .any(|known| same_booking(row, known, &purpose, &iban, &kind))
                {
                    claimed.insert(id);
                    *flag = true;
                    break;
                }
            }
        }
    }
    Ok(found)
}

pub fn ingest(
    conn: &Connection,
    account_id: &str,
    source: &str,
    file_name: Option<String>,
    parsed: Parsed,
) -> AppResult<ImportResult> {
    let currency = account_currency(conn, account_id)?;
    let Parsed {
        rows,
        skipped,
        other_currency,
        balance,
        ..
    } = parsed;
    let tx = conn.unchecked_transaction()?;
    let now = now_ts();
    let import_id = new_id();
    tx.execute(
        "INSERT INTO imports (id, account_id, source, file_name, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![import_id, account_id, source, file_name, now],
    )?;
    let known = duplicates(&tx, account_id, &rows)?;
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut inserted = Vec::new();
    let mut duplicates = 0;
    for (row, known) in rows.iter().zip(known) {
        let base = fingerprint(row, 0);
        let n = seen.entry(base).or_insert(0);
        let external = fingerprint(row, *n);
        *n += 1;
        if known {
            duplicates += 1;
            continue;
        }
        let id = new_id();
        let changed = tx.execute(
            "INSERT INTO transactions (id, account_id, date, value_date, amount_cents, currency, counterparty, counterparty_iban, purpose,
                 source, external_id, creditor_id, mandate_ref, import_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)
             ON CONFLICT DO NOTHING",
            params![id, account_id, iso(row.date), row.value_date.map(iso), row.amount_cents, currency, row.counterparty, row.iban, row.purpose, source, external, row.creditor, row.mandate, import_id, now],
        )?;
        if changed == 0 {
            duplicates += 1;
        } else {
            inserted.push(id);
        }
    }
    tx.execute(
        "UPDATE imports SET imported = ?2, duplicates = ?3 WHERE id = ?1",
        params![import_id, inserted.len() as i64, duplicates as i64],
    )?;
    crate::rules::apply_to(&tx, &inserted)?;
    let transfers = crate::transfers::link_new(&tx, &inserted)?;
    crate::refunds::link_new(&tx, &inserted)?;
    tx.commit()?;
    let balance = match balance {
        Some((date, file_cents)) => Some(BalanceCheck {
            date: iso(date),
            file_cents,
            midas_cents: balance_on(conn, account_id, date)?,
        }),
        None => None,
    };
    Ok(ImportResult {
        imported: inserted.len(),
        duplicates,
        skipped,
        contracts: crate::detect::adopt(conn)?,
        transfers,
        other_currency,
        balance,
        to_review: crate::review::review_count(conn)?,
        new_ids: inserted,
    })
}

#[cfg(test)]
pub fn list_imports(conn: &Connection) -> AppResult<Vec<ImportLogEntry>> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.account_id, a.name, i.source, i.file_name, i.created_at, i.imported, i.duplicates
         FROM imports i JOIN accounts a ON a.id = i.account_id
         ORDER BY i.created_at DESC, i.id DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(ImportLogEntry {
            id: r.get(0)?,
            account_id: r.get(1)?,
            account_name: r.get(2)?,
            source: r.get(3)?,
            file_name: r.get(4)?,
            created_at: r.get(5)?,
            imported: r.get(6)?,
            duplicates: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn list_imports_page(conn: &Connection, limit: i64, offset: i64) -> AppResult<ImportLogPage> {
    let total_count: i64 = conn.query_row("SELECT COUNT(*) FROM imports", [], |r| r.get(0))?;
    let mut stmt = conn.prepare(
        "SELECT i.id, i.account_id, a.name, i.source, i.file_name, i.created_at, i.imported, i.duplicates
         FROM imports i JOIN accounts a ON a.id = i.account_id
         ORDER BY i.created_at DESC, i.id DESC
         LIMIT ?1 OFFSET ?2",
    )?;
    let rows = stmt.query_map(params![limit.clamp(1, 100), offset.max(0)], |r| {
        Ok(ImportLogEntry {
            id: r.get(0)?,
            account_id: r.get(1)?,
            account_name: r.get(2)?,
            source: r.get(3)?,
            file_name: r.get(4)?,
            created_at: r.get(5)?,
            imported: r.get(6)?,
            duplicates: r.get(7)?,
        })
    })?;
    Ok(ImportLogPage {
        items: rows.collect::<Result<_, _>>()?,
        total_count,
    })
}

fn drop_empty_log(conn: &Connection, account_id: &str, source: &str) -> AppResult<()> {
    conn.execute(
        "DELETE FROM imports WHERE account_id = ?1 AND source = ?2 AND imported = 0",
        params![account_id, source],
    )?;
    Ok(())
}

const SYNC_TOLERANCE_DAYS: i64 = 2;

fn known_by_amount(
    conn: &Connection,
    account_id: &str,
    rows: &[RawTransaction],
) -> AppResult<Vec<bool>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM transactions WHERE account_id = ?1 AND amount_cents = ?2 AND date BETWEEN ?3 AND ?4
         ORDER BY abs(julianday(date) - julianday(?5)), id",
    )?;
    let mut found = vec![false; rows.len()];
    let mut claimed = HashSet::new();
    for days in [0, SYNC_TOLERANCE_DAYS] {
        let span = Duration::days(days);
        for (row, flag) in rows.iter().zip(&mut found) {
            if *flag {
                continue;
            }
            let ids = stmt
                .query_map(
                    params![
                        account_id,
                        row.amount_cents,
                        iso(row.date - span),
                        iso(row.date + span),
                        iso(row.date)
                    ],
                    |r| r.get::<_, String>(0),
                )?
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(id) = ids.into_iter().find(|id| !claimed.contains(id)) {
                claimed.insert(id);
                *flag = true;
            }
        }
    }
    Ok(found)
}

pub fn ingest_synced(
    conn: &Connection,
    account_id: &str,
    source: &str,
    mut parsed: Parsed,
) -> AppResult<ImportResult> {
    let all = parsed.rows.len();
    parsed.rows.retain(|r| r.amount_cents != 0);
    parsed.skipped += all - parsed.rows.len();
    let known = known_by_amount(conn, account_id, &parsed.rows)?;
    let before = parsed.rows.len();
    parsed.rows = parsed
        .rows
        .into_iter()
        .zip(known)
        .filter_map(|(row, known)| (!known).then_some(row))
        .collect();
    let dropped = before - parsed.rows.len();
    let mut result = ingest(conn, account_id, source, None, parsed)?;
    result.duplicates += dropped;
    if result.imported == 0 {
        drop_empty_log(conn, account_id, source)?;
    }
    Ok(result)
}

pub fn clear_import_log(conn: &Connection) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM imports", [])?;
    tx.commit()?;
    Ok(())
}

pub fn rollback_import(conn: &Connection, id: String) -> AppResult<usize> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM imports WHERE id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    if exists == 0 {
        return Err(msg(tr!("Import not found", "Import nicht gefunden")));
    }
    crate::db::backup_before_rollback(conn)?;
    let tx = conn.unchecked_transaction()?;
    let count: i64 = tx.query_row(
        "SELECT (SELECT COUNT(*) FROM transactions WHERE import_id = ?1)
              + (SELECT COUNT(*) FROM trades WHERE import_id = ?1)",
        params![id],
        |r| r.get(0),
    )?;
    tx.execute("DELETE FROM trades WHERE import_id = ?1", params![id])?;
    tx.execute("DELETE FROM transactions WHERE import_id = ?1", params![id])?;
    tx.execute("DELETE FROM imports WHERE id = ?1", params![id])?;
    tx.commit()?;
    Ok(count as usize)
}

const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes
            .iter()
            .map(|&b| {
                if (0x80..0xA0).contains(&b) {
                    CP1252[(b - 0x80) as usize]
                } else {
                    b as char
                }
            })
            .collect(),
    }
}

pub(crate) fn delimiter(text: &str) -> u8 {
    let head: String = text.lines().take(30).collect::<Vec<_>>().join("\n");
    let count = |c: char| head.matches(c).count();
    let (semi, tab, comma) = (count(';'), count('\t'), count(','));
    if tab > semi && tab > comma {
        b'\t'
    } else if semi > 0 && semi * 3 >= comma {
        b';'
    } else {
        b','
    }
}

pub(crate) fn read_rows(text: &str, delim: u8) -> Vec<Vec<String>> {
    csv::ReaderBuilder::new()
        .delimiter(delim)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes())
        .records()
        .filter_map(Result::ok)
        .map(|r| r.iter().map(|c| c.trim().to_string()).collect::<Vec<_>>())
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .collect()
}

pub fn parse_fixed(raw: &str, decimals: u32) -> Option<i64> {
    parse_decimal(raw, decimals, None)
}

pub fn parse_decimal(raw: &str, decimals: u32, sep: Option<char>) -> Option<i64> {
    let mut s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '€' && *c != '\'')
        .collect();
    s = s
        .trim_end_matches("EUR")
        .trim_start_matches("EUR")
        .to_string();
    let mut negative = false;
    if let Some(rest) = s.strip_prefix(['-', '−']) {
        negative = true;
        s = rest.to_string();
    } else if let Some(rest) = s.strip_suffix('-') {
        negative = true;
        s = rest.to_string();
    }
    s = s.trim_start_matches('+').to_string();
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '.')
    {
        return None;
    }
    let (int, frac) = match sep {
        Some(sep) => match s.rfind(sep) {
            Some(i) => (s[..i].to_string(), s[i + 1..].to_string()),
            None => (s.clone(), String::new()),
        },
        None => match s.rfind([',', '.']) {
            Some(i)
                if s.len() - i - 1 != 3
                    || s[..i].contains(if &s[i..=i] == "," { '.' } else { ',' }) =>
            {
                (s[..i].to_string(), s[i + 1..].to_string())
            }
            _ => (s.clone(), String::new()),
        },
    };
    let int: String = int.chars().filter(|c| c.is_ascii_digit()).collect();
    if frac.len() > 12 || frac.contains([',', '.']) {
        return None;
    }
    let mut frac = frac;
    while frac.len() < decimals as usize {
        frac.push('0');
    }
    let scaled: i64 = format!(
        "{}{}",
        if int.is_empty() { "0" } else { &int },
        &frac[..decimals as usize]
    )
    .parse()
    .ok()?;
    Some(if negative { -scaled } else { scaled })
}

pub fn parse_date_any(raw: &str) -> Option<NaiveDate> {
    let s = raw.trim();
    let day = s.split(['T', ' ']).next().unwrap_or(s);
    [s, day].into_iter().find_map(|v| {
        [
            "%d.%m.%Y", "%d.%m.%y", "%Y-%m-%d", "%d/%m/%Y", "%d-%m-%Y", "%Y/%m/%d",
        ]
        .iter()
        .find_map(|f| {
            NaiveDate::parse_from_str(v, f)
                .ok()
                .filter(|d| d.year() >= 1900)
        })
    })
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, schemars::JsonSchema)]
#[serde(default)]
pub struct CsvMapping {
    pub delimiter: String,
    pub header_row: Option<usize>,
    pub date_col: Option<usize>,
    pub value_date_col: Option<usize>,
    pub amount_col: Option<usize>,
    pub debit_col: Option<usize>,
    pub credit_col: Option<usize>,
    pub counterparty_col: Option<usize>,
    pub recipient_col: Option<usize>,
    pub sender_col: Option<usize>,
    pub iban_col: Option<usize>,
    pub purpose_col: Option<usize>,
    pub currency_col: Option<usize>,
    pub balance_col: Option<usize>,
    pub status_col: Option<usize>,
    pub code_col: Option<usize>,
    pub related_col: Option<usize>,
    pub creditor_col: Option<usize>,
    pub mandate_col: Option<usize>,
    pub format: Option<String>,
}

pub(crate) fn has(cell: &str, words: &[&str]) -> bool {
    words.iter().any(|w| cell.contains(w))
}

const COLUMNS: &str = include_str!("../data/columns.csv");

fn words(role: &str) -> &'static [&'static str] {
    static WORDS: std::sync::OnceLock<HashMap<&'static str, Vec<&'static str>>> =
        std::sync::OnceLock::new();
    WORDS
        .get_or_init(|| {
            let mut map: HashMap<&'static str, Vec<&'static str>> = HashMap::new();
            for line in COLUMNS.lines().skip(1).filter(|l| !l.trim().is_empty()) {
                if let Some((role, word)) = line.split_once(';') {
                    map.entry(role.trim()).or_default().push(word.trim());
                }
            }
            map
        })
        .get(role)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn amount_column(cells: &[String]) -> Option<usize> {
    cells
        .iter()
        .enumerate()
        .filter(|(_, c)| !has(c, words("not_amount")))
        .filter_map(|(i, c)| {
            let rank = words("amount").iter().position(|w| c.contains(w))?;
            Some((!c.trim().starts_with(words("amount")[rank]), rank, i))
        })
        .min()
        .map(|(_, _, i)| i)
}

fn guess_mapping(rows: &[Vec<String>]) -> (Option<usize>, CsvMapping) {
    let header = rows.iter().take(30).position(|r| {
        let cells: Vec<String> = r.iter().map(|c| c.to_lowercase()).collect();
        cells.len() >= 3
            && cells.iter().any(|c| has(c, words("date")))
            && cells
                .iter()
                .any(|c| has(c, words("amount")) || has(c, words("debit")))
    });
    let mut m = CsvMapping {
        header_row: header,
        ..Default::default()
    };
    if let Some(h) = header {
        for (i, cell) in rows[h].iter().map(|c| c.to_lowercase()).enumerate() {
            let slot = if has(&cell, words("balance")) || has(&cell, words("currency")) {
                continue;
            } else if has(&cell, words("value_date")) {
                &mut m.value_date_col
            } else if has(&cell, words("iban")) {
                &mut m.iban_col
            } else if has(&cell, words("purpose")) && !has(&cell, words("mandate")) {
                &mut m.purpose_col
            } else if has(&cell, words("date")) {
                &mut m.date_col
            } else if has(&cell, words("debit")) {
                &mut m.debit_col
            } else if has(&cell, words("credit")) {
                &mut m.credit_col
            } else if has(&cell, words("amount")) {
                continue;
            } else if has(&cell, words("recipient")) && has(&cell, words("sender")) {
                &mut m.counterparty_col
            } else if has(&cell, words("recipient")) {
                &mut m.recipient_col
            } else if has(&cell, words("sender")) {
                &mut m.sender_col
            } else if has(&cell, words("counterparty")) {
                &mut m.counterparty_col
            } else {
                continue;
            };
            if slot.is_none() {
                *slot = Some(i);
            }
        }
        let cells: Vec<String> = rows[h].iter().map(|c| c.trim().to_lowercase()).collect();
        let find = |words: &[&str]| cells.iter().position(|c| has(c, words));
        let exact = |words: &[&str]| cells.iter().position(|c| words.contains(&c.as_str()));
        m.amount_col = amount_column(&cells);
        m.currency_col = find(words("currency"));
        m.balance_col = find(words("balance"));
        m.status_col = find(words("status")).or_else(|| exact(words("status_exact")));
        m.code_col = exact(words("code_exact"));
        m.related_col = find(words("related"));
        m.creditor_col = find(words("creditor"));
        m.mandate_col = find(words("mandate"));
    }
    if m.amount_col.is_some() {
        m.debit_col = None;
        m.credit_col = None;
    }
    if m.counterparty_col.is_some() || m.recipient_col.is_none() || m.sender_col.is_none() {
        m.counterparty_col = m.counterparty_col.or(m.recipient_col).or(m.sender_col);
        m.recipient_col = None;
        m.sender_col = None;
    }
    (header, m)
}

const MAX_BYTES: usize = 10_000_000;
pub(crate) const MAX_CENTS: i64 = 1_000_000_000_000;

pub(crate) fn check_size(bytes: &[u8]) -> AppResult<()> {
    if bytes.len() > MAX_BYTES {
        return Err(msg(tr!(
            "The file is too large (max. 10 MB)",
            "Die Datei ist zu groß (max. 10 MB)"
        )));
    }
    Ok(())
}

fn latest(balances: &[(NaiveDate, i64)]) -> Option<(NaiveDate, i64)> {
    let (first, last) = (balances.first()?, balances.last()?);
    Some(if first.0 > last.0 { *first } else { *last })
}

pub fn parse_with(rows: &[Vec<String>], m: &CsvMapping, currency: &str) -> AppResult<Parsed> {
    let date_col = m
        .date_col
        .ok_or_else(|| msg(tr!("Choose the date column", "Spalte für das Datum wählen")))?;
    if m.amount_col.is_none() && m.debit_col.is_none() && m.credit_col.is_none() {
        return Err(msg(tr!(
            "Choose the amount column",
            "Spalte für den Betrag wählen"
        )));
    }
    let cell = |r: &Vec<String>, c: Option<usize>| {
        c.and_then(|c| r.get(c))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let start = m.header_row.map(|h| h + 1).unwrap_or(0);
    let body = &rows[start.min(rows.len())..];
    let amount_of = |r: &Vec<String>| match m.amount_col {
        Some(c) => cell(r, Some(c)).and_then(|a| parse_fixed(&a, 2)),
        None => {
            let debit = cell(r, m.debit_col)
                .and_then(|a| parse_fixed(&a, 2))
                .map(|v| -v.abs());
            let credit = cell(r, m.credit_col)
                .and_then(|a| parse_fixed(&a, 2))
                .map(|v| v.abs());
            debit
                .or(credit)
                .map(|_| debit.unwrap_or(0) + credit.unwrap_or(0))
        }
    };
    let party = |r: &Vec<String>, amount: i64| {
        cell(r, m.counterparty_col).or_else(|| {
            cell(
                r,
                if amount < 0 {
                    m.recipient_col
                } else {
                    m.sender_col
                },
            )
        })
    };
    let names: HashMap<String, (String, i64)> = body
        .iter()
        .filter_map(|r| {
            let amount = amount_of(r)?;
            Some((cell(r, m.code_col)?, (party(r, amount)?, amount.signum())))
        })
        .collect();
    let shown = [
        Some(date_col),
        m.counterparty_col,
        m.recipient_col,
        m.sender_col,
        m.amount_col,
        m.debit_col,
        m.credit_col,
        m.purpose_col,
    ];
    let mut out = Parsed::default();
    let mut balances = Vec::new();
    let mut held = 0;
    for (i, r) in body.iter().enumerate() {
        let mut skip = |reason: String| {
            out.skipped += 1;
            out.skipped_rows.push(Skipped {
                row: start + i + 1,
                reason,
                text: summary(r, &shown),
            });
        };
        let Some(date) = cell(r, Some(date_col)).and_then(|d| parse_date_any(&d)) else {
            skip(tr!("No date", "Kein Datum"));
            continue;
        };
        if cell(r, m.currency_col).is_some_and(|c| !c.eq_ignore_ascii_case(currency)) {
            out.other_currency += 1;
            continue;
        }
        if cell(r, m.status_col).is_some_and(|s| has(&s.to_lowercase(), words("pending"))) {
            skip(tr!("Not booked yet", "Noch nicht gebucht"));
            continue;
        }
        if let Some(balance) = cell(r, m.balance_col).and_then(|b| parse_fixed(&b, 2)) {
            balances.push((date, balance));
        }
        let amount = amount_of(r);
        let Some(amount) = amount.filter(|a| *a != 0 && a.abs() <= MAX_CENTS) else {
            skip(match amount {
                Some(a) if a != 0 => tr!("Amount implausible", "Betrag unplausibel"),
                _ => tr!("No amount, no money moved", "Kein Betrag, kein Geld bewegt"),
            });
            continue;
        };
        let purpose =
            cell(r, m.purpose_col).map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "));
        if purpose
            .as_deref()
            .is_some_and(|p| words("hold").iter().any(|h| fold(p).contains(h)))
        {
            held += amount;
            skip(tr!(
                "Card hold, not booked",
                "Kartenreservierung, nicht gebucht"
            ));
            continue;
        }
        out.rows.push(RawTransaction {
            date,
            value_date: cell(r, m.value_date_col).and_then(|d| parse_date_any(&d)),
            amount_cents: amount,
            counterparty: party(r, amount).or_else(|| {
                cell(r, m.related_col)
                    .and_then(|c| names.get(&c))
                    .filter(|(_, sign)| *sign == amount.signum())
                    .map(|(name, _)| name.clone())
            }),
            iban: cell(r, m.iban_col).map(|i| crate::accounts::normalize_iban(&i)),
            purpose,
            creditor: cell(r, m.creditor_col).filter(|c| c.chars().any(|ch| ch.is_ascii_digit())),
            mandate: cell(r, m.mandate_col),
            order: false,
        });
    }
    out.balance = latest(&balances).map(|(date, cents)| (date, cents - held));
    Ok(out)
}

#[cfg(test)]
pub(crate) struct CsvPreview {
    pub mapping: CsvMapping,
}

#[cfg(test)]
pub(crate) fn csv_preview(conn: &Connection, bytes: Vec<u8>) -> AppResult<CsvPreview> {
    Ok(CsvPreview {
        mapping: import_preview(conn, bytes)?.bookings.expect("bookings"),
    })
}

pub fn parse(rows: &[Vec<String>], m: &CsvMapping, currency: &str) -> AppResult<Parsed> {
    match &m.format {
        Some(id) => Ok((crate::adapters::by_id(id)?.bookings)(rows, currency)),
        None => parse_with(rows, m, currency),
    }
}

#[derive(Debug, Serialize)]
pub struct ImportPreview {
    pub rows: Vec<Vec<String>>,
    pub format: Option<String>,
    pub bookings: Option<CsvMapping>,
    pub orders: Option<crate::depot_import::TradeMapping>,
}

pub fn import_preview(_conn: &Connection, bytes: Vec<u8>) -> AppResult<ImportPreview> {
    check_size(&bytes)?;
    let text = decode(&bytes);
    let delim = delimiter(&text);
    let rows = read_rows(&text, delim);
    if rows.is_empty() {
        return Err(msg(tr!("The file is empty", "Die Datei ist leer")));
    }
    let delimiter = (delim as char).to_string();
    let preview = |bookings, orders, format: Option<&crate::adapters::Adapter>| ImportPreview {
        rows: rows.iter().take(60).cloned().collect(),
        format: format.map(|a| a.name.to_string()),
        bookings,
        orders,
    };
    if let Some(adapter) = crate::adapters::detect(&rows) {
        let id = Some(adapter.id.to_string());
        return Ok(preview(
            Some(CsvMapping {
                delimiter: delimiter.clone(),
                format: id.clone(),
                ..Default::default()
            }),
            Some(crate::depot_import::TradeMapping {
                delimiter: delimiter.clone(),
                format: id,
                ..Default::default()
            }),
            Some(adapter),
        ));
    }
    let (_, mut bookings) = guess_mapping(&rows);
    bookings.delimiter = delimiter.clone();
    let mut orders = crate::depot_import::guess_mapping(&rows);
    orders.delimiter = delimiter;
    let has_orders =
        orders.header_row.is_some() && (orders.isin_col.is_some() || orders.quantity_col.is_some());
    let has_bookings = bookings.date_col.is_some()
        && (bookings.amount_col.is_some() || bookings.debit_col.is_some());
    Ok(preview(
        (has_bookings || !has_orders).then_some(bookings),
        has_orders.then_some(orders),
        None,
    ))
}

pub(crate) fn rows_of(bytes: &[u8], delim: &str) -> AppResult<Vec<Vec<String>>> {
    check_size(bytes)?;
    let text = decode(bytes);
    let delim = delim.bytes().next().unwrap_or_else(|| delimiter(&text));
    Ok(read_rows(&text, delim))
}

pub fn csv_import(
    conn: &Connection,
    account_id: String,
    file_name: Option<String>,
    bytes: Vec<u8>,
    mapping: CsvMapping,
) -> AppResult<ImportResult> {
    let currency = account_currency(conn, &account_id)?;
    let parsed = parse(&rows_of(&bytes, &mapping.delimiter)?, &mapping, &currency)?;
    crate::db::backup_before_import(conn)?;
    ingest(conn, &account_id, "csv", file_name, parsed)
}

#[derive(Debug, Serialize)]
pub struct DraftRow {
    pub date: String,
    pub amount_cents: i64,
    pub counterparty: Option<String>,
    pub purpose: Option<String>,
    pub display_name: Option<String>,
    pub category_id: Option<String>,
    pub category_source: Option<String>,
    pub duplicate: bool,
}

#[derive(Debug, Serialize)]
pub struct ImportDraft {
    pub rows: Vec<DraftRow>,
    pub skipped: usize,
    pub skipped_rows: Vec<Skipped>,
    pub other_currency: usize,
    pub balance: Option<BalanceCheck>,
}

pub fn csv_draft(
    conn: &Connection,
    account_id: String,
    bytes: Vec<u8>,
    mapping: CsvMapping,
) -> AppResult<ImportDraft> {
    let currency = account_currency(conn, &account_id)?;
    let Parsed {
        rows: parsed,
        skipped,
        other_currency,
        balance,
        skipped_rows,
    } = parse(&rows_of(&bytes, &mapping.delimiter)?, &mapping, &currency)?;
    let known = duplicates(conn, &account_id, &parsed)?;
    let balance = match balance {
        Some((date, file_cents)) => {
            let fresh: i64 = parsed
                .iter()
                .zip(&known)
                .filter(|(r, dup)| !**dup && r.date <= date)
                .map(|(r, _)| r.amount_cents)
                .sum();
            Some(BalanceCheck {
                date: iso(date),
                file_cents,
                midas_cents: balance_on(conn, &account_id, date)? + fresh,
            })
        }
        None => None,
    };
    let drafts: Vec<crate::rules::Draft> = parsed
        .iter()
        .map(|r| crate::rules::Draft {
            date: r.date,
            amount: r.amount_cents,
            counterparty: r.counterparty.as_deref(),
            purpose: r.purpose.as_deref(),
            iban: r.iban.as_deref(),
            creditor: r.creditor.as_deref(),
            mandate: r.mandate.as_deref(),
        })
        .collect();
    let decisions = crate::rules::categories_for(conn, &account_id, &drafts)?;
    let rows = parsed
        .into_iter()
        .zip(known)
        .zip(decisions)
        .map(|((r, duplicate), decided)| DraftRow {
            date: iso(r.date),
            amount_cents: r.amount_cents,
            counterparty: r.counterparty,
            purpose: r.purpose,
            display_name: decided.name,
            category_id: decided.category_id,
            category_source: decided.category_source,
            duplicate,
        })
        .collect();
    Ok(ImportDraft {
        rows,
        skipped,
        skipped_rows,
        other_currency,
        balance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::transactions::tests::account;
    use crate::transactions::{list_transactions, TransactionFilter};

    const DKB: &str = "\"Girokonto\";\"DE89370400440532013000\"\n\"Kontostand vom 24.11.2026:\";\"1.234,56 EUR\"\n\n\
\"Buchungsdatum\";\"Wertstellung\";\"Status\";\"Zahlungspflichtige*r\";\"Zahlungsempfänger*in\";\"Verwendungszweck\";\"Umsatztyp\";\"IBAN\";\"Betrag (€)\"\n\
\"20.11.26\";\"20.11.26\";\"Gebucht\";\"Max Mustermann\";\"REWE Markt GmbH\";\"Einkauf 4711\";\"Ausgang\";\"DE02120300000000202051\";\"-23,45\"\n\
\"18.11.26\";\"18.11.26\";\"Gebucht\";\"Arbeitgeber GmbH\";\"Max Mustermann\";\"Gehalt November\";\"Eingang\";\"DE02120300000000202051\";\"2.850,00\"\n\
\"18.11.26\";\"18.11.26\";\"Gebucht\";\"Max Mustermann\";\"REWE Markt GmbH\";\"Einkauf 4711\";\"Ausgang\";\"DE02120300000000202051\";\"-23,45\"\n\
\"kaputt\";\"\";\"\";\"\";\"\";\"\";\"\";\"\";\"\"\n";

    #[test]
    fn parses_amounts_in_both_notations() {
        assert_eq!(parse_fixed("-1.234,56", 2), Some(-123456));
        assert_eq!(parse_fixed("1,234.56", 2), Some(123456));
        assert_eq!(parse_fixed("12,5", 2), Some(1250));
        assert_eq!(parse_fixed("1.234", 2), Some(123400));
        assert_eq!(parse_fixed("23,45-", 2), Some(-2345));
        assert_eq!(parse_fixed("−7,00 €", 2), Some(-700));
        assert_eq!(parse_fixed("101,123456", 6), Some(101_123_456));
        assert_eq!(parse_fixed("abc", 2), None);
        assert_eq!(parse_decimal("11.200000", 2, Some('.')), Some(1120));
        assert_eq!(parse_fixed("108.000000", 2), Some(10800));
        assert_eq!(
            parse_decimal("75.6595140000", 6, Some('.')),
            Some(75_659_514)
        );
    }

    #[test]
    fn decodes_windows_1252() {
        assert_eq!(decode(&[0x4D, 0xFC, 0x6C, 0x6C, 0x20, 0x80]), "Müll €");
        assert_eq!(decode("Grüße".as_bytes()), "Grüße");
    }

    #[test]
    fn guesses_bank_layout_after_preamble() {
        let p = csv_preview(&open_in_memory(), DKB.as_bytes().to_vec()).unwrap();
        let m = p.mapping;
        assert_eq!(m.delimiter, ";");
        assert_eq!(m.header_row, Some(2));
        assert_eq!(m.date_col, Some(0));
        assert_eq!(m.value_date_col, Some(1));
        assert_eq!(m.amount_col, Some(8));
        assert_eq!(m.counterparty_col, None);
        assert_eq!((m.sender_col, m.recipient_col), (Some(3), Some(4)));
        assert_eq!(m.purpose_col, Some(5));
        assert_eq!(m.iban_col, Some(7));
    }

    #[test]
    fn separate_sender_and_recipient_columns_follow_the_direction() {
        let m = csv_preview(&open_in_memory(), DKB.as_bytes().to_vec())
            .unwrap()
            .mapping;
        let rows = read_rows(DKB, b';');
        let p = parse_with(&rows, &m, "EUR").unwrap();
        let names: Vec<_> = p.rows.iter().map(|r| r.counterparty.as_deref()).collect();
        assert_eq!(
            names,
            [
                Some("REWE Markt GmbH"),
                Some("Arbeitgeber GmbH"),
                Some("REWE Markt GmbH")
            ]
        );
    }

    #[test]
    fn a_single_recipient_column_counts_for_both_directions() {
        let csv = "Datum;Empfänger;Betrag\n01.12.26;Arbeitgeber GmbH;100,00\n";
        let m = csv_preview(&open_in_memory(), csv.as_bytes().to_vec())
            .unwrap()
            .mapping;
        assert_eq!(m.counterparty_col, Some(1));
        assert_eq!((m.sender_col, m.recipient_col), (None, None));
    }

    #[test]
    fn imports_once_and_skips_duplicates_on_reimport() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut m = csv_preview(&open_in_memory(), DKB.as_bytes().to_vec())
            .unwrap()
            .mapping;
        m.counterparty_col = Some(4);
        let first = csv_import(
            &conn,
            "giro".into(),
            Some("dkb.csv".into()),
            DKB.as_bytes().to_vec(),
            m.clone(),
        )
        .unwrap();
        assert_eq!(first.new_ids.len(), 3);
        assert_eq!(
            first,
            ImportResult {
                imported: 3,
                duplicates: 0,
                skipped: 1,
                to_review: 1,
                new_ids: first.new_ids.clone(),
                ..Default::default()
            }
        );
        let again = csv_import(&conn, "giro".into(), None, DKB.as_bytes().to_vec(), m).unwrap();
        assert_eq!(
            again,
            ImportResult {
                imported: 0,
                duplicates: 3,
                skipped: 1,
                to_review: 1,
                ..Default::default()
            }
        );
        let page = list_transactions(&conn, TransactionFilter::default()).unwrap();
        assert_eq!(page.income_cents, 285_000);
        assert_eq!(
            page.items[0].counterparty.as_deref(),
            Some("REWE Markt GmbH")
        );
        assert_eq!(page.items[0].date, "2026-11-20");
    }

    #[test]
    fn matches_transactions_from_other_sources_once() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (date, cents) in [("2026-11-20", -2345), ("2026-11-15", -2345)] {
            crate::transactions::save_transaction(
                &conn,
                crate::transactions::tests::input("giro", date, cents, "REWE"),
            )
            .unwrap();
        }
        let mut m = csv_preview(&conn, DKB.as_bytes().to_vec()).unwrap().mapping;
        m.counterparty_col = Some(4);
        let draft = csv_draft(&conn, "giro".into(), DKB.as_bytes().to_vec(), m.clone()).unwrap();
        let flags: Vec<bool> = draft.rows.iter().map(|r| r.duplicate).collect();
        assert_eq!(flags, vec![true, false, true]);
        assert_eq!(draft.rows[0].display_name.as_deref(), Some("REWE"));
        assert_eq!(draft.rows[0].category_id.as_deref(), Some("groceries"));
        assert_eq!(draft.rows[0].category_source.as_deref(), Some("merchant"));
        let result = csv_import(&conn, "giro".into(), None, DKB.as_bytes().to_vec(), m).unwrap();
        assert_eq!((result.imported, result.duplicates), (1, 2));
    }

    #[test]
    fn one_existing_booking_only_marks_one_incoming_row_as_duplicate() {
        let conn = open_in_memory();
        account(&conn, "giro");
        crate::transactions::save_transaction(
            &conn,
            crate::transactions::tests::input("giro", "2026-11-20", -2345, "REWE"),
        )
        .unwrap();
        let row = RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            value_date: None,
            amount_cents: -2345,
            counterparty: Some("REWE".into()),
            iban: None,
            purpose: None,
            creditor: None,
            mandate: None,
            order: false,
        };
        assert_eq!(
            duplicates(&conn, "giro", &[row.clone(), row]).unwrap(),
            vec![true, false]
        );
    }

    #[test]
    fn a_renamed_booking_still_matches_its_raw_bank_text_and_purpose() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let saved = crate::transactions::save_transaction(
            &conn,
            crate::transactions::tests::input(
                "giro",
                "2026-11-20",
                -2345,
                "4711 KIOSK SONNE//BERLIN/DE",
            ),
        )
        .unwrap();
        conn.execute(
            "UPDATE transactions SET name = 'Sonnenkiosk' WHERE id = ?1",
            params![saved.id],
        )
        .unwrap();
        let row = |counterparty: &str, purpose: &str| RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            value_date: None,
            amount_cents: -2345,
            counterparty: Some(counterparty.into()),
            iban: None,
            purpose: Some(purpose.into()),
            creditor: None,
            mandate: None,
            order: false,
        };
        assert_eq!(
            duplicates(&conn, "giro", &[row("4711 KIOSK SONNE//BERLIN/DE", "")]).unwrap(),
            vec![true]
        );
        conn.execute(
            "UPDATE transactions SET purpose = 'Rechnung 4711' WHERE id = ?1",
            params![saved.id],
        )
        .unwrap();
        assert_eq!(
            duplicates(&conn, "giro", &[row("Anderer Absender", "Rechnung 4711")]).unwrap(),
            vec![true]
        );
    }

    #[test]
    fn a_booking_shifted_by_a_day_is_still_a_duplicate() {
        let conn = open_in_memory();
        account(&conn, "giro");
        crate::transactions::save_transaction(
            &conn,
            crate::transactions::tests::input("giro", "2026-11-19", -2345, "REWE"),
        )
        .unwrap();
        let row = RawTransaction {
            date: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
            value_date: None,
            amount_cents: -2345,
            counterparty: Some("REWE Markt".into()),
            iban: None,
            purpose: None,
            creditor: None,
            mandate: None,
            order: false,
        };
        assert_eq!(duplicates(&conn, "giro", &[row]).unwrap(), vec![true]);
    }

    #[test]
    fn same_day_same_amount_needs_the_same_merchant() {
        let conn = open_in_memory();
        account(&conn, "giro");
        crate::transactions::save_transaction(
            &conn,
            crate::transactions::tests::input("giro", "2026-11-20", -2345, "Amazon EU"),
        )
        .unwrap();
        let mut m = csv_preview(&open_in_memory(), DKB.as_bytes().to_vec())
            .unwrap()
            .mapping;
        m.counterparty_col = Some(4);
        let draft = csv_draft(&conn, "giro".into(), DKB.as_bytes().to_vec(), m).unwrap();
        assert!(!draft.rows[0].duplicate);
    }

    #[test]
    fn guesses_sparkasse_layout() {
        let csv = "\"Auftragskonto\";\"Buchungstag\";\"Valutadatum\";\"Buchungstext\";\"Verwendungszweck\";\"Beguenstigter/Zahlungspflichtiger\";\"Kontonummer\";\"BLZ\";\"Betrag\";\"Waehrung\";\"Info\"\n\
\"DE89370400440532013000\";\"24.11.26\";\"24.11.26\";\"FOLGELASTSCHRIFT\";\"SVWZ+Einkauf 4711\";\"REWE Markt GmbH\";\"DE02120300000000202051\";\"BYLADEM1001\";\"-12,00\";\"EUR\";\"Umsatz gebucht\"\n";
        let m = csv_preview(&open_in_memory(), csv.as_bytes().to_vec())
            .unwrap()
            .mapping;
        assert_eq!(m.header_row, Some(0));
        assert_eq!(m.date_col, Some(1));
        assert_eq!(m.value_date_col, Some(2));
        assert_eq!(m.purpose_col, Some(4));
        assert_eq!(m.counterparty_col, Some(5));
        assert_eq!(m.iban_col, Some(6));
        assert_eq!(m.amount_col, Some(8));
    }

    const SPARKASSE_CAMT: &str = "\"Auftragskonto\";\"Buchungstag\";\"Valutadatum\";\"Buchungstext\";\"Verwendungszweck\";\"Glaeubiger ID\";\"Mandatsreferenz\";\"Kundenreferenz (End-to-End)\";\"Sammlerreferenz\";\"Lastschrift Ursprungsbetrag\";\"Auslagenersatz Ruecklastschrift\";\"Beguenstigter/Zahlungspflichtiger\";\"Kontonummer/IBAN\";\"BIC (SWIFT-Code)\";\"Betrag\";\"Waehrung\";\"Info\"\n\
\"DE89370400440532013000\";\"24.11.26\";\"24.11.26\";\"FOLGELASTSCHRIFT\";\"Rechnung 4711\";\"\";\"\";\"\";\"\";\"\";\"\";\"Mobilfunk GmbH\";\"DE02120300000000202051\";\"BYLADEM1001\";\"-12,00\";\"EUR\";\"Umsatz gebucht\"\n\
\"DE89370400440532013000\";\"25.11.26\";\"25.11.26\";\"KARTENZAHLUNG\";\"Einkauf\";\"\";\"\";\"\";\"\";\"\";\"\";\"Baeckerei\";\"\";\"\";\"-3,10\";\"EUR\";\"Umsatz vorgemerkt\"\n";

    #[test]
    fn sparkasse_camt_uses_the_real_amount_and_skips_pending() {
        let m = csv_preview(&open_in_memory(), SPARKASSE_CAMT.as_bytes().to_vec())
            .unwrap()
            .mapping;
        assert_eq!(m.amount_col, Some(14), "not Lastschrift Ursprungsbetrag");
        assert_eq!(m.counterparty_col, Some(11));
        assert_eq!(m.currency_col, Some(15));
        assert_eq!(m.status_col, Some(16));
        let rows = read_rows(SPARKASSE_CAMT, b';');
        let p = parse_with(&rows, &m, "EUR").unwrap();
        assert_eq!(p.rows.len(), 1);
        assert_eq!(p.rows[0].amount_cents, -1200);
        assert_eq!(p.skipped, 1, "the pending card payment comes booked later");
    }

    const PAYPAL: &str = "\"Datum\",\"Uhrzeit\",\"Zeitzone\",\"Beschreibung\",\"Währung\",\"Brutto\",\"Entgelt\",\"Netto\",\"Guthaben\",\"Transaktionscode\",\"Absender E-Mail-Adresse\",\"Name\",\"Name der Bank\",\"Bankkonto\",\"Versand- und Bearbeitungsgebühr\",\"Umsatzsteuer\",\"Rechnungsnummer\",\"Zugehöriger Transaktionscode\"\n\
\"01.03.2026\",\"10:00:00\",\"Europe/Berlin\",\"PayPal Express-Zahlung\",\"EUR\",\"-20,00\",\"0,00\",\"-20,00\",\"-20,00\",\"A1\",\"shop@example.com\",\"Beispiel Shop\",\"\",\"\",\"0,00\",\"0,00\",\"\",\"\"\n\
\"01.03.2026\",\"10:00:00\",\"Europe/Berlin\",\"Bankgutschrift auf PayPal-Konto\",\"EUR\",\"20,00\",\"0,00\",\"20,00\",\"0,00\",\"A2\",\"\",\"\",\"\",\"\",\"0,00\",\"0,00\",\"\",\"A1\"\n\
\"02.03.2026\",\"11:00:00\",\"Europe/Berlin\",\"Allgemeine Zahlung\",\"EUR\",\"50,00\",\"-1,50\",\"48,50\",\"48,50\",\"B1\",\"friend@example.com\",\"Erika Muster\",\"\",\"\",\"0,00\",\"0,00\",\"\",\"\"\n\
\"03.03.2026\",\"12:00:00\",\"Europe/Berlin\",\"Einbehaltung für offene Autorisierung\",\"EUR\",\"-9,20\",\"0,00\",\"-9,20\",\"39,30\",\"C1\",\"\",\"\",\"\",\"\",\"0,00\",\"0,00\",\"\",\"\"\n\
\"04.03.2026\",\"12:00:00\",\"Europe/Berlin\",\"Rückbuchung allgemeiner Einbehaltung\",\"EUR\",\"9,20\",\"0,00\",\"9,20\",\"48,50\",\"C2\",\"\",\"\",\"\",\"\",\"0,00\",\"0,00\",\"\",\"C1\"\n\
\"05.03.2026\",\"09:00:00\",\"Europe/Berlin\",\"PayPal Express-Zahlung\",\"USD\",\"-10,00\",\"0,00\",\"-10,00\",\"-10,00\",\"D1\",\"us@example.com\",\"US Store Inc.\",\"\",\"\",\"0,00\",\"0,00\",\"\",\"\"\n\
\"05.03.2026\",\"09:00:00\",\"Europe/Berlin\",\"Allgemeine Währungsumrechnung\",\"EUR\",\"-9,30\",\"0,00\",\"-9,30\",\"39,20\",\"D2\",\"\",\"\",\"\",\"\",\"0,00\",\"0,00\",\"\",\"D1\"\n\
\"05.03.2026\",\"09:00:00\",\"Europe/Berlin\",\"Allgemeine Währungsumrechnung\",\"USD\",\"10,00\",\"0,00\",\"10,00\",\"0,00\",\"D3\",\"\",\"\",\"\",\"\",\"0,00\",\"0,00\",\"\",\"D1\"\n";

    #[test]
    fn paypal_books_net_amounts_in_the_account_currency() {
        let conn = open_in_memory();
        account(&conn, "paypal");
        let m = csv_preview(&conn, PAYPAL.as_bytes().to_vec())
            .unwrap()
            .mapping;
        assert_eq!(m.amount_col, Some(7), "Netto, after fees");
        assert_eq!((m.currency_col, m.balance_col), (Some(4), Some(8)));
        assert_eq!((m.code_col, m.related_col), (Some(9), Some(17)));
        assert_eq!(m.counterparty_col, Some(11));
        assert_eq!(m.credit_col, None, "Guthaben is the balance, not a credit");

        let draft = csv_draft(
            &conn,
            "paypal".into(),
            PAYPAL.as_bytes().to_vec(),
            m.clone(),
        )
        .unwrap();
        assert_eq!(draft.other_currency, 2);
        assert_eq!(draft.skipped, 2, "a hold and its release");
        let check = draft.balance.clone().unwrap();
        assert_eq!((check.file_cents, check.midas_cents), (3920, 3920));

        let result =
            csv_import(&conn, "paypal".into(), None, PAYPAL.as_bytes().to_vec(), m).unwrap();
        assert_eq!(result.imported, 4);
        assert_eq!(result.balance, draft.balance);
        let page = list_transactions(&conn, TransactionFilter::default()).unwrap();
        let mut names: Vec<(i64, &str)> = page
            .items
            .iter()
            .map(|t| (t.amount_cents, t.counterparty.as_deref().unwrap_or("")))
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                (-2000, "Beispiel Shop"),
                (-930, "US Store Inc."),
                (2000, ""),
                (4850, "Erika Muster")
            ]
        );
        assert!(
            page.items.iter().all(|t| t.refund_peer_id.is_none()),
            "a bank top-up is not a refund of the purchase it paid for"
        );
    }

    #[test]
    fn a_wrong_opening_balance_shows_up_in_the_check() {
        let conn = open_in_memory();
        account(&conn, "paypal");
        conn.execute(
            "UPDATE accounts SET opening_balance_cents = 15060 WHERE id = 'paypal'",
            [],
        )
        .unwrap();
        let m = csv_preview(&conn, PAYPAL.as_bytes().to_vec())
            .unwrap()
            .mapping;
        let result =
            csv_import(&conn, "paypal".into(), None, PAYPAL.as_bytes().to_vec(), m).unwrap();
        let check = result.balance.unwrap();
        assert_eq!(check.date, "2026-03-05");
        assert_eq!(check.midas_cents - check.file_cents, 15060);
    }

    #[test]
    fn every_import_is_backed_up_and_only_the_last_five_are_kept() {
        let dir = std::env::temp_dir().join(format!("midas-backup-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("midas.db")).unwrap();
        account(&conn, "giro");
        let m = csv_preview(&conn, DKB.as_bytes().to_vec()).unwrap().mapping;
        for _ in 0..7 {
            csv_import(
                &conn,
                "giro".into(),
                None,
                DKB.as_bytes().to_vec(),
                m.clone(),
            )
            .unwrap();
        }
        std::fs::write(dir.join("backups").join("mine.db"), b"keep").unwrap();
        csv_import(&conn, "giro".into(), None, DKB.as_bytes().to_vec(), m).unwrap();
        let names: Vec<String> = std::fs::read_dir(dir.join("backups"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            names
                .iter()
                .filter(|n| n.starts_with("midas-before-import-"))
                .count(),
            5
        );
        assert!(
            names.contains(&"mine.db".to_string()),
            "own backups are left alone"
        );
        drop(conn);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mandate_reference_is_not_a_purpose() {
        let rows = vec![
            vec!["Date".into(), "Amount".into(), "Mandate reference".into()],
            vec!["01.02.2026".into(), "-10,00".into(), "MANDAT4711".into()],
        ];
        let (_, m) = guess_mapping(&rows);
        assert_eq!(m.purpose_col, None);
        assert_eq!(m.mandate_col, Some(2));
    }

    #[test]
    fn debit_and_credit_columns() {
        let rows = vec![
            vec!["Datum".into(), "Soll".into(), "Haben".into(), "Name".into()],
            vec!["01.02.2026".into(), "10,00".into(), "".into(), "A".into()],
            vec!["02.02.2026".into(), "".into(), "5,00".into(), "B".into()],
        ];
        let (_, m) = guess_mapping(&rows);
        let p = parse_with(&rows, &m, "EUR").unwrap();
        assert_eq!(p.skipped, 0);
        assert_eq!(
            p.rows.iter().map(|r| r.amount_cents).collect::<Vec<_>>(),
            vec![-1000, 500]
        );
    }
    #[test]
    fn import_log_keeps_each_run_and_rolls_back_only_its_bookings() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let m = csv_preview(&open_in_memory(), DKB.as_bytes().to_vec())
            .unwrap()
            .mapping;
        csv_import(
            &conn,
            "giro".into(),
            Some("dkb.csv".into()),
            DKB.as_bytes().to_vec(),
            m.clone(),
        )
        .unwrap();
        crate::transactions::save_transaction(
            &conn,
            crate::transactions::tests::input("giro", "2026-11-21", -100, "Manual"),
        )
        .unwrap();
        csv_import(&conn, "giro".into(), None, DKB.as_bytes().to_vec(), m).unwrap();

        let log = list_imports(&conn).unwrap();
        assert_eq!(log.len(), 2);
        let first_page = list_imports_page(&conn, 1, 0).unwrap();
        assert_eq!(first_page.total_count, 2);
        assert_eq!(first_page.items.len(), 1);
        let second_page = list_imports_page(&conn, 1, 1).unwrap();
        assert_eq!(second_page.items.len(), 1);
        assert_ne!(first_page.items[0].id, second_page.items[0].id);
        let named = log
            .iter()
            .find(|e| e.file_name.as_deref() == Some("dkb.csv"))
            .unwrap();
        assert_eq!(named.account_name, "giro");
        assert_eq!(named.imported, 3);
        assert_eq!(named.duplicates, 0);
        let repeated = log.iter().find(|e| e.file_name.is_none()).unwrap();
        assert_eq!(repeated.imported, 0);
        assert_eq!(repeated.duplicates, 3);

        assert_eq!(rollback_import(&conn, named.id.clone()).unwrap(), 3);
        assert_eq!(list_imports(&conn).unwrap().len(), 1);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1, "the manual booking stays");
        assert!(rollback_import(&conn, "missing".into()).is_err());
    }

    #[test]
    fn clearing_import_log_keeps_imported_bookings() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mapping = csv_preview(&conn, DKB.as_bytes().to_vec()).unwrap().mapping;
        csv_import(
            &conn,
            "giro".into(),
            Some("dkb.csv".into()),
            DKB.as_bytes().to_vec(),
            mapping,
        )
        .unwrap();

        clear_import_log(&conn).unwrap();

        assert!(list_imports(&conn).unwrap().is_empty());
        let (transactions, detached): (i64, i64) = conn
            .query_row(
                "SELECT COUNT(*), SUM(import_id IS NULL) FROM transactions",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(transactions, 3);
        assert_eq!(detached, 3);
    }
}

#[cfg(test)]
mod regression {
    use super::*;
    use crate::db::open_in_memory;
    use crate::transactions::tests::account;

    #[test]
    fn every_column_role_has_words() {
        for role in [
            "date",
            "value_date",
            "amount",
            "not_amount",
            "debit",
            "credit",
            "iban",
            "counterparty",
            "recipient",
            "sender",
            "purpose",
            "currency",
            "balance",
            "pending",
            "hold",
            "status",
            "status_exact",
            "code_exact",
            "related",
            "creditor",
            "mandate",
        ] {
            assert!(
                !words(role).is_empty(),
                "data/columns.csv has no words for {role}"
            );
        }
        assert_eq!(
            words("amount").first(),
            Some(&"netto"),
            "the order of the file is the priority"
        );
    }

    #[test]
    fn absurd_amounts_and_huge_files_are_rejected() {
        let rows = vec![
            vec!["Datum".into(), "Betrag".into(), "Name".into()],
            vec![
                "01.02.2026".into(),
                "-90000000000000000,00".into(),
                "X".into(),
            ],
        ];
        let (_, m) = guess_mapping(&rows);
        let p = parse_with(&rows, &m, "EUR").unwrap();
        assert!(p.rows.is_empty());
        assert_eq!(p.skipped, 1);
        assert!(csv_preview(&open_in_memory(), vec![b'a'; MAX_BYTES + 1]).is_err());
    }

    fn synced_row(date: &str, cents: i64, text: &str) -> RawTransaction {
        RawTransaction {
            date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
            value_date: None,
            amount_cents: cents,
            counterparty: Some(text.into()),
            iban: None,
            purpose: None,
            creditor: None,
            mandate: None,
            order: false,
        }
    }

    fn raw(date: &str, cents: i64, counterparty: Option<&str>, purpose: &str) -> RawTransaction {
        RawTransaction {
            date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
            value_date: None,
            amount_cents: cents,
            counterparty: counterparty.map(str::to_string),
            iban: None,
            purpose: Some(purpose.into()),
            creditor: None,
            mandate: None,
            order: false,
        }
    }

    #[test]
    fn a_booking_from_another_source_matches_by_iban_or_name_in_the_text() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut deposit =
            crate::transactions::tests::input("giro", "2026-03-01", 10000, "Einzahlung");
        deposit.counterparty_iban = Some("DE89370400440532013000".into());
        crate::transactions::save_transaction(&conn, deposit).unwrap();
        crate::transactions::save_transaction(
            &conn,
            crate::transactions::tests::input("giro", "2026-03-02", -2500, "Hetzner"),
        )
        .unwrap();
        let mut plan = crate::transactions::tests::input("giro", "2026-03-03", -5100, "MSCI World");
        plan.category_id = Some("savings".into());
        crate::transactions::save_transaction(&conn, plan).unwrap();
        let order = RawTransaction {
            order: true,
            ..raw("2026-03-03", -5100, Some("Core MSCI EM"), "Savings plan")
        };
        let rows = [
            raw(
                "2026-03-01",
                10000,
                None,
                "Top up with DE89 3704 0044 0532 0130 00",
            ),
            raw("2026-03-02", -2500, None, "Hetzner Online GmbH"),
            order.clone(),
            RawTransaction {
                order: false,
                ..order
            },
        ];
        assert_eq!(
            duplicates(&conn, "giro", &rows).unwrap(),
            vec![true, true, true, false]
        );
    }

    fn parsed(rows: Vec<RawTransaction>) -> Parsed {
        Parsed {
            rows,
            ..Default::default()
        }
    }

    #[test]
    fn synced_bookings_match_other_sources_by_amount_and_date() {
        let conn = open_in_memory();
        crate::transactions::tests::account(&conn, "giro");
        ingest(
            &conn,
            "giro",
            "csv",
            None,
            parsed(vec![synced_row("2026-11-13", 200000, "Export")]),
        )
        .unwrap();
        let done = ingest_synced(
            &conn,
            "giro",
            "remote",
            parsed(vec![
                synced_row("2026-11-14", 200000, "Einzahlung"),
                synced_row("2026-11-13", 200000, "Einzahlung"),
            ]),
        )
        .unwrap();
        assert_eq!((done.imported, done.duplicates), (1, 1));
        let dates: Vec<String> = conn
            .prepare("SELECT date FROM transactions ORDER BY date")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(dates, vec!["2026-11-13", "2026-11-14"]);
        let again = ingest_synced(
            &conn,
            "giro",
            "remote",
            parsed(vec![synced_row("2026-11-14", 200000, "Einzahlung")]),
        )
        .unwrap();
        assert_eq!(again.imported, 0);
        let logged: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM imports WHERE source = 'remote'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(logged, 1);
    }

    #[test]
    fn synced_bookings_without_an_amount_are_left_out() {
        let conn = open_in_memory();
        crate::transactions::tests::account(&conn, "giro");
        let done = ingest_synced(
            &conn,
            "giro",
            "remote",
            parsed(vec![
                synced_row("2026-11-30", 0, "Entgeltabrechnung"),
                synced_row("2026-11-30", -500, "Kiosk"),
            ]),
        )
        .unwrap();
        assert_eq!((done.imported, done.skipped), (1, 1));
        let zero: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM transactions WHERE amount_cents = 0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(zero, 0);
    }
}
