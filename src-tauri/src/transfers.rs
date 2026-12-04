use chrono::Duration;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::transactions::{get_transaction, release, uncategorize_transfer, Transaction};
use crate::util::{fold, iso, parse_date};

const WINDOW_DAYS: i64 = 4;

struct Own {
    id: String,
    names: Vec<String>,
    iban: String,
}

struct Booking {
    id: String,
    account: String,
    date: String,
    amount: i64,
    counterparty: String,
    iban: String,
}

fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase()
}

fn own_accounts(conn: &Connection) -> AppResult<Vec<Own>> {
    let mut stmt = conn
        .prepare("SELECT id, name, coalesce(institution, ''), coalesce(iban, '') FROM accounts")?;
    let rows = stmt.query_map([], |r| {
        let names = [r.get::<_, String>(1)?, r.get::<_, String>(2)?]
            .iter()
            .map(|n| fold(n))
            .filter(|n| n.len() >= 4)
            .collect();
        Ok(Own {
            id: r.get(0)?,
            names,
            iban: squash(&r.get::<_, String>(3)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn refers_to(b: &Booking, to: &Own) -> bool {
    (!to.iban.is_empty() && squash(&b.iban) == to.iban) || {
        let name = fold(&b.counterparty);
        to.names.iter().any(|n| name.contains(n.as_str()))
    }
}

fn booking(r: &rusqlite::Row) -> rusqlite::Result<Booking> {
    Ok(Booking {
        id: r.get(0)?,
        account: r.get(1)?,
        date: r.get(2)?,
        amount: r.get(3)?,
        counterparty: r.get(4)?,
        iban: r.get(5)?,
    })
}

const COLUMNS: &str =
    "id, account_id, date, amount_cents, coalesce(counterparty, ''), coalesce(counterparty_iban, '')";

pub fn link_new(conn: &Connection, ids: &[String]) -> AppResult<usize> {
    let accounts = own_accounts(conn)?;
    let own = |id: &str| accounts.iter().find(|a| a.id == id);
    let mut one = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM transactions WHERE id = ?1 AND transfer_peer_id IS NULL AND refund_peer_id IS NULL"
    ))?;
    let mut others = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM transactions
         WHERE account_id <> ?1 AND amount_cents = ?2 AND transfer_peer_id IS NULL AND refund_peer_id IS NULL
           AND date BETWEEN ?3 AND ?4
         ORDER BY abs(julianday(date) - julianday(?5)), id"
    ))?;
    let mut linked = 0;
    for id in ids {
        let Some(t) = one.query_map(params![id], booking)?.next().transpose()? else {
            continue;
        };
        let (Some(home), Some(day)) = (own(&t.account), parse_date(&t.date)) else {
            continue;
        };
        let span = Duration::days(WINDOW_DAYS);
        let found = others
            .query_map(
                params![
                    t.account,
                    -t.amount,
                    iso(day - span),
                    iso(day + span),
                    t.date
                ],
                booking,
            )?
            .filter_map(Result::ok)
            .find(|u| {
                own(&u.account).is_some_and(|there| refers_to(&t, there) || refers_to(u, home))
            });
        if let Some(u) = found {
            for (a, b) in [(&t.id, &u.id), (&u.id, &t.id)] {
                conn.execute(
                    "UPDATE transactions SET transfer_peer_id = ?2, contract_id = NULL, rule_id = NULL,
                         category_id = CASE WHEN category_locked = 1 THEN category_id ELSE 'transfer' END,
                         category_source = CASE WHEN category_locked = 1 THEN 'manual' ELSE 'transfer' END
                     WHERE id = ?1",
                    params![a, b],
                )?;
            }
            linked += 1;
        }
    }
    Ok(linked)
}

const CANDIDATE_DAYS: i64 = 3;

pub fn transfer_candidates(conn: &Connection, id: String) -> AppResult<Vec<Transaction>> {
    let t = get_transaction(conn, id)?;
    let Some(day) = parse_date(&t.date) else {
        return Ok(Vec::new());
    };
    if t.transfer_peer_id.is_some() || t.refund_peer_id.is_some() {
        return Ok(Vec::new());
    }
    let iban = |account: &str| -> AppResult<String> {
        Ok(squash(&conn.query_row(
            "SELECT coalesce(iban, '') FROM accounts WHERE id = ?1",
            params![account],
            |r| r.get::<_, String>(0),
        )?))
    };
    let home = iban(&t.account_id)?;
    let paid_to = squash(t.counterparty_iban.as_deref().unwrap_or_default());
    let span = Duration::days(CANDIDATE_DAYS);
    let mut stmt = conn.prepare(
        "SELECT c.id, coalesce(a.iban, ''), coalesce(c.counterparty_iban, ''), abs(julianday(c.date) - julianday(?5))
         FROM transactions c JOIN accounts a ON a.id = c.account_id
         WHERE c.account_id <> ?1 AND c.amount_cents = ?2 AND c.currency = ?6
           AND c.transfer_peer_id IS NULL AND c.refund_peer_id IS NULL
           AND c.date BETWEEN ?3 AND ?4",
    )?;
    let mut found = stmt
        .query_map(
            params![
                t.account_id,
                -t.amount_cents,
                iso(day - span),
                iso(day + span),
                t.date,
                t.currency
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    squash(&r.get::<_, String>(1)?),
                    squash(&r.get::<_, String>(2)?),
                    r.get::<_, f64>(3)?,
                ))
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let own = |there: &str, back: &str| {
        (!there.is_empty() && there == paid_to) || (!home.is_empty() && back == home)
    };
    found.sort_by(|a, b| {
        own(&b.1, &b.2)
            .cmp(&own(&a.1, &a.2))
            .then(a.3.total_cmp(&b.3))
            .then(a.0.cmp(&b.0))
    });
    found
        .into_iter()
        .take(20)
        .map(|(id, ..)| get_transaction(conn, id))
        .collect()
}

pub fn link_transfers(conn: &Connection, first: String, second: String) -> AppResult<()> {
    let mut stmt = conn.prepare(
        "SELECT account_id, amount_cents, transfer_peer_id IS NOT NULL OR refund_peer_id IS NOT NULL
         FROM transactions WHERE id IN (?1, ?2)",
    )?;
    let rows = stmt
        .query_map(params![first, second], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let [(a_account, a_amount, a_linked), (b_account, b_amount, b_linked)] = rows.as_slice() else {
        return Err(msg(tr!(
            "Transactions not found",
            "Buchungen nicht gefunden"
        )));
    };
    if a_account == b_account {
        return Err(msg(tr!(
            "Choose bookings from two different accounts",
            "Buchungen aus zwei verschiedenen Konten wählen"
        )));
    }
    if *a_amount != -*b_amount {
        return Err(msg(tr!(
            "The amounts must be equal with opposite signs",
            "Die Beträge müssen gleich groß sein, mit entgegengesetztem Vorzeichen"
        )));
    }
    if *a_linked || *b_linked {
        return Err(msg(tr!(
            "One of the bookings is already linked",
            "Eine der Buchungen ist schon verknüpft"
        )));
    }
    let tx = conn.unchecked_transaction()?;
    for (a, b) in [(&first, &second), (&second, &first)] {
        tx.execute(
            "UPDATE transactions SET transfer_peer_id = ?2, mirror = 0, contract_id = NULL, contract_locked = 0, rule_id = NULL,
                 category_source = CASE WHEN k.transfer THEN category_source ELSE 'transfer' END,
                 category_locked = CASE WHEN k.transfer THEN category_locked ELSE 0 END,
                 category_id = CASE WHEN k.transfer THEN category_id ELSE 'transfer' END
             FROM (SELECT EXISTS (SELECT 1 FROM transactions t JOIN categories c ON c.id = t.category_id
                                  WHERE t.id = ?1 AND c.kind = 'transfer') AS transfer) AS k
             WHERE transactions.id = ?1",
            params![a, b],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn unlink_transfer(conn: &Connection, id: String) -> AppResult<()> {
    let peer: Option<String> = conn
        .query_row(
            "SELECT transfer_peer_id FROM transactions WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let Some(peer) = peer else {
        return Err(msg(tr!(
            "This booking is not linked as a transfer",
            "Diese Buchung ist nicht als Umbuchung verknüpft"
        )));
    };
    let tx = conn.unchecked_transaction()?;
    release(&tx, &id, &peer)?;
    uncategorize_transfer(&tx, &id)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::transactions::get_transaction;

    fn insert(
        conn: &Connection,
        id: &str,
        account: &str,
        date: &str,
        cents: i64,
        cp: &str,
        iban: &str,
    ) {
        conn.execute(
            "INSERT INTO transactions (id, account_id, date, amount_cents, counterparty, counterparty_iban, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', '')",
            params![id, account, date, cents, cp, iban],
        )
        .unwrap();
    }

    fn setup() -> Connection {
        let conn = open_in_memory();
        for (id, name, institution, iban) in [
            ("giro", "Girokonto", "", "DE02120300000000202051"),
            ("paypal", "PayPal", "PayPal", ""),
            (
                "depot",
                "Verrechnungskonto",
                "Trade Republic",
                "DE28100123450000000000",
            ),
        ] {
            conn.execute(
                "INSERT INTO accounts (id, name, kind, institution, iban, currency, created_at)
                 VALUES (?1, ?2, 'checking', ?3, ?4, 'EUR', '')",
                params![id, name, institution, iban],
            )
            .unwrap();
        }
        conn
    }

    #[test]
    fn links_opposite_bookings_that_name_the_other_account() {
        let conn = setup();
        insert(
            &conn,
            "pp-in",
            "paypal",
            "2026-05-02",
            1681,
            "Lieferando",
            "",
        );
        insert(
            &conn,
            "pp-out",
            "paypal",
            "2026-05-02",
            -1681,
            "Lieferando",
            "",
        );
        insert(
            &conn,
            "tr-in",
            "depot",
            "2026-05-06",
            50000,
            "Max Mustermann",
            "",
        );
        insert(&conn, "shop", "giro", "2026-05-04", -1681, "Lieferando", "");
        insert(
            &conn,
            "g-pp",
            "giro",
            "2026-05-04",
            -1681,
            "PayPal Europe S.a.r.l. et Cie",
            "",
        );
        insert(
            &conn,
            "g-tr",
            "giro",
            "2026-05-05",
            -50000,
            "Max Mustermann",
            "DE28 1001 2345 0000 0000 00",
        );
        let ids: Vec<String> = ["shop", "g-pp", "g-tr"].map(String::from).to_vec();
        assert_eq!(link_new(&conn, &ids).unwrap(), 2);

        let shop = get_transaction(&conn, "shop".into()).unwrap();
        assert_eq!(
            shop.transfer_peer_id, None,
            "a purchase names no own account"
        );
        let g = get_transaction(&conn, "g-pp".into()).unwrap();
        assert_eq!(g.transfer_peer_id.as_deref(), Some("pp-in"));
        assert_eq!(g.category_id.as_deref(), Some("transfer"));
        let p = get_transaction(&conn, "pp-out".into()).unwrap();
        assert_eq!(
            p.transfer_peer_id, None,
            "the payment itself stays an expense"
        );
        let tr = get_transaction(&conn, "tr-in".into()).unwrap();
        assert_eq!(
            tr.transfer_peer_id.as_deref(),
            Some("g-tr"),
            "found through the IBAN"
        );
        assert_eq!(link_new(&conn, &ids).unwrap(), 0, "linked once");
    }

    #[test]
    fn leaves_bookings_far_apart_alone() {
        let conn = setup();
        insert(&conn, "pp-in", "paypal", "2026-05-01", 2000, "", "");
        insert(
            &conn,
            "g-pp",
            "giro",
            "2026-05-10",
            -2000,
            "PayPal Europe",
            "",
        );
        assert_eq!(link_new(&conn, &["g-pp".to_string()]).unwrap(), 0);
    }

    #[test]
    fn suggests_the_other_side_and_prefers_the_own_iban() {
        let conn = setup();
        insert(
            &conn,
            "out",
            "giro",
            "2026-06-10",
            -10000,
            "Sparen",
            "DE28100123450000000000",
        );
        insert(&conn, "pp", "paypal", "2026-06-10", 10000, "Irgendwer", "");
        insert(&conn, "tr", "depot", "2026-06-12", 10000, "Einzahlung", "");
        insert(
            &conn,
            "late",
            "depot",
            "2026-06-20",
            10000,
            "Einzahlung",
            "",
        );
        insert(
            &conn,
            "same",
            "giro",
            "2026-06-10",
            10000,
            "Rückzahlung",
            "",
        );
        let ids: Vec<String> = transfer_candidates(&conn, "out".into())
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(ids, ["tr", "pp"]);
    }

    #[test]
    fn links_two_existing_bookings_and_unlinks_without_deleting() {
        let conn = setup();
        insert(&conn, "out", "giro", "2026-06-10", -10000, "Sparen", "");
        insert(&conn, "in", "depot", "2026-06-11", 10000, "Einzahlung", "");
        insert(&conn, "other", "paypal", "2026-06-11", 9000, "", "");
        insert(&conn, "same", "giro", "2026-06-11", 10000, "", "");
        assert!(link_transfers(&conn, "out".into(), "other".into()).is_err());
        assert!(link_transfers(&conn, "out".into(), "same".into()).is_err());

        link_transfers(&conn, "in".into(), "out".into()).unwrap();
        for (id, peer) in [("out", "in"), ("in", "out")] {
            let t = get_transaction(&conn, id.into()).unwrap();
            assert_eq!(t.transfer_peer_id.as_deref(), Some(peer));
            assert_eq!(t.category_id.as_deref(), Some("transfer"));
            assert!(!t.mirror);
        }
        assert!(link_transfers(&conn, "out".into(), "in".into()).is_err());

        unlink_transfer(&conn, "out".into()).unwrap();
        for id in ["out", "in"] {
            let t = get_transaction(&conn, id.into()).unwrap();
            assert_eq!(t.transfer_peer_id, None);
            assert_ne!(t.category_id.as_deref(), Some("transfer"));
        }
        assert!(unlink_transfer(&conn, "out".into()).is_err());
    }

    #[test]
    fn deleting_a_linked_booking_leaves_the_other_existing_one() {
        let conn = setup();
        insert(&conn, "out", "giro", "2026-06-10", -10000, "Sparen", "");
        insert(&conn, "in", "depot", "2026-06-11", 10000, "Einzahlung", "");
        link_transfers(&conn, "out".into(), "in".into()).unwrap();
        let deleted = crate::transactions::delete_transactions(&conn, vec!["out".into()]).unwrap();
        assert_eq!(deleted.peers_unlinked, ["in"]);
        assert!(get_transaction(&conn, "in".into()).is_ok());
    }
}
