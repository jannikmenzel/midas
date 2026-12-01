use chrono::Duration;
use rusqlite::{params, Connection};

use crate::error::AppResult;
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
}
