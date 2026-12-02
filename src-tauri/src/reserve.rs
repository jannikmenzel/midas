use chrono::{Datelike, Months, NaiveDate};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

use crate::contracts::contracts_at;
use crate::error::AppResult;
use crate::networth::account_values;
use crate::transactions::cashflow;
use crate::util::{iso, parse_date, today};

const LIQUID: &[&str] = &["checking", "savings", "cash"];
const WINDOW: u32 = 12;
const MIN_MONTHS: u32 = 3;
const BASE_MONTHS: f64 = 3.0;
const MAX_SWING_MONTHS: f64 = 2.0;
const MAX_FIXED_MONTHS: f64 = 1.0;

#[derive(Debug, Serialize, PartialEq)]
pub struct ReserveAccount {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub value_cents: i64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Reserve {
    pub liquid_cents: i64,
    pub accounts: Vec<ReserveAccount>,
    pub months_of_data: u32,
    pub monthly_expense_cents: i64,
    pub monthly_income_cents: i64,
    pub fixed_cents: i64,
    pub income_swing: f64,
    pub swing_months: f64,
    pub fixed_months: f64,
    pub target_months: Option<f64>,
    pub target_cents: Option<i64>,
    pub covered_months: Option<f64>,
}

fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn months_between(from: NaiveDate, to: NaiveDate) -> u32 {
    let diff = (to.year() - from.year()) * 12 + to.month() as i32 - from.month() as i32 + 1;
    diff.max(0) as u32
}

fn window(conn: &Connection, now: NaiveDate) -> AppResult<Option<(NaiveDate, NaiveDate)>> {
    let first: Option<String> = conn
        .query_row("SELECT MIN(date) FROM transactions", [], |r| r.get(0))
        .optional()?
        .flatten();
    let Some(first) = first.as_deref().and_then(parse_date) else {
        return Ok(None);
    };
    let current = month_start(now);
    let end = current.pred_opt().unwrap_or(current);
    let earliest = current - Months::new(WINDOW);
    let after_first = month_start(first) + Months::new(1);
    let start = earliest.max(after_first);
    Ok((start <= end).then_some((start, end)))
}

fn liquid(conn: &Connection, now: NaiveDate) -> AppResult<Vec<ReserveAccount>> {
    let values = account_values(conn, now)?;
    let mut stmt = conn.prepare(
        "SELECT id FROM accounts WHERE in_net_worth AND NOT archived ORDER BY sort, name",
    )?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ids
        .iter()
        .filter_map(|id| values.get(id))
        .filter(|a| LIQUID.contains(&a.kind.as_str()))
        .map(|a| ReserveAccount {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            value_cents: a.value_cents,
        })
        .collect())
}

fn fixed_costs(conn: &Connection, now: NaiveDate) -> AppResult<i64> {
    let mut stmt = conn.prepare(
        "SELECT c.id FROM categories c LEFT JOIN categories p ON p.id = c.parent_id
         WHERE c.kind = 'transfer' OR p.kind = 'transfer'",
    )?;
    let transfers = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(contracts_at(conn, now)?
        .iter()
        .filter(|c| c.status == "active" && c.monthly_cents < 0)
        .filter(|c| {
            c.category_id
                .as_ref()
                .is_none_or(|id| !transfers.contains(id))
        })
        .map(|c| -c.monthly_cents)
        .sum())
}

fn swing(values: &[i64]) -> f64 {
    let n = values.len() as f64;
    let mean = values.iter().sum::<i64>() as f64 / n;
    if mean <= 0.0 {
        return 1.0;
    }
    let variance = values
        .iter()
        .map(|v| (*v as f64 - mean).powi(2))
        .sum::<f64>()
        / n;
    variance.sqrt() / mean
}

pub fn reserve_at(conn: &Connection, now: NaiveDate) -> AppResult<Reserve> {
    let accounts = liquid(conn, now)?;
    let liquid_cents = accounts.iter().map(|a| a.value_cents).sum();
    let fixed_cents = fixed_costs(conn, now)?;
    let mut reserve = Reserve {
        liquid_cents,
        accounts,
        months_of_data: 0,
        monthly_expense_cents: 0,
        monthly_income_cents: 0,
        fixed_cents,
        income_swing: 0.0,
        swing_months: 0.0,
        fixed_months: 0.0,
        target_months: None,
        target_cents: None,
        covered_months: None,
    };
    let Some((start, end)) = window(conn, now)? else {
        return Ok(reserve);
    };
    let months = months_between(start, end);
    reserve.months_of_data = months;
    let flows = cashflow(conn, iso(start), iso(end))?;
    let mut income = vec![0i64; months as usize];
    let mut expense = vec![0i64; months as usize];
    for f in &flows {
        let Some(d) = parse_date(&format!("{}-01", f.month)) else {
            continue;
        };
        let i = months_between(start, d) as usize;
        if (1..=months as usize).contains(&i) {
            income[i - 1] = f.income_cents;
            expense[i - 1] = f.expense_cents;
        }
    }
    let n = months.max(1) as i64;
    reserve.monthly_income_cents = income.iter().sum::<i64>() / n;
    reserve.monthly_expense_cents = expense.iter().sum::<i64>() / n;
    if months < MIN_MONTHS {
        return Ok(reserve);
    }
    let basis = reserve.monthly_expense_cents.max(fixed_cents);
    if basis <= 0 {
        return Ok(reserve);
    }
    reserve.income_swing = swing(&income);
    reserve.swing_months = (reserve.income_swing * 2.5).min(MAX_SWING_MONTHS);
    reserve.fixed_months = (fixed_cents as f64 / basis as f64).min(MAX_FIXED_MONTHS);
    let target_months = BASE_MONTHS + reserve.swing_months + reserve.fixed_months;
    reserve.target_months = Some(target_months);
    reserve.target_cents = Some((basis as f64 * target_months).round() as i64);
    reserve.covered_months = Some(liquid_cents as f64 / basis as f64);
    Ok(reserve)
}

pub fn emergency_fund(conn: &Connection) -> AppResult<Reserve> {
    reserve_at(conn, today())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::save_contract;
    use crate::contracts::tests::input as contract;
    use crate::db::open_in_memory;
    use crate::transactions::save_transaction;
    use crate::transactions::tests::input as tx_input;
    use rusqlite::params;

    fn day(s: &str) -> NaiveDate {
        parse_date(s).unwrap()
    }

    fn account(conn: &Connection, id: &str, kind: &str, opening: i64) {
        conn.execute(
            "INSERT INTO accounts (id, name, kind, opening_balance_cents, created_at) VALUES (?1, ?1, ?2, ?3, '')",
            params![id, kind, opening],
        )
        .unwrap();
    }

    fn booking(conn: &Connection, account: &str, date: &str, cents: i64) {
        let name = if cents > 0 {
            "Arbeitgeber"
        } else {
            "Supermarkt"
        };
        save_transaction(conn, tx_input(account, date, cents, name)).unwrap();
    }

    fn months(conn: &Connection, from: &str, count: u32, income: &[i64], expense: i64) {
        let start = day(from);
        for i in 0..count {
            let d = start + Months::new(i);
            booking(
                conn,
                "giro",
                &iso(d + chrono::Duration::days(1)),
                income[i as usize % income.len()],
            );
            booking(conn, "giro", &iso(d + chrono::Duration::days(5)), -expense);
        }
    }

    #[test]
    fn counts_only_liquid_accounts() {
        let conn = open_in_memory();
        account(&conn, "giro", "checking", 100_000);
        account(&conn, "tagesgeld", "savings", 500_000);
        account(&conn, "depot", "depot", 900_000);
        account(&conn, "karte", "credit_card", -20_000);
        let r = reserve_at(&conn, day("2026-06-15")).unwrap();
        assert_eq!(r.liquid_cents, 600_000);
        assert_eq!(r.accounts.len(), 2);
        assert_eq!(r.target_cents, None);
    }

    #[test]
    fn steady_income_without_fixed_costs_needs_three_months() {
        let conn = open_in_memory();
        account(&conn, "giro", "checking", 0);
        months(&conn, "2025-05-01", 13, &[300_000], 200_000);
        let r = reserve_at(&conn, day("2026-06-15")).unwrap();
        assert_eq!(r.months_of_data, 12);
        assert_eq!(r.monthly_expense_cents, 200_000);
        assert_eq!(r.swing_months, 0.0);
        assert_eq!(r.target_months, Some(3.0));
        assert_eq!(r.target_cents, Some(600_000));
    }

    #[test]
    fn swinging_income_and_fixed_costs_raise_the_target() {
        let conn = open_in_memory();
        account(&conn, "giro", "checking", 0);
        months(&conn, "2025-05-01", 13, &[50_000, 550_000], 200_000);
        save_contract(&conn, contract("Miete", -100_000, "monthly", "2025-05-03")).unwrap();
        save_contract(&conn, {
            let mut c = contract("Sparplan", -50_000, "monthly", "2025-05-03");
            c.category_id = Some("savings".into());
            c
        })
        .unwrap();
        let r = reserve_at(&conn, day("2026-06-15")).unwrap();
        assert_eq!(r.fixed_cents, 100_000);
        assert_eq!(r.swing_months, MAX_SWING_MONTHS);
        assert_eq!(r.fixed_months, 0.5);
        assert_eq!(r.target_months, Some(5.5));
        assert_eq!(r.target_cents, Some(1_100_000));
    }

    #[test]
    fn skips_the_first_partial_month_and_waits_for_three_months() {
        let conn = open_in_memory();
        account(&conn, "giro", "checking", 0);
        months(&conn, "2026-03-10", 3, &[300_000], 100_000);
        let r = reserve_at(&conn, day("2026-06-15")).unwrap();
        assert_eq!(r.months_of_data, 2);
        assert_eq!(r.target_months, None);
    }
}
