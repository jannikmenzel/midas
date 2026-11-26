use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::util::{iso, new_id, now_ts};

#[derive(Debug, Clone, PartialEq)]
pub struct RawTransaction {
    pub date: NaiveDate,
    pub value_date: Option<NaiveDate>,
    pub amount_cents: i64,
    pub counterparty: Option<String>,
    pub iban: Option<String>,
    pub purpose: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ImportResult {
    pub imported: usize,
    pub duplicates: usize,
    pub skipped: usize,
    pub contracts: usize,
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
    rows: Vec<RawTransaction>,
    skipped: usize,
) -> AppResult<ImportResult> {
    let currency: String = conn
        .query_row(
            "SELECT currency FROM accounts WHERE id = ?1",
            params![account_id],
            |r| r.get(0),
        )
        .map_err(|_| msg(tr!("Account not found", "Konto nicht gefunden")))?;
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
    tx.execute(
        "UPDATE imports SET imported = ?2, duplicates = ?3 WHERE id = ?1",
        params![import_id, inserted.len(), duplicates],
    )?;
    tx.commit()?;
    Ok(ImportResult {
        imported: inserted.len(),
        duplicates,
        skipped,
        contracts: crate::detect::adopt(conn)?,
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
const AMOUNT: &[&str] = &["betrag", "amount", "umsatz", "wert"];
const NOT_AMOUNT: &[&str] = &[
    "typ", "art", "status", "währung", "waehrung", "currency", "stellung",
];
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
            let slot = if has(&cell, VALUE_DATE) {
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
        let cells: Vec<String> = rows[h].iter().map(|c| c.to_lowercase()).collect();
        m.amount_col = AMOUNT.iter().find_map(|word| {
            cells
                .iter()
                .position(|c| c.contains(word) && !has(c, NOT_AMOUNT))
        });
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

pub fn parse_with(rows: &[Vec<String>], m: &CsvMapping) -> AppResult<(Vec<RawTransaction>, usize)> {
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
    let mut out = Vec::new();
    let mut skipped = 0;
    for r in rows.iter().skip(start) {
        let Some(date) = cell(r, Some(date_col)).and_then(|d| parse_date_any(&d)) else {
            skipped += 1;
            continue;
        };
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
            skipped += 1;
            continue;
        };
        out.push(RawTransaction {
            date,
            value_date: cell(r, m.value_date_col).and_then(|d| parse_date_any(&d)),
            amount_cents: amount,
            counterparty: cell(r, m.counterparty_col),
            iban: cell(r, m.iban_col).map(|i| crate::accounts::normalize_iban(&i)),
            purpose: cell(r, m.purpose_col)
                .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")),
        });
    }
    Ok((out, skipped))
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
    let (parsed, skipped) = parse_with(&rows_of(&bytes, &mapping.delimiter)?, &mapping)?;
    ingest(conn, &account_id, "csv", file_name, parsed, skipped)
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
}

pub fn csv_draft(
    conn: &Connection,
    account_id: String,
    bytes: Vec<u8>,
    mapping: CsvMapping,
) -> AppResult<ImportDraft> {
    let (parsed, skipped) = parse_with(&rows_of(&bytes, &mapping.delimiter)?, &mapping)?;
    let known = duplicates(conn, &account_id, &parsed)?;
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
    Ok(ImportDraft { rows, skipped })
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
                contracts: 0
            }
        );
        let again = csv_import(&conn, "giro".into(), None, DKB.as_bytes().to_vec(), m).unwrap();
        assert_eq!(
            again,
            ImportResult {
                imported: 0,
                duplicates: 3,
                skipped: 1,
                contracts: 0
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

    #[test]
    fn debit_and_credit_columns() {
        let rows = vec![
            vec!["Datum".into(), "Soll".into(), "Haben".into(), "Name".into()],
            vec!["01.02.2026".into(), "10,00".into(), "".into(), "A".into()],
            vec!["02.02.2026".into(), "".into(), "5,00".into(), "B".into()],
        ];
        let (_, m) = guess_mapping(&rows);
        let (parsed, skipped) = parse_with(&rows, &m).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(
            parsed.iter().map(|r| r.amount_cents).collect::<Vec<_>>(),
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
        let (parsed, skipped) = parse_with(&rows, &m).unwrap();
        assert!(parsed.is_empty());
        assert_eq!(skipped, 1);
        assert!(csv_preview(&open_in_memory(), vec![b'a'; MAX_BYTES + 1]).is_err());
    }
}
