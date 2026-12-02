use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::{params, Connection};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::names;
use crate::util::parse_date;

const WINDOW_DAYS: i64 = 365;
const PARTIAL_DAYS: i64 = 30;

struct Booking {
    id: String,
    account_id: String,
    date: NaiveDate,
    amount: i64,
    currency: String,
    keys: Vec<String>,
}

fn bookings(conn: &Connection, positive: bool, ids: Option<&[String]>) -> AppResult<Vec<Booking>> {
    let (sign, decided) = if positive {
        (
            ">",
            "AND NOT (coalesce(t.category_id, 'refunds') <> 'refunds'
                      AND (t.category_locked = 1 OR t.category_source IN ('rule', 'contract')))",
        )
    } else {
        ("<", "")
    };
    let sql = format!(
        "SELECT t.id, t.account_id, t.date, t.amount_cents, t.currency, t.counterparty, t.name FROM transactions t
         WHERE t.amount_cents {sign} 0 AND t.refund_peer_id IS NULL
           AND t.transfer_peer_id IS NULL AND coalesce(t.category_id, '') <> 'transfer' {decided}
           AND (json_array_length(?1) = 0 OR t.id IN (SELECT value FROM json_each(?1)))
         ORDER BY t.date, t.id"
    );
    let json = serde_json::to_string(ids.unwrap_or_default())?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![json], |r| {
        let id: String = r.get(0)?;
        let account_id: String = r.get(1)?;
        let Some(date) = parse_date(&r.get::<_, String>(2)?) else {
            return Ok(None);
        };
        let keys: Vec<String> = [
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
        ]
        .into_iter()
        .flatten()
        .map(|s| names::key(&s))
        .filter(|s| !s.is_empty())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
        Ok(if keys.is_empty() {
            None
        } else {
            Some(Booking {
                id,
                account_id,
                date,
                amount: r.get(3)?,
                currency: r.get(4)?,
                keys,
            })
        })
    })?;
    Ok(rows
        .filter_map(|r| r.transpose())
        .collect::<Result<_, _>>()?)
}

fn pair(conn: &Connection, refunds: Vec<Booking>, payments: Vec<Booking>) -> AppResult<usize> {
    if refunds.is_empty() || payments.is_empty() {
        return Ok(0);
    }
    let mut by_key: HashMap<&str, Vec<&Booking>> = HashMap::new();
    for payment in &payments {
        for key in &payment.keys {
            by_key.entry(key).or_default().push(payment);
        }
    }
    let mut taken = HashSet::new();
    let mut linked = 0;
    for refund in &refunds {
        let mut best: Option<((i64, i64, i64), &Booking)> = None;
        for key in &refund.keys {
            for payment in by_key.get(key.as_str()).into_iter().flatten() {
                if taken.contains(&payment.id) {
                    continue;
                }
                if refund.account_id != payment.account_id || refund.currency != payment.currency {
                    continue;
                }
                let days = (refund.date - payment.date).num_days();
                if !(0..=WINDOW_DAYS).contains(&days) {
                    continue;
                }
                let paid = -payment.amount;
                if refund.amount > paid {
                    continue;
                }
                let exact = refund.amount == paid;
                if !exact && (days > PARTIAL_DAYS || refund.amount * 2 < paid) {
                    continue;
                }
                let score = (i64::from(!exact), days, paid - refund.amount);
                if best.is_none_or(|(current, _)| score < current) {
                    best = Some((score, payment));
                }
            }
        }
        if let Some((_, payment)) = best {
            conn.execute(
                "UPDATE transactions SET refund_peer_id = ?2, category_id = 'refunds', category_locked = 0,
                     category_source = NULL, rule_id = NULL, contract_id = NULL, contract_locked = 0
                 WHERE id = ?1",
                params![refund.id, payment.id],
            )?;
            conn.execute(
                "UPDATE transactions SET refund_peer_id = ?2 WHERE id = ?1",
                params![payment.id, refund.id],
            )?;
            taken.insert(payment.id.clone());
            linked += 1;
        }
    }
    Ok(linked)
}

fn link(conn: &Connection, ids: Option<&[String]>) -> AppResult<usize> {
    let refunds = bookings(conn, true, ids)?;
    let payments = bookings(conn, false, None)?;
    pair(conn, refunds, payments)
}

pub fn link_new(conn: &Connection, ids: &[String]) -> AppResult<usize> {
    if ids.is_empty() {
        return Ok(0);
    }
    let forward = link(conn, Some(ids))?;
    let refunds = bookings(conn, true, None)?;
    let payments = bookings(conn, false, Some(ids))?;
    Ok(forward + pair(conn, refunds, payments)?)
}

pub fn link_all(conn: &Connection) -> AppResult<()> {
    link(conn, None)?;
    Ok(())
}

pub fn relink_refunds(conn: &Connection) -> AppResult<usize> {
    link(conn, None)
}

pub fn link_refunds(conn: &Connection, first: String, second: String) -> AppResult<()> {
    let mut stmt =
        conn.prepare("SELECT id, amount_cents FROM transactions WHERE id IN (?1, ?2)")?;
    let rows = stmt.query_map(params![&first, &second], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    let amounts = rows.collect::<Result<Vec<_>, _>>()?;
    if amounts.len() != 2 {
        return Err(msg(tr!(
            "Transactions not found",
            "Buchungen nicht gefunden"
        )));
    }
    let (refund, payment) = match (&amounts[0], &amounts[1]) {
        ((a, amount), (b, other)) if *amount > 0 && *other < 0 => (a.as_str(), b.as_str()),
        ((a, amount), (b, other)) if *amount < 0 && *other > 0 => (b.as_str(), a.as_str()),
        _ => {
            return Err(msg(tr!(
                "Link one income and one expense",
                "Verknüpfe eine Einnahme und eine Ausgabe"
            )))
        }
    };
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE transactions SET refund_peer_id = NULL WHERE id IN (?1, ?2) OR refund_peer_id IN (?1, ?2)",
        params![&first, &second],
    )?;
    tx.execute(
        "UPDATE transactions SET refund_peer_id = ?2, category_id = 'refunds', category_locked = 0,
             category_source = NULL, rule_id = NULL, contract_id = NULL, contract_locked = 0
         WHERE id = ?1",
        params![refund, payment],
    )?;
    tx.execute(
        "UPDATE transactions SET refund_peer_id = ?2 WHERE id = ?1",
        params![payment, refund],
    )?;
    tx.commit()?;
    Ok(())
}

pub fn unlink_refund(conn: &Connection, id: String) -> AppResult<()> {
    conn.execute(
        "UPDATE transactions SET refund_peer_id = NULL,
             category_id = CASE WHEN category_id = 'refunds' AND category_locked = 0 THEN NULL ELSE category_id END
         WHERE id = ?1 OR refund_peer_id = ?1",
        params![id],
    )?;
    Ok(())
}

pub fn linked_positive_ids(conn: &Connection) -> AppResult<HashSet<String>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM transactions WHERE refund_peer_id IS NOT NULL AND amount_cents > 0",
    )?;
    let ids = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::review::review_queue;
    use crate::transactions::tests::{account, input};
    use crate::transactions::{get_transaction, save_transaction};

    #[test]
    fn a_refund_links_to_its_payment_and_leaves_both_pipelines() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let payment =
            save_transaction(&conn, input("giro", "2026-03-01", -700, "Beispiel Shop")).unwrap();
        let refund =
            save_transaction(&conn, input("giro", "2026-03-10", 700, "Beispiel Shop")).unwrap();
        link_all(&conn).unwrap();
        let r = get_transaction(&conn, refund.id.clone()).unwrap();
        let p = get_transaction(&conn, payment.id.clone()).unwrap();
        assert_eq!(r.refund_peer_id.as_deref(), Some(payment.id.as_str()));
        assert_eq!(r.category_id.as_deref(), Some("refunds"));
        assert_eq!(p.refund_peer_id.as_deref(), Some(refund.id.as_str()));
        assert_eq!(p.category_id.as_deref(), None);
        assert!(review_queue(&conn)
            .unwrap()
            .iter()
            .all(|card| card.direction != "in"));
        crate::rules::apply_rules(&conn).unwrap();
        assert_eq!(
            get_transaction(&conn, refund.id)
                .unwrap()
                .category_id
                .as_deref(),
            Some("refunds")
        );
    }

    #[test]
    fn manual_link_and_unlink_work_on_a_chosen_pair() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let payment =
            save_transaction(&conn, input("giro", "2026-03-01", -700, "Zahlung Etwas")).unwrap();
        let refund =
            save_transaction(&conn, input("giro", "2026-03-10", 700, "Ganz Anderes")).unwrap();

        link_refunds(&conn, payment.id.clone(), refund.id.clone()).unwrap();
        assert_eq!(
            get_transaction(&conn, refund.id.clone())
                .unwrap()
                .refund_peer_id
                .as_deref(),
            Some(payment.id.as_str())
        );
        assert_eq!(
            get_transaction(&conn, payment.id.clone())
                .unwrap()
                .refund_peer_id
                .as_deref(),
            Some(refund.id.as_str())
        );
        assert_eq!(
            get_transaction(&conn, refund.id.clone())
                .unwrap()
                .category_id
                .as_deref(),
            Some("refunds")
        );

        unlink_refund(&conn, payment.id.clone()).unwrap();
        let cleared = get_transaction(&conn, refund.id).unwrap();
        assert_eq!(cleared.refund_peer_id, None);
        assert_eq!(cleared.category_id, None);
        assert_eq!(
            get_transaction(&conn, payment.id.clone())
                .unwrap()
                .refund_peer_id,
            None
        );
        assert!(link_refunds(&conn, payment.id.clone(), payment.id.clone()).is_err());
    }

    #[test]
    fn bookings_created_one_after_the_other_link_in_both_directions() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let refund =
            save_transaction(&conn, input("giro", "2026-03-10", 700, "Beispiel Shop")).unwrap();
        let payment =
            save_transaction(&conn, input("giro", "2026-03-01", -700, "Beispiel Shop")).unwrap();
        assert_eq!(
            get_transaction(&conn, refund.id.clone())
                .unwrap()
                .refund_peer_id
                .as_deref(),
            Some(payment.id.as_str())
        );
        assert_eq!(
            get_transaction(&conn, payment.id)
                .unwrap()
                .refund_peer_id
                .as_deref(),
            Some(refund.id.as_str())
        );
    }

    #[test]
    fn partial_refunds_link_only_when_close_and_large_enough() {
        let conn = open_in_memory();
        account(&conn, "giro");
        save_transaction(&conn, input("giro", "2026-03-01", -1000, "Shop")).unwrap();
        let partial = save_transaction(&conn, input("giro", "2026-03-03", 600, "Shop")).unwrap();
        let late = save_transaction(&conn, input("giro", "2026-04-20", 600, "Shop")).unwrap();
        let small = save_transaction(&conn, input("giro", "2026-03-05", 100, "Shop")).unwrap();
        link_all(&conn).unwrap();
        assert!(get_transaction(&conn, partial.id)
            .unwrap()
            .refund_peer_id
            .is_some());
        assert!(get_transaction(&conn, late.id)
            .unwrap()
            .refund_peer_id
            .is_none());
        assert!(get_transaction(&conn, small.id)
            .unwrap()
            .refund_peer_id
            .is_none());
    }

    #[test]
    fn a_known_refund_without_a_match_is_not_suggested_either() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let id = save_transaction(&conn, input("giro", "2026-03-10", 700, "Beispiel Shop"))
            .unwrap()
            .id;
        conn.execute(
            "UPDATE transactions SET category_id = 'refunds', category_source = 'keyword' WHERE id = ?1",
            params![id],
        )
        .unwrap();
        assert!(review_queue(&conn)
            .unwrap()
            .iter()
            .all(|card| card.direction != "in"));
        crate::rules::apply_rules(&conn).unwrap();
        assert_eq!(
            get_transaction(&conn, id).unwrap().category_id.as_deref(),
            Some("refunds")
        );
    }

    #[test]
    fn income_with_a_chosen_or_ruled_category_is_not_taken_as_a_refund() {
        let conn = open_in_memory();
        account(&conn, "giro");
        save_transaction(&conn, input("giro", "2026-03-01", -30000, "Hochschule")).unwrap();
        save_transaction(&conn, input("giro", "2026-03-02", -30000, "Hochschule")).unwrap();
        let chosen =
            save_transaction(&conn, input("giro", "2026-03-10", 30000, "Hochschule")).unwrap();
        let ruled =
            save_transaction(&conn, input("giro", "2026-03-11", 30000, "Hochschule")).unwrap();
        for id in [&chosen.id, &ruled.id] {
            unlink_refund(&conn, id.clone()).unwrap();
        }
        conn.execute(
            "UPDATE transactions SET category_id = 'benefits', category_locked = 1 WHERE id = ?1",
            params![chosen.id],
        )
        .unwrap();
        conn.execute(
            "UPDATE transactions SET category_id = 'benefits', category_source = 'rule' WHERE id = ?1",
            params![ruled.id],
        )
        .unwrap();
        assert_eq!(relink_refunds(&conn).unwrap(), 0);
        for id in [chosen.id, ruled.id] {
            let t = get_transaction(&conn, id).unwrap();
            assert_eq!(t.refund_peer_id, None);
            assert_eq!(t.category_id.as_deref(), Some("benefits"));
        }
    }

    #[test]
    fn unrelated_money_does_not_link() {
        let conn = open_in_memory();
        account(&conn, "giro");
        save_transaction(&conn, input("giro", "2026-03-01", -700, "Shop")).unwrap();
        let refund =
            save_transaction(&conn, input("giro", "2026-03-10", 700, "Other Shop")).unwrap();
        link_all(&conn).unwrap();
        assert!(get_transaction(&conn, refund.id)
            .unwrap()
            .refund_peer_id
            .is_none());
    }

    #[test]
    fn refunds_do_not_link_across_accounts_or_currencies() {
        let conn = open_in_memory();
        account(&conn, "giro");
        account(&conn, "karte");
        save_transaction(&conn, input("giro", "2026-03-01", -700, "Beispiel Shop")).unwrap();
        let cross_account =
            save_transaction(&conn, input("karte", "2026-03-10", 700, "Beispiel Shop")).unwrap();
        conn.execute("UPDATE accounts SET currency = 'USD' WHERE id = 'giro'", [])
            .unwrap();
        let cross_currency =
            save_transaction(&conn, input("giro", "2026-03-11", 700, "Beispiel Shop")).unwrap();
        link_all(&conn).unwrap();
        assert!(get_transaction(&conn, cross_account.id)
            .unwrap()
            .refund_peer_id
            .is_none());
        assert!(get_transaction(&conn, cross_currency.id)
            .unwrap()
            .refund_peer_id
            .is_none());
    }
}
