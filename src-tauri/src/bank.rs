use chrono::{Duration, NaiveDate};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::import::{ingest_synced, ImportResult, Parsed, RawTransaction};
use crate::util::{clean, new_id, now_ts};

pub const OVERLAP_DAYS: i64 = 14;
const RECENT_DAYS: i64 = 89;
const ALL_DAYS: i64 = 3650;
const UNKNOWN_STORAGE_DAYS: i64 = 730;

#[derive(Debug, Clone, PartialEq)]
pub struct Booking {
    pub date: NaiveDate,
    pub value_date: Option<NaiveDate>,
    pub amount_cents: i64,
    pub currency: String,
    pub counterparty: Option<String>,
    pub iban: Option<String>,
    pub purpose: Option<String>,
    pub creditor: Option<String>,
    pub mandate: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LinkedAccount {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BankConnection {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub blz: Option<String>,
    pub user_id: Option<String>,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
    pub accounts: Vec<LinkedAccount>,
}

#[derive(Debug, Deserialize)]
pub struct ConnectionInput {
    pub id: Option<String>,
    pub name: String,
    pub blz: String,
    pub user_id: String,
}

pub fn pin_key(id: &str) -> String {
    format!("fints-pin-{id}")
}

pub fn normalize_iban(iban: &str) -> String {
    iban.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

fn linked(conn: &Connection, id: &str) -> AppResult<Vec<LinkedAccount>> {
    let mut stmt =
        conn.prepare("SELECT id, name FROM accounts WHERE connection_id = ?1 ORDER BY name")?;
    let rows = stmt
        .query_map(params![id], |r| {
            Ok(LinkedAccount {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

pub fn list_connections(conn: &Connection) -> AppResult<Vec<BankConnection>> {
    let mut stmt = conn.prepare(
        "SELECT id, kind, name, blz, user_id, last_sync_at, last_error FROM bank_connections
         WHERE kind = 'fints' ORDER BY name",
    )?;
    let rows: Vec<BankConnection> = stmt
        .query_map([], |r| {
            Ok(BankConnection {
                id: r.get(0)?,
                kind: r.get(1)?,
                name: r.get(2)?,
                blz: r.get(3)?,
                user_id: r.get(4)?,
                last_sync_at: r.get(5)?,
                last_error: r.get(6)?,
                accounts: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|mut c| {
            c.accounts = linked(conn, &c.id)?;
            Ok(c)
        })
        .collect()
}

pub fn get_connection(conn: &Connection, id: &str) -> AppResult<BankConnection> {
    list_connections(conn)?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| {
            msg(tr!(
                "Bank connection not found",
                "Bankverbindung nicht gefunden"
            ))
        })
}

pub fn save_connection(conn: &Connection, input: ConnectionInput) -> AppResult<BankConnection> {
    let blz: String = input.blz.chars().filter(|c| !c.is_whitespace()).collect();
    if blz.len() != 8 || !blz.chars().all(|c| c.is_ascii_digit()) {
        return Err(msg(tr!(
            "The bank code has 8 digits",
            "Die Bankleitzahl hat 8 Ziffern"
        )));
    }
    let user = clean(Some(input.user_id))
        .ok_or_else(|| msg(tr!("The login name is missing", "Der Anmeldename fehlt")))?;
    let name = clean(Some(input.name)).unwrap_or_else(|| blz.clone());
    let id = match input.id {
        Some(id) => {
            conn.execute(
                "UPDATE bank_connections SET name = ?2, blz = ?3, user_id = ?4 WHERE id = ?1",
                params![id, name, blz, user],
            )?;
            id
        }
        None => {
            let id = new_id();
            conn.execute(
                "INSERT INTO bank_connections (id, kind, name, blz, user_id, created_at) VALUES (?1, 'fints', ?2, ?3, ?4, ?5)",
                params![id, name, blz, user, now_ts()],
            )?;
            id
        }
    };
    get_connection(conn, &id)
}

pub fn delete_connection(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE accounts SET connection_id = NULL WHERE connection_id = ?1",
        params![id],
    )?;
    conn.execute("DELETE FROM bank_connections WHERE id = ?1", params![id])?;
    crate::secrets::remove(&pin_key(id))
}

#[derive(Debug, PartialEq)]
pub enum Link {
    Linked(String),
    Elsewhere,
    Missing,
}

pub fn link_by_iban(conn: &Connection, connection_id: &str, iban: &str) -> AppResult<Link> {
    let wanted = normalize_iban(iban);
    let mut stmt = conn.prepare(
        "SELECT id, iban, connection_id FROM accounts WHERE iban IS NOT NULL AND archived = 0",
    )?;
    let found = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?
        .filter_map(Result::ok)
        .find(|(_, iban, _)| normalize_iban(iban) == wanted);
    let Some((id, _, current)) = found else {
        return Ok(Link::Missing);
    };
    if current.is_some_and(|c| c != connection_id) {
        return Ok(Link::Elsewhere);
    }
    conn.execute(
        "UPDATE accounts SET connection_id = ?2 WHERE id = ?1",
        params![id, connection_id],
    )?;
    Ok(Link::Linked(id))
}

pub fn since(conn: &Connection, account_id: &str, today: NaiveDate) -> AppResult<NaiveDate> {
    let fetched: bool = conn.query_row(
        "SELECT fints_fetched_at IS NOT NULL FROM accounts WHERE id = ?1",
        params![account_id],
        |r| r.get(0),
    )?;
    Ok(today - Duration::days(if fetched { RECENT_DAYS } else { ALL_DAYS }))
}

pub fn within_storage(from: NaiveDate, today: NaiveDate, days_stored: Option<u32>) -> NaiveDate {
    match days_stored {
        Some(_) => from,
        None => from.max(today - Duration::days(UNKNOWN_STORAGE_DAYS)),
    }
}

pub fn store(
    conn: &Connection,
    account_id: &str,
    bookings: Vec<Booking>,
    balance: Option<(NaiveDate, i64)>,
) -> AppResult<ImportResult> {
    let currency: String = conn.query_row(
        "SELECT currency FROM accounts WHERE id = ?1",
        params![account_id],
        |r| r.get(0),
    )?;
    let (rows, other): (Vec<Booking>, Vec<Booking>) =
        bookings.into_iter().partition(|b| b.currency == currency);
    let parsed = Parsed {
        rows: rows
            .into_iter()
            .map(|b| RawTransaction {
                date: b.date,
                value_date: b.value_date,
                amount_cents: b.amount_cents,
                counterparty: clean(b.counterparty),
                iban: clean(b.iban),
                purpose: clean(b.purpose),
                creditor: clean(b.creditor),
                mandate: clean(b.mandate),
                order: false,
            })
            .collect(),
        skipped: 0,
        other_currency: other.len(),
        balance,
        ..Default::default()
    };
    let result = ingest_synced(conn, account_id, "fints", parsed)?;
    conn.execute(
        "UPDATE accounts SET fints_fetched_at = ?2 WHERE id = ?1",
        params![account_id, now_ts()],
    )?;
    Ok(result)
}

pub fn finish(conn: &Connection, id: &str, error: Option<&str>) -> AppResult<()> {
    match error {
        None => conn.execute(
            "UPDATE bank_connections SET last_sync_at = ?2, last_error = NULL WHERE id = ?1",
            params![id, now_ts()],
        )?,
        Some(e) => conn.execute(
            "UPDATE bank_connections SET last_error = ?2 WHERE id = ?1",
            params![id, e],
        )?,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::transactions::tests::account;

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn booking(date: &str, cents: i64, who: &str) -> Booking {
        Booking {
            date: day(date),
            value_date: None,
            amount_cents: cents,
            currency: "EUR".into(),
            counterparty: Some(who.into()),
            iban: None,
            purpose: Some(format!("Einkauf {date}")),
            creditor: None,
            mandate: None,
        }
    }

    fn connection(conn: &Connection) -> BankConnection {
        save_connection(
            conn,
            ConnectionInput {
                id: None,
                name: "Beispielbank".into(),
                blz: "1234 5678".into(),
                user_id: "kunde".into(),
            },
        )
        .unwrap()
    }

    #[test]
    fn connections_need_a_bank_code_and_a_login() {
        let conn = open_in_memory();
        let bad = ConnectionInput {
            id: None,
            name: String::new(),
            blz: "123".into(),
            user_id: "kunde".into(),
        };
        assert!(save_connection(&conn, bad).is_err());
        let saved = connection(&conn);
        assert_eq!(saved.blz.as_deref(), Some("12345678"));
        assert_eq!(saved.kind, "fints");
        crate::secrets::write(&pin_key(&saved.id), "12345").unwrap();
        delete_connection(&conn, &saved.id).unwrap();
        assert!(list_connections(&conn).unwrap().is_empty());
        assert_eq!(crate::secrets::read(&pin_key(&saved.id)).unwrap(), None);
    }

    #[test]
    fn accounts_are_linked_by_iban() {
        let conn = open_in_memory();
        account(&conn, "giro");
        conn.execute(
            "UPDATE accounts SET iban = 'DE02 1203 0000 0000 2020 51' WHERE id = 'giro'",
            [],
        )
        .unwrap();
        let c = connection(&conn);
        assert_eq!(
            link_by_iban(&conn, &c.id, "de02120300000000202051").unwrap(),
            Link::Linked("giro".into())
        );
        assert_eq!(
            link_by_iban(&conn, &c.id, "DE99000000000000000000").unwrap(),
            Link::Missing
        );
        assert_eq!(get_connection(&conn, &c.id).unwrap().accounts[0].id, "giro");
    }

    #[test]
    fn a_second_login_does_not_take_over_a_linked_account() {
        let conn = open_in_memory();
        account(&conn, "giro");
        conn.execute(
            "UPDATE accounts SET iban = 'DE02120300000000202051' WHERE id = 'giro'",
            [],
        )
        .unwrap();
        let first = connection(&conn);
        let second = connection(&conn);
        link_by_iban(&conn, &first.id, "DE02120300000000202051").unwrap();
        assert_eq!(
            link_by_iban(&conn, &second.id, "DE02120300000000202051").unwrap(),
            Link::Elsewhere
        );
        assert_eq!(
            get_connection(&conn, &first.id).unwrap().accounts[0].id,
            "giro"
        );
        delete_connection(&conn, &first.id).unwrap();
        assert_eq!(
            link_by_iban(&conn, &second.id, "DE02120300000000202051").unwrap(),
            Link::Linked("giro".into())
        );
    }

    #[test]
    fn the_first_fetch_asks_for_everything_and_later_ones_for_90_days() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let today = day("2026-12-01");
        crate::transactions::save_transaction(
            &conn,
            crate::transactions::tests::input("giro", "2026-11-30", -100, "Bäcker"),
        )
        .unwrap();
        assert_eq!(since(&conn, "giro", today).unwrap(), day("2016-12-03"));
        store(&conn, "giro", Vec::new(), None).unwrap();
        assert_eq!(since(&conn, "giro", today).unwrap(), day("2026-09-03"));
    }

    #[test]
    fn without_a_storage_period_the_first_fetch_goes_back_two_years() {
        let today = day("2026-12-01");
        let all = day("2016-12-03");
        assert_eq!(within_storage(all, today, None), day("2024-12-01"));
        assert_eq!(within_storage(all, today, Some(450)), all);
        let recent = day("2026-09-03");
        assert_eq!(within_storage(recent, today, None), recent);
    }

    #[test]
    fn a_second_fetch_adds_only_new_bookings() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let first = store(
            &conn,
            "giro",
            vec![
                booking("2026-11-20", -500, "Kiosk Sonne"),
                booking("2026-11-21", 250000, "Arbeitgeber"),
            ],
            Some((day("2026-11-21"), 249500)),
        )
        .unwrap();
        assert_eq!(first.imported, 2);
        assert_eq!(first.balance.as_ref().map(|b| b.file_cents), Some(249500));
        let mut usd = booking("2026-11-22", -1000, "Shop");
        usd.currency = "USD".into();
        let second = store(
            &conn,
            "giro",
            vec![
                booking("2026-11-20", -500, "Kiosk Sonne"),
                booking("2026-11-21", 250000, "Arbeitgeber"),
                booking("2026-11-23", -1200, "Bäckerei"),
                usd,
            ],
            None,
        )
        .unwrap();
        assert_eq!(second.imported, 1);
        assert_eq!(second.duplicates, 2);
        assert_eq!(second.other_currency, 1);
        let third = store(
            &conn,
            "giro",
            vec![booking("2026-11-23", -1200, "Bäckerei")],
            None,
        )
        .unwrap();
        assert_eq!(third.imported, 0);
        let logged: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM imports WHERE source = 'fints'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(logged, 2);
    }

    #[test]
    fn finishing_records_the_time_or_the_error() {
        let conn = open_in_memory();
        let c = connection(&conn);
        finish(&conn, &c.id, Some("PIN falsch")).unwrap();
        let failed = get_connection(&conn, &c.id).unwrap();
        assert_eq!(failed.last_error.as_deref(), Some("PIN falsch"));
        assert_eq!(failed.last_sync_at, None);
        finish(&conn, &c.id, None).unwrap();
        let done = get_connection(&conn, &c.id).unwrap();
        assert_eq!(done.last_error, None);
        assert!(done.last_sync_at.is_some());
    }
}
