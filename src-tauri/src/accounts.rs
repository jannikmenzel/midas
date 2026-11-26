use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::networth::account_values;
use crate::util::{clean, new_id, now_ts, required, today};

const KINDS: &[&str] = &[
    "checking",
    "savings",
    "credit_card",
    "cash",
    "depot",
    "crypto",
    "loan",
    "property",
    "vehicle",
    "other",
];

#[derive(Debug, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub institution: Option<String>,
    pub iban: Option<String>,
    pub currency: String,
    pub opening_balance_cents: i64,
    pub color: String,
    pub in_net_worth: bool,
    pub archived: bool,
    pub balance_cents: i64,
    pub transaction_count: i64,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AccountInput {
    pub id: Option<String>,
    pub name: String,
    pub kind: String,
    pub institution: Option<String>,
    pub iban: Option<String>,
    pub currency: Option<String>,
    #[serde(default)]
    pub opening_balance_cents: i64,
    pub color: String,
    pub in_net_worth: bool,
    #[serde(default)]
    pub archived: bool,
}

pub fn valid_iban(iban: &str) -> bool {
    if iban.len() < 15 || iban.len() > 34 || !iban.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let rearranged = format!("{}{}", &iban[4..], &iban[..4]);
    let mut rem: u32 = 0;
    for c in rearranged.chars() {
        let v = match c.to_digit(36) {
            Some(v) => v,
            None => return false,
        };
        rem = if v >= 10 {
            (rem * 100 + v) % 97
        } else {
            (rem * 10 + v) % 97
        };
    }
    rem == 1
}

pub fn normalize_iban(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

pub fn list_accounts(conn: &Connection) -> AppResult<Vec<Account>> {
    let values = account_values(conn, today())?;
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, a.kind, a.institution, a.iban, a.currency, a.opening_balance_cents, a.color, a.in_net_worth, a.archived,
                (SELECT COUNT(*) FROM transactions t WHERE t.account_id = a.id)
         FROM accounts a ORDER BY a.archived, a.sort, a.name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Account {
            id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
            institution: r.get(3)?,
            iban: r.get(4)?,
            currency: r.get(5)?,
            opening_balance_cents: r.get(6)?,
            color: r.get(7)?,
            in_net_worth: r.get(8)?,
            archived: r.get(9)?,
            transaction_count: r.get(10)?,
            balance_cents: 0,
        })
    })?;
    let mut items = rows.collect::<Result<Vec<_>, _>>()?;
    for a in &mut items {
        a.balance_cents = values
            .get(&a.id)
            .map(|v| v.value_cents)
            .unwrap_or(a.opening_balance_cents);
    }
    Ok(items)
}

pub fn save_account(conn: &Connection, input: AccountInput) -> AppResult<String> {
    let name = required(&input.name, &tr!("Name", "Name"))?;
    if !KINDS.contains(&input.kind.as_str()) {
        return Err(msg(tr!("Unknown account type", "Unbekannte Kontoart")));
    }
    let iban = clean(input.iban).map(|i| normalize_iban(&i));
    if let Some(iban) = &iban {
        if !valid_iban(iban) {
            return Err(msg(tr!(
                "The IBAN {iban} is not valid",
                "Die IBAN {iban} ist ungültig"
            )));
        }
    }
    let currency = clean(input.currency)
        .unwrap_or_else(|| "EUR".into())
        .to_uppercase();
    let institution = clean(input.institution);
    match input.id {
        Some(id) => {
            conn.execute(
                "UPDATE accounts SET name = ?2, kind = ?3, institution = ?4, iban = ?5, currency = ?6, opening_balance_cents = ?7, color = ?8,
                     in_net_worth = ?9, archived = ?10
                 WHERE id = ?1",
                params![id, name, input.kind, institution, iban, currency, input.opening_balance_cents, input.color, input.in_net_worth, input.archived],
            )?;
            Ok(id)
        }
        None => {
            let id = new_id();
            conn.execute(
                "INSERT INTO accounts (id, name, kind, institution, iban, currency, opening_balance_cents, color, in_net_worth, archived, sort, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, (SELECT COALESCE(MAX(sort), 0) + 1 FROM accounts), ?11)",
                params![id, name, input.kind, institution, iban, currency, input.opening_balance_cents, input.color, input.in_net_worth, input.archived, now_ts()],
            )?;
            Ok(id)
        }
    }
}

pub fn delete_account(conn: &Connection, id: String) -> AppResult<()> {
    conn.execute("DELETE FROM accounts WHERE id = ?1", params![id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::transactions::save_transaction;
    use crate::transactions::tests::input;

    fn account(name: &str, kind: &str, iban: Option<&str>) -> AccountInput {
        AccountInput {
            id: None,
            name: name.into(),
            kind: kind.into(),
            institution: None,
            iban: iban.map(String::from),
            currency: None,
            opening_balance_cents: 10_000,
            color: "#111".into(),
            in_net_worth: true,
            archived: false,
        }
    }

    #[test]
    fn iban_validation() {
        assert!(valid_iban("DE89370400440532013000"));
        assert!(!valid_iban("DE89370400440532013001"));
        assert_eq!(
            normalize_iban("de89 3704 0044 0532 0130 00"),
            "DE89370400440532013000"
        );
    }

    #[test]
    fn balance_includes_opening_and_transactions() {
        let conn = open_in_memory();
        let id = save_account(
            &conn,
            account("Giro", "checking", Some("de89 3704 0044 0532 0130 00")),
        )
        .unwrap();
        save_transaction(&conn, input(&id, "2026-01-02", -2500, "x")).unwrap();
        let list = list_accounts(&conn).unwrap();
        assert_eq!(list[0].balance_cents, 7_500);
        assert_eq!(list[0].iban.as_deref(), Some("DE89370400440532013000"));
        assert_eq!(list[0].transaction_count, 1);
    }

    #[test]
    fn rejects_bad_input() {
        let conn = open_in_memory();
        assert!(save_account(&conn, account("Giro", "checking", Some("DE00 1234"))).is_err());
        assert!(save_account(&conn, account("Giro", "bitcoin", None)).is_err());
        assert!(save_account(&conn, account(" ", "checking", None)).is_err());
    }
}
