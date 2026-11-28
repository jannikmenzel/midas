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
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub rows: Vec<RawTransaction>,
    pub skipped: usize,
    pub other_currency: usize,
    pub balance: Option<(NaiveDate, i64)>,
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

const TOLERANCE_DAYS: i64 = 3;

fn duplicates(
    conn: &Connection,
    account_id: &str,
    rows: &[RawTransaction],
) -> AppResult<Vec<bool>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM transactions WHERE account_id = ?1 AND amount_cents = ?2 AND date BETWEEN ?3 AND ?4
         ORDER BY abs(julianday(date) - julianday(?5)), id",
    )?;
    let mut claimed = HashSet::new();
    let mut found = vec![false; rows.len()];
    for days in [0, TOLERANCE_DAYS] {
        for (i, row) in rows.iter().enumerate() {
            if found[i] {
                continue;
            }
            let span = Duration::days(days);
            let ids = stmt.query_map(
                params![
                    account_id,
                    row.amount_cents,
                    iso(row.date - span),
                    iso(row.date + span),
                    iso(row.date)
                ],
                |r| r.get::<_, String>(0),
            )?;
            for id in ids {
                if claimed.insert(id?) {
                    found[i] = true;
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
    } = parsed;
    let tx = conn.unchecked_transaction()?;
    let import_id = new_id();
    let now = now_ts();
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
                 source, external_id, import_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)
             ON CONFLICT DO NOTHING",
            params![id, account_id, iso(row.date), row.value_date.map(iso), row.amount_cents, currency, row.counterparty, row.iban, row.purpose, source, external, import_id, now],
        )?;
        if changed == 0 {
            duplicates += 1;
        } else {
            inserted.push(id);
        }
    }
    crate::rules::apply_to(&tx, &inserted)?;
    let transfers = crate::transfers::link_new(&tx, &inserted)?;
    tx.execute(
        "UPDATE imports SET imported = ?2, duplicates = ?3 WHERE id = ?1",
        params![import_id, inserted.len(), duplicates],
    )?;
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
    })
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
    pub iban_col: Option<usize>,
    pub purpose_col: Option<usize>,
    pub currency_col: Option<usize>,
    pub balance_col: Option<usize>,
    pub status_col: Option<usize>,
    pub code_col: Option<usize>,
    pub related_col: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct CsvPreview {
    pub rows: Vec<Vec<String>>,
    pub mapping: CsvMapping,
}

pub(crate) fn has(cell: &str, words: &[&str]) -> bool {
    words.iter().any(|w| cell.contains(w))
}

const VALUE_DATE: &[&str] = &["valuta", "wertstellung", "value date"];
const DATE: &[&str] = &["buchungstag", "buchungsdatum", "datum", "date", "buchung"];
const AMOUNT: &[&str] = &["netto", "betrag", "amount", "umsatz", "brutto", "wert"];
const NOT_AMOUNT: &[&str] = &[
    "typ",
    "art",
    "status",
    "währung",
    "waehrung",
    "currency",
    "stellung",
    "ursprung",
    "auslagen",
    "saldo",
    "kontostand",
    "guthaben",
    "balance",
    "entgelt",
    "gebühr",
    "gebuehr",
    "steuer",
    "fee",
];
const CURRENCY: &[&str] = &["währung", "waehrung", "currency"];
const BALANCE: &[&str] = &["guthaben", "saldo", "kontostand", "balance"];
const PENDING: &[&str] = &["vorgemerkt", "pending", "ausstehend"];
const HOLDS: &[&str] = &[
    "einbehaltung fuer offene autorisierung",
    "rueckbuchung allgemeiner einbehaltung",
    "account hold for open authorization",
    "reversal of general account hold",
];

fn amount_column(cells: &[String]) -> Option<usize> {
    cells
        .iter()
        .enumerate()
        .filter(|(_, c)| !has(c, NOT_AMOUNT))
        .filter_map(|(i, c)| {
            let rank = AMOUNT.iter().position(|w| c.contains(w))?;
            Some((!c.trim().starts_with(AMOUNT[rank]), rank, i))
        })
        .min()
        .map(|(_, _, i)| i)
}
const DEBIT: &[&str] = &["soll", "ausgang", "debit", "lastschrift"];
const CREDIT: &[&str] = &["haben", "eingang", "credit", "gutschrift"];
const IBAN: &[&str] = &["iban", "kontonummer", "account number"];
const COUNTERPARTY: &[&str] = &[
    "empfänger",
    "empfaenger",
    "auftraggeber",
    "begünstigt",
    "beguenstigt",
    "zahlungspflichtig",
    "gegenpartei",
    "payee",
    "counterparty",
    "name",
];
const PURPOSE: &[&str] = &[
    "verwendungszweck",
    "purpose",
    "reference",
    "description",
    "beschreibung",
];

fn guess_mapping(rows: &[Vec<String>]) -> (Option<usize>, CsvMapping) {
    let header = rows.iter().take(30).position(|r| {
        let cells: Vec<String> = r.iter().map(|c| c.to_lowercase()).collect();
        cells.len() >= 3
            && cells.iter().any(|c| has(c, DATE))
            && cells.iter().any(|c| has(c, AMOUNT) || has(c, DEBIT))
    });
    let mut m = CsvMapping {
        header_row: header,
        ..Default::default()
    };
    if let Some(h) = header {
        for (i, cell) in rows[h].iter().map(|c| c.to_lowercase()).enumerate() {
            let slot = if has(&cell, BALANCE) || has(&cell, CURRENCY) {
                continue;
            } else if has(&cell, VALUE_DATE) {
                &mut m.value_date_col
            } else if has(&cell, IBAN) {
                &mut m.iban_col
            } else if has(&cell, PURPOSE) {
                &mut m.purpose_col
            } else if has(&cell, DATE) {
                &mut m.date_col
            } else if has(&cell, DEBIT) {
                &mut m.debit_col
            } else if has(&cell, CREDIT) {
                &mut m.credit_col
            } else if has(&cell, AMOUNT) {
                continue;
            } else if has(&cell, COUNTERPARTY) {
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
        m.currency_col = find(CURRENCY);
        m.balance_col = find(BALANCE);
        m.status_col = find(&["status"]).or_else(|| exact(&["info"]));
        m.code_col = exact(&["transaktionscode", "transaction id"]);
        m.related_col = find(&["zugehöriger transaktionscode", "reference txn id"]);
    }
    if m.amount_col.is_some() {
        m.debit_col = None;
        m.credit_col = None;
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

pub fn csv_preview(_conn: &Connection, bytes: Vec<u8>) -> AppResult<CsvPreview> {
    check_size(&bytes)?;
    let text = decode(&bytes);
    let delim = delimiter(&text);
    let rows = read_rows(&text, delim);
    if rows.is_empty() {
        return Err(msg(tr!("The file is empty", "Die Datei ist leer")));
    }
    let (_, mut mapping) = guess_mapping(&rows);
    mapping.delimiter = (delim as char).to_string();
    Ok(CsvPreview {
        rows: rows.into_iter().take(60).collect(),
        mapping,
    })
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
    let names: HashMap<String, String> = body
        .iter()
        .filter_map(|r| Some((cell(r, m.code_col)?, cell(r, m.counterparty_col)?)))
        .collect();
    let mut out = Parsed::default();
    let mut balances = Vec::new();
    let mut held = 0;
    for r in body {
        let Some(date) = cell(r, Some(date_col)).and_then(|d| parse_date_any(&d)) else {
            out.skipped += 1;
            continue;
        };
        if cell(r, m.currency_col).is_some_and(|c| !c.eq_ignore_ascii_case(currency)) {
            out.other_currency += 1;
            continue;
        }
        if cell(r, m.status_col).is_some_and(|s| has(&s.to_lowercase(), PENDING)) {
            out.skipped += 1;
            continue;
        }
        if let Some(balance) = cell(r, m.balance_col).and_then(|b| parse_fixed(&b, 2)) {
            balances.push((date, balance));
        }
        let amount = match m.amount_col {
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
        let Some(amount) = amount.filter(|a| *a != 0 && a.abs() <= MAX_CENTS) else {
            out.skipped += 1;
            continue;
        };
        let purpose =
            cell(r, m.purpose_col).map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "));
        if purpose
            .as_deref()
            .is_some_and(|p| HOLDS.iter().any(|h| fold(p).contains(h)))
        {
            held += amount;
            out.skipped += 1;
            continue;
        }
        out.rows.push(RawTransaction {
            date,
            value_date: cell(r, m.value_date_col).and_then(|d| parse_date_any(&d)),
            amount_cents: amount,
            counterparty: cell(r, m.counterparty_col)
                .or_else(|| cell(r, m.related_col).and_then(|c| names.get(&c).cloned())),
            iban: cell(r, m.iban_col).map(|i| crate::accounts::normalize_iban(&i)),
            purpose,
        });
    }
    out.balance = latest(&balances).map(|(date, cents)| (date, cents - held));
    Ok(out)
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
    let parsed = parse_with(&rows_of(&bytes, &mapping.delimiter)?, &mapping, &currency)?;
    ingest(conn, &account_id, "csv", file_name, parsed)
}

#[derive(Debug, Serialize)]
pub struct DraftRow {
    pub date: String,
    pub amount_cents: i64,
    pub counterparty: Option<String>,
    pub purpose: Option<String>,
    pub category_id: Option<String>,
    pub duplicate: bool,
}

#[derive(Debug, Serialize)]
pub struct ImportDraft {
    pub rows: Vec<DraftRow>,
    pub skipped: usize,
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
    } = parse_with(&rows_of(&bytes, &mapping.delimiter)?, &mapping, &currency)?;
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
            amount: r.amount_cents,
            counterparty: r.counterparty.as_deref(),
            purpose: r.purpose.as_deref(),
            iban: r.iban.as_deref(),
        })
        .collect();
    let categories = crate::rules::categories_for(conn, &account_id, &drafts)?;
    let rows = parsed
        .into_iter()
        .zip(known)
        .zip(categories)
        .map(|((r, duplicate), category_id)| DraftRow {
            date: iso(r.date),
            amount_cents: r.amount_cents,
            counterparty: r.counterparty,
            purpose: r.purpose,
            category_id,
            duplicate,
        })
        .collect();
    Ok(ImportDraft {
        rows,
        skipped,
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
        assert_eq!(m.counterparty_col, Some(3));
        assert_eq!(m.purpose_col, Some(5));
        assert_eq!(m.iban_col, Some(7));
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
        assert_eq!(
            first,
            ImportResult {
                imported: 3,
                duplicates: 0,
                skipped: 1,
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
        assert_eq!(draft.rows[0].category_id.as_deref(), Some("groceries"));
        let result = csv_import(&conn, "giro".into(), None, DKB.as_bytes().to_vec(), m).unwrap();
        assert_eq!((result.imported, result.duplicates), (1, 2));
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
                (2000, "Beispiel Shop"),
                (4850, "Erika Muster")
            ]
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
}

#[cfg(test)]
mod regression {
    use super::*;
    use crate::db::open_in_memory;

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
}
