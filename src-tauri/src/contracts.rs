use chrono::{Duration, NaiveDate};
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::schedule::{term, Frequency};
use crate::settings;
use crate::util::{clean, date_arg, iso, new_id, now_ts, parse_date, required, today};

#[derive(Debug, Serialize)]
pub struct Contract {
    pub id: String,
    pub name: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub category_color: Option<String>,
    pub category_builtin: bool,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
    pub amount_cents: i64,
    pub currency: String,
    pub frequency: String,
    pub interval_days: Option<i64>,
    pub first_due: String,
    pub start_date: Option<String>,
    pub min_term_months: Option<i64>,
    pub renewal_months: Option<i64>,
    pub notice_value: Option<i64>,
    pub notice_unit: Option<String>,
    pub status: String,
    pub end_date: Option<String>,
    pub contract_number: Option<String>,
    pub customer_number: Option<String>,
    pub match_counterparty: Option<String>,
    pub note: Option<String>,
    pub next_due: Option<String>,
    pub monthly_cents: i64,
    pub ends_on: Option<String>,
    pub cancel_by: Option<String>,
    pub payment_count: i64,
    pub last_payment: Option<String>,
    pub price_change_cents: Option<i64>,
}

const SELECT: &str = "SELECT k.id, k.name, k.category_id, c.name, c.color, COALESCE(c.builtin, 0), k.account_id, a.name, k.amount_cents,
        k.currency, k.frequency, k.interval_days, k.first_due, k.start_date, k.min_term_months, k.renewal_months, k.notice_value,
        k.notice_unit, k.status, k.end_date, k.contract_number, k.customer_number, k.match_counterparty, k.note,
        (SELECT COUNT(*) FROM transactions t WHERE t.contract_id = k.id),
        (SELECT MAX(t.date) FROM transactions t WHERE t.contract_id = k.id)
    FROM contracts k
    LEFT JOIN categories c ON c.id = k.category_id
    LEFT JOIN accounts a ON a.id = k.account_id";

fn row(r: &Row) -> rusqlite::Result<Contract> {
    Ok(Contract {
        id: r.get(0)?,
        name: r.get(1)?,
        category_id: r.get(2)?,
        category_name: r.get(3)?,
        category_color: r.get(4)?,
        category_builtin: r.get(5)?,
        account_id: r.get(6)?,
        account_name: r.get(7)?,
        amount_cents: r.get(8)?,
        currency: r.get(9)?,
        frequency: r.get(10)?,
        interval_days: r.get(11)?,
        first_due: r.get(12)?,
        start_date: r.get(13)?,
        min_term_months: r.get(14)?,
        renewal_months: r.get(15)?,
        notice_value: r.get(16)?,
        notice_unit: r.get(17)?,
        status: r.get(18)?,
        end_date: r.get(19)?,
        contract_number: r.get(20)?,
        customer_number: r.get(21)?,
        match_counterparty: r.get(22)?,
        note: r.get(23)?,
        payment_count: r.get(24)?,
        last_payment: r.get(25)?,
        next_due: None,
        monthly_cents: 0,
        ends_on: None,
        cancel_by: None,
        price_change_cents: None,
    })
}

fn frequency_of(c: &Contract) -> Option<Frequency> {
    Frequency::parse(&c.frequency, c.interval_days).ok()
}

fn anchor(c: &Contract, now: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    match c.last_payment.as_deref().and_then(parse_date) {
        Some(last) => Some((last, now.max(last + Duration::days(1)))),
        None => parse_date(&c.first_due).map(|first| (first, now)),
    }
}

fn derive(conn: &Connection, c: &mut Contract, now: NaiveDate) -> AppResult<()> {
    let Some(freq) = frequency_of(c) else {
        return Ok(());
    };
    let Some((first, from)) = anchor(c, now) else {
        return Ok(());
    };
    let end = c.end_date.as_deref().and_then(parse_date);
    c.monthly_cents = if c.status == "active" {
        freq.monthly_cents(c.amount_cents)
    } else {
        0
    };
    if c.status == "active" {
        let next = freq.next_on_or_after(first, from);
        c.next_due = Some(next).filter(|n| end.is_none_or(|e| *n <= e)).map(iso);
    }
    if c.status == "cancelled" {
        c.ends_on = end.map(iso);
    } else if let (Some(value), Some(unit)) = (c.notice_value, c.notice_unit.as_deref()) {
        let start = c
            .start_date
            .as_deref()
            .and_then(parse_date)
            .or_else(|| parse_date(&c.first_due))
            .unwrap_or(first);
        let t = term(
            start,
            c.min_term_months.unwrap_or(0).max(0) as u32,
            c.renewal_months.unwrap_or(0).max(0) as u32,
            (value, unit),
            now,
        );
        c.ends_on = Some(iso(t.ends_on));
        c.cancel_by = Some(iso(t.cancel_by));
    }
    if let Some((since, delta)) = price_change(conn, &c.id)? {
        if !acknowledged(conn)?.contains(&since) {
            c.price_change_cents = Some(delta);
        }
    }
    Ok(())
}

const ACKNOWLEDGED: &str = "acknowledged_price_changes";

fn price_change(conn: &Connection, id: &str) -> AppResult<Option<(String, i64)>> {
    let payments: Vec<(String, i64)> = conn
        .prepare("SELECT id, amount_cents FROM transactions WHERE contract_id = ?1 ORDER BY date DESC, id DESC LIMIT 24")?
        .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let Some((_, latest)) = payments.first() else {
        return Ok(None);
    };
    let same = payments.iter().take_while(|(_, a)| a == latest).count();
    Ok(payments
        .get(same)
        .map(|(_, prev)| (payments[same - 1].0.clone(), latest - prev)))
}

fn acknowledged(conn: &Connection) -> AppResult<Vec<String>> {
    Ok(settings::get(conn, ACKNOWLEDGED)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub fn dismiss_price_change(conn: &Connection, id: String) -> AppResult<()> {
    let Some((since, _)) = price_change(conn, &id)? else {
        return Ok(());
    };
    let mut ids = acknowledged(conn)?;
    if !ids.contains(&since) {
        ids.push(since);
    }
    settings::set(conn, ACKNOWLEDGED, &serde_json::to_string(&ids)?)
}

pub fn contracts_at(conn: &Connection, now: NaiveDate) -> AppResult<Vec<Contract>> {
    let mut items = conn
        .prepare(&format!("{SELECT} ORDER BY CASE k.status WHEN 'active' THEN 0 WHEN 'paused' THEN 1 ELSE 2 END, k.name COLLATE NOCASE"))?
        .query_map([], row)?
        .collect::<Result<Vec<_>, _>>()?;
    for c in &mut items {
        derive(conn, c, now)?;
    }
    Ok(items)
}

pub fn list_contracts(conn: &Connection) -> AppResult<Vec<Contract>> {
    contracts_at(conn, today())
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ContractInput {
    pub id: Option<String>,
    pub name: String,
    pub category_id: Option<String>,
    pub account_id: Option<String>,
    pub amount_cents: i64,
    pub frequency: String,
    pub interval_days: Option<i64>,
    pub first_due: String,
    pub start_date: Option<String>,
    pub min_term_months: Option<i64>,
    pub renewal_months: Option<i64>,
    pub notice_value: Option<i64>,
    pub notice_unit: Option<String>,
    pub status: String,
    pub end_date: Option<String>,
    pub contract_number: Option<String>,
    pub customer_number: Option<String>,
    pub match_counterparty: Option<String>,
    pub note: Option<String>,
}

fn opt_date(v: Option<String>) -> AppResult<Option<String>> {
    match clean(v) {
        Some(s) => Ok(Some(iso(date_arg(&s)?))),
        None => Ok(None),
    }
}

pub fn save_contract(conn: &Connection, input: ContractInput) -> AppResult<String> {
    let name = required(&input.name, &tr!("Name", "Name"))?;
    if input.amount_cents == 0 {
        return Err(msg(tr!("Amount is missing", "Betrag fehlt")));
    }
    let freq = Frequency::parse(&input.frequency, input.interval_days)?;
    let interval = match freq {
        Frequency::Custom(d) => Some(d),
        _ => None,
    };
    let first_due = iso(date_arg(&input.first_due)?);
    let status = match input.status.as_str() {
        "paused" | "cancelled" => input.status.as_str(),
        _ => "active",
    };
    let notice_unit =
        clean(input.notice_unit).filter(|u| matches!(u.as_str(), "days" | "weeks" | "months"));
    let notice_value = input
        .notice_value
        .filter(|v| *v > 0 && notice_unit.is_some());
    let (start, end) = (opt_date(input.start_date)?, opt_date(input.end_date)?);
    let matcher = clean(input.match_counterparty);
    let now = now_ts();
    let tx = conn.unchecked_transaction()?;
    let values = params![
        name,
        clean(input.category_id),
        clean(input.account_id),
        input.amount_cents,
        freq.key(),
        interval,
        first_due,
        start,
        input.min_term_months.filter(|m| *m > 0),
        input.renewal_months.filter(|m| *m >= 0),
        notice_value,
        notice_unit.filter(|_| notice_value.is_some()),
        status,
        end,
        clean(input.contract_number),
        clean(input.customer_number),
        matcher,
        clean(input.note),
        now
    ];
    let id = match input.id {
        Some(id) => {
            tx.execute(
                "UPDATE contracts SET name = ?1, category_id = ?2, account_id = ?3, amount_cents = ?4, frequency = ?5,
                     interval_days = ?6, first_due = ?7, start_date = ?8, min_term_months = ?9, renewal_months = ?10, notice_value = ?11,
                     notice_unit = ?12, status = ?13, end_date = ?14, contract_number = ?15, customer_number = ?16, match_counterparty = ?17,
                     note = ?18, updated_at = ?19
                 WHERE id = ?20",
                rusqlite::params_from_iter(values.iter().copied().chain(std::iter::once(&id as &dyn rusqlite::ToSql))),
            )?;
            id
        }
        None => {
            let id = new_id();
            tx.execute(
                "INSERT INTO contracts (name, category_id, account_id, amount_cents, frequency, interval_days, first_due, start_date,
                     min_term_months, renewal_months, notice_value, notice_unit, status, end_date, contract_number, customer_number,
                     match_counterparty, note, updated_at, created_at, id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?19, ?20)",
                rusqlite::params_from_iter(values.iter().copied().chain(std::iter::once(&id as &dyn rusqlite::ToSql))),
            )?;
            id
        }
    };
    link_matching(&tx, &id)?;
    tx.commit()?;
    Ok(id)
}

fn link_matching(conn: &Connection, id: &str) -> AppResult<usize> {
    crate::rules::link_contract(conn, id)
}

pub fn link_contract_transactions(conn: &Connection, id: String) -> AppResult<usize> {
    link_matching(conn, &id)
}

pub fn delete_contract(conn: &Connection, id: String) -> AppResult<()> {
    conn.execute("DELETE FROM contracts WHERE id = ?1", params![id])?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Due {
    pub contract_id: String,
    pub name: String,
    pub date: String,
    pub amount_cents: i64,
    pub currency: String,
    pub color: Option<String>,
    pub category_name: Option<String>,
    pub category_builtin: bool,
    pub account_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ContractOverview {
    pub monthly_cost_cents: i64,
    pub monthly_income_cents: i64,
    pub active_count: i64,
    pub upcoming: Vec<Due>,
}

pub fn overview_at(conn: &Connection, now: NaiveDate) -> AppResult<ContractOverview> {
    let horizon = now + Duration::days(30);
    let mut upcoming = Vec::new();
    let (mut cost, mut income, mut active) = (0, 0, 0);
    for c in contracts_at(conn, now)?
        .iter()
        .filter(|c| c.status == "active")
    {
        active += 1;
        if c.monthly_cents < 0 {
            cost -= c.monthly_cents;
        } else {
            income += c.monthly_cents;
        }
        let (Some(freq), Some((first, from))) = (frequency_of(c), anchor(c, now)) else {
            continue;
        };
        let end = c.end_date.as_deref().and_then(parse_date);
        let mut d = freq.next_on_or_after(first, from);
        while d <= horizon && end.is_none_or(|e| d <= e) {
            upcoming.push(Due {
                contract_id: c.id.clone(),
                name: c.name.clone(),
                date: iso(d),
                amount_cents: c.amount_cents,
                currency: c.currency.clone(),
                color: c.category_color.clone(),
                category_name: c.category_name.clone(),
                category_builtin: c.category_builtin,
                account_name: c.account_name.clone(),
            });
            d = freq.next_on_or_after(first, d + Duration::days(1));
        }
    }
    upcoming.sort_by(|a, b| a.date.cmp(&b.date).then(a.name.cmp(&b.name)));
    Ok(ContractOverview {
        monthly_cost_cents: cost,
        monthly_income_cents: income,
        active_count: active,
        upcoming,
    })
}

pub fn contract_overview(conn: &Connection) -> AppResult<ContractOverview> {
    overview_at(conn, today())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::transactions::tests::{account, input as tx_input};

    fn get_contract(conn: &Connection, id: String) -> Contract {
        list_contracts(conn)
            .unwrap()
            .into_iter()
            .find(|c| c.id == id)
            .unwrap()
    }

    pub fn payments(conn: &Connection, id: &str) -> usize {
        conn.query_row(
            "SELECT COUNT(*) FROM transactions WHERE contract_id = ?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap()
    }
    use crate::transactions::{get_transaction, save_transaction};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    pub fn input(name: &str, cents: i64, frequency: &str, first_due: &str) -> ContractInput {
        ContractInput {
            id: None,
            name: name.into(),
            category_id: None,
            account_id: None,
            amount_cents: cents,
            frequency: frequency.into(),
            interval_days: None,
            first_due: first_due.into(),
            start_date: None,
            min_term_months: None,
            renewal_months: None,
            notice_value: None,
            notice_unit: None,
            status: "active".into(),
            end_date: None,
            contract_number: None,
            customer_number: None,
            match_counterparty: None,
            note: None,
        }
    }

    #[test]
    fn overview_sums_monthly_cost_and_lists_upcoming() {
        let conn = open_in_memory();
        save_contract(&conn, input("Streaming", -1299, "monthly", "2026-01-05")).unwrap();
        save_contract(&conn, input("Haftpflicht", -6000, "yearly", "2026-12-10")).unwrap();
        save_contract(&conn, input("Gehalt", 300000, "monthly", "2026-01-28")).unwrap();
        let mut paused = input("Gym", -3000, "monthly", "2026-01-01");
        paused.status = "paused".into();
        save_contract(&conn, paused).unwrap();

        let o = overview_at(&conn, d("2026-11-24")).unwrap();
        assert_eq!(o.monthly_cost_cents, 1299 + 500);
        assert_eq!(o.monthly_income_cents, 300000);
        assert_eq!(o.active_count, 3);
        let dates: Vec<(&str, &str)> = o
            .upcoming
            .iter()
            .map(|u| (u.name.as_str(), u.date.as_str()))
            .collect();
        assert_eq!(
            dates,
            vec![
                ("Gehalt", "2026-11-28"),
                ("Streaming", "2026-12-05"),
                ("Haftpflicht", "2026-12-10")
            ]
        );
    }

    #[test]
    fn computes_cancellation_deadline() {
        let conn = open_in_memory();
        let mut c = input("Handy", -2999, "monthly", "2025-03-01");
        c.start_date = Some("2025-03-01".into());
        c.min_term_months = Some(24);
        c.renewal_months = Some(12);
        c.notice_value = Some(3);
        c.notice_unit = Some("months".into());
        let id = save_contract(&conn, c).unwrap();
        let c = contracts_at(&conn, d("2026-11-24"))
            .unwrap()
            .into_iter()
            .find(|c| c.id == id)
            .unwrap();
        assert_eq!(c.cancel_by.as_deref(), Some("2026-12-01"));
        assert_eq!(c.ends_on.as_deref(), Some("2027-03-01"));
    }

    #[test]
    fn links_matching_transactions_and_tracks_price_changes() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let old =
            save_transaction(&conn, tx_input("giro", "2026-09-05", -1199, "NETFLIX.COM")).unwrap();
        save_transaction(
            &conn,
            tx_input("giro", "2026-10-05", -1299, "Netflix.com 123"),
        )
        .unwrap();
        save_transaction(&conn, tx_input("giro", "2026-10-06", 1299, "Netflix.com")).unwrap();
        let mut c = input("Netflix", -1299, "monthly", "2026-09-05");
        c.match_counterparty = Some("netflix".into());
        c.category_id = Some("streaming".into());
        let id = save_contract(&conn, c).unwrap();
        let contract = get_contract(&conn, id.clone());
        assert_eq!(contract.payment_count, 2);
        assert_eq!(contract.price_change_cents, Some(-100));
        dismiss_price_change(&conn, id.clone()).unwrap();
        assert_eq!(get_contract(&conn, id.clone()).price_change_cents, None);
        assert_eq!(
            get_transaction(&conn, old.id)
                .unwrap()
                .category_id
                .as_deref(),
            Some("streaming")
        );

        let next =
            save_transaction(&conn, tx_input("giro", "2026-11-05", -1299, "NETFLIX.COM")).unwrap();
        assert_eq!(next.contract_id.as_deref(), Some(id.as_str()));
        assert_eq!(payments(&conn, &id), 3);
        save_transaction(&conn, tx_input("giro", "2026-12-05", -1399, "NETFLIX.COM")).unwrap();
        assert_eq!(get_contract(&conn, id).price_change_cents, Some(-100));
    }

    #[test]
    fn links_only_payments_near_the_contract_amount() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (date, cents, name) in [
            ("2026-10-10", -449, "AMAZON PAYMENTS EUROPE"),
            ("2026-10-12", -4289, "AMAZON PAYMENTS EUROPE"),
            ("2026-11-10", -479, "AMAZON PAYMENTS EUROPE"),
            (
                "2026-10-26",
                67500,
                "MUSTER HaeUSER  Musterstadt gGmbH",
            ),
        ] {
            save_transaction(&conn, tx_input("giro", date, cents, name)).unwrap();
        }
        let mut prime = input("Amazon Prime", -449, "monthly", "2026-01-10");
        prime.match_counterparty = Some("Amazon".into());
        let prime = save_contract(&conn, prime).unwrap();
        assert_eq!(
            payments(&conn, &prime),
            2,
            "the purchase of 42.89 is not the subscription"
        );

        let mut prime_only = input("Prime", -449, "monthly", "2026-01-10");
        prime_only.match_counterparty = Some("AMZNPrime".into());
        save_contract(&conn, prime_only).unwrap();
        let mut sub = tx_input("giro", "2026-12-10", -449, "AMAZON EU S.A R.L.");
        sub.purpose = Some("D01-0000000 AMZNPrime DE AB12".into());
        let sub = save_transaction(&conn, sub).unwrap();
        assert_ne!(
            sub.contract_id.as_deref(),
            Some(prime.as_str()),
            "the purpose names the subscription"
        );
        assert!(sub.contract_id.is_some());

        let mut job = input("Freiwilligendienst", 67500, "quarterly", "2026-01-26");
        job.match_counterparty = Some("Muster Häuser Musterstadt".into());
        let job = save_contract(&conn, job).unwrap();
        assert_eq!(
            payments(&conn, &job),
            1,
            "case, umlauts and spaces do not matter"
        );
    }

    #[test]
    fn predicts_next_due_from_last_payment() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut c = input("Gym", -2990, "monthly", "2026-01-01");
        c.match_counterparty = Some("gym".into());
        let id = save_contract(&conn, c).unwrap();
        let next = |now: &str| {
            contracts_at(&conn, d(now))
                .unwrap()
                .into_iter()
                .find(|c| c.id == id)
                .unwrap()
                .next_due
        };
        assert_eq!(next("2026-11-10").as_deref(), Some("2026-12-01"));
        save_transaction(&conn, tx_input("giro", "2026-11-03", -2990, "GYM GmbH")).unwrap();
        assert_eq!(next("2026-11-10").as_deref(), Some("2026-12-03"));
        assert_eq!(next("2026-11-03").as_deref(), Some("2026-12-03"));
    }

    #[test]
    fn cancelled_contracts_are_not_counted() {
        let conn = open_in_memory();
        let mut c = input("Zeitung", -2000, "monthly", "2026-01-01");
        c.status = "cancelled".into();
        c.end_date = Some("2026-12-31".into());
        let id = save_contract(&conn, c).unwrap();
        let o = overview_at(&conn, d("2026-11-24")).unwrap();
        assert_eq!(o.monthly_cost_cents, 0);
        let c = get_contract(&conn, id);
        assert_eq!(c.ends_on.as_deref(), Some("2026-12-31"));
        assert_eq!(c.next_due, None);
    }

    #[test]
    fn the_most_specific_contract_wins() {
        let conn = open_in_memory();
        account(&conn, "depot");
        let mut world = input("MSCI World", -150000, "monthly", "2026-11-02");
        world.match_counterparty = Some("MSCI World".into());
        let world = save_contract(&conn, world).unwrap();
        let mut small = input("MSCI World Small Cap", -21500, "monthly", "2026-11-02");
        small.match_counterparty = Some("MSCI World Small Cap".into());
        let small = save_contract(&conn, small).unwrap();

        let a = save_transaction(
            &conn,
            tx_input("depot", "2026-12-02", -21500, "MSCI World Small Cap"),
        )
        .unwrap();
        let b = save_transaction(
            &conn,
            tx_input("depot", "2026-12-02", -150000, "MSCI World"),
        )
        .unwrap();
        assert_eq!(a.contract_id.as_deref(), Some(small.as_str()));
        assert_eq!(b.contract_id.as_deref(), Some(world.as_str()));

        conn.execute("UPDATE transactions SET contract_id = NULL", [])
            .unwrap();
        link_contract_transactions(&conn, world.clone()).unwrap();
        assert_eq!(payments(&conn, &world), 1);
        link_contract_transactions(&conn, small.clone()).unwrap();
        assert_eq!(payments(&conn, &small), 1);
    }
}
