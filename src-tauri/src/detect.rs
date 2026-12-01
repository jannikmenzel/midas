use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::contracts::{save_contract, ContractInput};
use crate::error::AppResult;
use crate::matching::{Booking, Fields, Pattern, Shared, CERTAIN};
use crate::schedule::Frequency;
use crate::settings;
use crate::transactions::IS_REFUND;
use crate::util::{iso, normalize_name, parse_date, today};

const DISMISSED: &str = "dismissed_suggestions";

#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub key: String,
    pub name: String,
    pub counterparty: String,
    pub amount_cents: i64,
    pub frequency: String,
    pub monthly_cents: i64,
    pub last_date: String,
    pub next_due: String,
    pub category_id: Option<String>,
    pub account_id: String,
    pub count: usize,
    pub confident: bool,
}

struct Hit {
    date: NaiveDate,
    amount: i64,
    counterparty: String,
    category: Option<String>,
    account: String,
    booking: Booking,
}

fn median(mut v: Vec<i64>) -> i64 {
    v.sort_unstable();
    v[v.len() / 2]
}

fn dismissed(conn: &Connection) -> AppResult<Vec<String>> {
    Ok(settings::get(conn, DISMISSED)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub fn dismiss_suggestion(conn: &Connection, key: String) -> AppResult<()> {
    let mut keys = dismissed(conn)?;
    if !keys.contains(&key) {
        keys.push(key);
    }
    settings::set(conn, DISMISSED, &serde_json::to_string(&keys)?)
}

pub fn clear_dismissed_suggestions(conn: &Connection) -> AppResult<()> {
    settings::set(conn, DISMISSED, "[]")
}

fn most_common<'a>(values: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for v in values {
        *counts.entry(v).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0)))
        .map(|(v, _)| v.to_string())
}

fn analyze(key: String, hits: &[Hit], now: NaiveDate) -> Option<Suggestion> {
    if hits.len() < 3 {
        return None;
    }
    let gaps: Vec<i64> = hits
        .windows(2)
        .map(|w| (w[1].date - w[0].date).num_days())
        .filter(|g| *g > 0)
        .collect();
    if gaps.len() < 2 {
        return None;
    }
    let freq = Frequency::from_gap(median(gaps.clone()) as f64)?;
    let fitting = gaps
        .iter()
        .filter(|g| Frequency::from_gap(**g as f64) == Some(freq))
        .count();
    if fitting * 4 < gaps.len() * 3 {
        return None;
    }
    let last = hits.last()?;
    let period = freq.nth(last.date, 1) - last.date;
    if now - last.date > period + period / 2 {
        return None;
    }
    let next = freq.next_on_or_after(last.date, now.max(last.date + Duration::days(1)));
    let counterparty = most_common(hits.iter().map(|h| h.counterparty.as_str()))?;
    Some(Suggestion {
        key,
        name: counterparty.clone(),
        counterparty,
        amount_cents: last.amount,
        frequency: freq.key().into(),
        monthly_cents: freq.monthly_cents(last.amount),
        last_date: iso(last.date),
        next_due: iso(next),
        category_id: most_common(hits.iter().filter_map(|h| h.category.as_deref())),
        account_id: last.account.clone(),
        count: hits.len(),
        confident: hits.len() >= 4 && fitting == gaps.len(),
    })
}

struct Blocks(Vec<usize>);

impl Blocks {
    fn root(&mut self, i: usize) -> usize {
        let mut root = i;
        while self.0[root] != root {
            root = self.0[root];
        }
        let mut at = i;
        while self.0[at] != root {
            let next = self.0[at];
            self.0[at] = root;
            at = next;
        }
        root
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a] = b;
    }
}

fn blocks(keys: &[Vec<String>]) -> Vec<Vec<usize>> {
    let mut sets = Blocks((0..keys.len()).collect());
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (i, own) in keys.iter().enumerate() {
        for key in own {
            match first.get(key.as_str()) {
                Some(&j) => sets.join(i, j),
                None => {
                    first.insert(key, i);
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..keys.len() {
        groups.entry(sets.root(i)).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = groups.into_values().collect();
    out.sort_by_key(|g| g[0]);
    out
}

fn rhythm(cluster: &[Hit]) -> Option<Frequency> {
    let mut dates: Vec<NaiveDate> = cluster.iter().map(|h| h.date).collect();
    dates.sort_unstable();
    let gaps: Vec<i64> = dates
        .windows(2)
        .map(|w| (w[1] - w[0]).num_days())
        .filter(|g| *g > 0)
        .collect();
    if gaps.is_empty() {
        return None;
    }
    Frequency::from_gap(median(gaps) as f64)
}

fn pattern_of(cluster: &[Hit]) -> Pattern {
    let seed = &cluster[0];
    let mut pattern = Pattern::new(
        Some(&seed.counterparty),
        None,
        rhythm(cluster),
        None,
        Some(&seed.account),
    );
    pattern.learn(cluster.iter().map(|h| h.booking.clone()).collect());
    pattern
}

fn clusters(mut members: Vec<Hit>) -> Vec<Vec<Hit>> {
    members.sort_by_key(|h| std::cmp::Reverse(h.date));
    let mut out = Vec::new();
    while !members.is_empty() {
        let mut cluster = vec![members.remove(0)];
        let mut pattern = pattern_of(&cluster);
        let mut rest = Vec::new();
        for hit in members {
            if pattern.certainty(&hit.booking) >= CERTAIN {
                cluster.push(hit);
                pattern = pattern_of(&cluster);
            } else {
                rest.push(hit);
            }
        }
        members = rest;
        cluster.sort_by_key(|h| h.date);
        out.push(cluster);
    }
    out
}

pub fn suggestions_at(conn: &Connection, now: NaiveDate) -> AppResult<Vec<Suggestion>> {
    let since = iso(now - Duration::days(730));
    let mut stmt = conn.prepare(&format!(
        "SELECT t.id, t.date, t.amount_cents, coalesce(t.name, t.counterparty), t.category_id, t.account_id, coalesce(t.counterparty, ''),
                coalesce(t.purpose, ''), coalesce(t.counterparty_iban, ''), coalesce(t.creditor_id, ''), coalesce(t.mandate_ref, '')
         FROM transactions t
         LEFT JOIN categories c ON c.id = t.category_id
         WHERE t.date >= ?1 AND t.contract_id IS NULL AND t.transfer_peer_id IS NULL AND t.counterparty IS NOT NULL
           AND COALESCE(c.kind, '') <> 'transfer' AND NOT {IS_REFUND}
         ORDER BY t.date"
    ))?;
    let mut hits = Vec::new();
    let rows = stmt.query_map(params![since], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, String>(5)?,
            [
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ],
        ))
    })?;
    for row in rows {
        let (id, date, amount, name, category, account, [raw, purpose, iban, creditor, mandate]) =
            row?;
        let Some(date) = parse_date(&date) else {
            continue;
        };
        let booking = Booking::new(Fields {
            id: &id,
            account: &account,
            date: Some(date),
            amount,
            counterparty: &raw,
            name: &name,
            purpose: &purpose,
            iban: &iban,
            creditor: &creditor,
            mandate: &mandate,
        });
        hits.push(Hit {
            date,
            amount,
            counterparty: name,
            category,
            account,
            booking,
        });
    }
    let shared = Shared::of(hits.iter().map(|h: &Hit| &h.booking));
    let mut keys = Vec::new();
    for hit in &mut hits {
        hit.booking = hit.booking.clone().without(&shared);
        let direction = if hit.amount < 0 { "out" } else { "in" };
        keys.push(
            std::iter::once(hit.booking.key.as_str())
                .filter(|k| !k.is_empty())
                .chain(hit.booking.identifiers())
                .map(|v| format!("{direction}:{v}"))
                .collect::<Vec<_>>(),
        );
    }
    let mut slots: Vec<Option<Hit>> = hits.into_iter().map(Some).collect();
    let mut groups: HashMap<String, Vec<Hit>> = HashMap::new();
    for block in blocks(&keys) {
        let members = block.into_iter().filter_map(|i| slots[i].take()).collect();
        for cluster in clusters(members) {
            let direction = if cluster[0].amount < 0 { "out" } else { "in" };
            let name = most_common(cluster.iter().map(|h| h.counterparty.as_str()))
                .map(|n| normalize_name(&n))
                .unwrap_or_default();
            let mut key = format!("{direction}:{name}");
            if groups.contains_key(&key) {
                key = format!(
                    "{key}:{}",
                    median(cluster.iter().map(|h| h.amount.abs()).collect())
                );
            }
            groups.insert(key, cluster);
        }
    }
    let skip = dismissed(conn)?;
    let matchers: Vec<String> = conn
        .prepare("SELECT match_counterparty FROM contracts WHERE match_counterparty IS NOT NULL")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .map(|m| normalize_name(m))
        .filter(|m| !m.is_empty())
        .collect();
    let mut out: Vec<Suggestion> = groups
        .into_iter()
        .filter(|(key, _)| !skip.contains(key))
        .filter(|(key, _)| {
            let name = key.split_once(':').map_or(key.as_str(), |(_, n)| n);
            !matchers.iter().any(|m| name.contains(m.as_str()))
        })
        .filter_map(|(key, hits)| analyze(key, &hits, now))
        .collect();
    out.sort_by(|a, b| {
        a.monthly_cents
            .abs()
            .cmp(&b.monthly_cents.abs())
            .reverse()
            .then(a.name.cmp(&b.name))
    });
    Ok(out)
}

pub fn contract_suggestions(conn: &Connection) -> AppResult<Vec<Suggestion>> {
    suggestions_at(conn, today())
}

fn orphan_twin(conn: &Connection, s: &Suggestion) -> AppResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT c.id FROM contracts c
             WHERE c.status = 'active' AND c.account_id = ?1 AND c.frequency = ?2 AND c.amount_cents = ?3
               AND NOT EXISTS (SELECT 1 FROM transactions t WHERE t.contract_id = c.id)
             ORDER BY c.created_at LIMIT 1",
            params![s.account_id, s.frequency, s.amount_cents],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn adopt_at(conn: &Connection, now: NaiveDate) -> AppResult<usize> {
    let mut n = 0;
    for s in suggestions_at(conn, now)?
        .into_iter()
        .filter(|s| s.confident)
    {
        if let Some(id) = orphan_twin(conn, &s)? {
            conn.execute(
                "UPDATE contracts SET match_counterparty = ?2, updated_at = ?3 WHERE id = ?1",
                params![id, s.counterparty, crate::util::now_ts()],
            )?;
            crate::contracts::link_contract_transactions(conn, id)?;
            dismiss_suggestion(conn, s.key)?;
            n += 1;
            continue;
        }
        let name = crate::catalog::lookup(&s.counterparty, "", |_| true)
            .map_or(s.name, |hit| hit.name.to_string());
        save_contract(
            conn,
            ContractInput {
                id: None,
                name,
                category_id: s.category_id,
                account_id: Some(s.account_id),
                amount_cents: s.amount_cents,
                frequency: s.frequency,
                interval_days: None,
                first_due: s.next_due,
                start_date: None,
                min_term_months: None,
                renewal_months: None,
                notice_value: None,
                notice_unit: None,
                status: "active".into(),
                end_date: None,
                contract_number: None,
                customer_number: None,
                match_counterparty: Some(s.counterparty),
                note: None,
            },
        )?;
        dismiss_suggestion(conn, s.key)?;
        n += 1;
    }
    Ok(n)
}

pub fn adopt(conn: &Connection) -> AppResult<usize> {
    adopt_at(conn, today())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::list_contracts;
    use crate::contracts::tests::input as contract;
    use crate::db::open_in_memory;
    use crate::transactions::save_transaction;
    use crate::transactions::tests::{account, input};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn seed(conn: &Connection) {
        account(conn, "giro");
        for (date, cents) in [
            ("2026-07-03", -1299),
            ("2026-08-03", -1299),
            ("2026-09-02", -1299),
            ("2026-10-03", -1399),
            ("2026-11-03", -1399),
        ] {
            save_transaction(conn, input("giro", date, cents, "SPOTIFY AB 4711")).unwrap();
        }
        for (date, cents) in [
            ("2026-08-11", -4590),
            ("2026-08-12", -1210),
            ("2026-10-30", -23999),
        ] {
            save_transaction(conn, input("giro", date, cents, "Amazon Marketplace")).unwrap();
        }
        for date in ["2025-12-15", "2026-03-15", "2026-06-15", "2026-09-15"] {
            save_transaction(conn, input("giro", date, -8900, "HUK-Coburg")).unwrap();
        }
    }

    #[test]
    fn detects_monthly_and_quarterly_payments() {
        let conn = open_in_memory();
        seed(&conn);
        let found = suggestions_at(&conn, d("2026-11-24")).unwrap();
        let names: Vec<(&str, &str)> = found
            .iter()
            .map(|s| (s.name.as_str(), s.frequency.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![("HUK-Coburg", "quarterly"), ("Spotify", "monthly")]
        );
        let spotify = &found[1];
        assert_eq!(spotify.amount_cents, -1399);
        assert_eq!(spotify.next_due, "2026-12-03");
        assert_eq!(spotify.count, 5);
    }

    #[test]
    fn confident_patterns_become_contracts_once() {
        let conn = open_in_memory();
        seed(&conn);
        save_transaction(
            &conn,
            input("giro", "2026-11-10", -4999, "Fitnessstudio Nord"),
        )
        .unwrap();
        assert_eq!(adopt_at(&conn, d("2026-11-24")).unwrap(), 2);
        let contracts = list_contracts(&conn).unwrap();
        let mut names: Vec<&str> = contracts.iter().map(|c| c.name.as_str()).collect();
        names.sort();
        assert_eq!(names, vec!["HUK-Coburg", "Spotify"]);
        let spotify = contracts.iter().find(|c| c.name == "Spotify").unwrap();
        assert_eq!(spotify.category_id.as_deref(), Some("streaming"));
        assert!(suggestions_at(&conn, d("2026-11-24")).unwrap().is_empty());
        crate::contracts::delete_contract(&conn, spotify.id.clone()).unwrap();
        assert_eq!(adopt_at(&conn, d("2026-11-24")).unwrap(), 0);
    }

    #[test]
    fn an_orphaned_contract_takes_over_instead_of_a_duplicate() {
        let conn = open_in_memory();
        seed(&conn);
        let mut old = contract("Rundfunkbeitrag", -8900, "quarterly", "2026-12-15");
        old.account_id = Some("giro".into());
        old.match_counterparty = Some("Beitragsservice".into());
        let id = save_contract(&conn, old).unwrap();
        assert_eq!(adopt_at(&conn, d("2026-11-24")).unwrap(), 2);
        let contracts = list_contracts(&conn).unwrap();
        let names: Vec<&str> = contracts.iter().map(|c| c.name.as_str()).collect();
        assert!(
            !names.contains(&"HUK-Coburg"),
            "no second contract: {names:?}"
        );
        let kept = contracts.iter().find(|c| c.id == id).unwrap();
        assert_eq!(kept.name, "Rundfunkbeitrag");
        assert_eq!(kept.match_counterparty.as_deref(), Some("HUK-Coburg"));
        assert_eq!(kept.payment_count, 4);
    }

    #[test]
    fn stale_dismissed_and_known_patterns_are_skipped() {
        let conn = open_in_memory();
        seed(&conn);
        assert_eq!(suggestions_at(&conn, d("2027-06-01")).unwrap().len(), 0);
        dismiss_suggestion(&conn, "out:huk coburg".into()).unwrap();
        let mut c = contract("Spotify", -1399, "monthly", "2026-07-03");
        c.match_counterparty = Some("spotify".into());
        save_contract(&conn, c).unwrap();
        assert!(suggestions_at(&conn, d("2026-11-24")).unwrap().is_empty());
    }

    #[test]
    fn clearing_dismissed_brings_suggestions_back() {
        let conn = open_in_memory();
        seed(&conn);
        dismiss_suggestion(&conn, "out:huk coburg".into()).unwrap();
        let found = suggestions_at(&conn, d("2026-11-24")).unwrap();
        assert!(!found.iter().any(|s| s.name == "HUK-Coburg"));
        clear_dismissed_suggestions(&conn).unwrap();
        let found = suggestions_at(&conn, d("2026-11-24")).unwrap();
        assert!(found.iter().any(|s| s.name == "HUK-Coburg"));
    }

    #[test]
    fn slowly_rising_amounts_stay_one_group() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (date, cents) in [
            ("2026-09-05", -10000),
            ("2026-10-05", -11000),
            ("2026-11-05", -12000),
        ] {
            let mut t = input("giro", date, cents, "Nordlicht Werkstatt");
            t.purpose = Some("Mitgliedsbeitrag 1/2026".into());
            save_transaction(&conn, t).unwrap();
        }
        let found = suggestions_at(&conn, d("2026-11-24")).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].name, "Nordlicht Werkstatt");
        assert_eq!(found[0].count, 3);
        assert!(!found[0].confident);
    }

    #[test]
    fn one_recipient_with_two_different_payments_gives_two_suggestions() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (date, cents, purpose) in [
            ("2026-09-05", -10000, "Spende 1/2026"),
            ("2026-10-05", -11000, "Spende 2/2026"),
            ("2026-11-05", -12000, "Spende 3/2026"),
            ("2026-09-06", -5000, "Miete 1/2026"),
            ("2026-10-06", -5000, "Miete 2/2026"),
            ("2026-11-06", -5000, "Miete 3/2026"),
        ] {
            let mut t = input("giro", date, cents, "Verein Nord");
            t.purpose = Some(purpose.into());
            save_transaction(&conn, t).unwrap();
        }
        let found = suggestions_at(&conn, d("2026-11-24")).unwrap();
        let amounts: Vec<(i64, usize)> = found.iter().map(|s| (s.amount_cents, s.count)).collect();
        assert_eq!(amounts, vec![(-12000, 3), (-5000, 3)]);
    }

    #[test]
    fn purchases_with_scattered_amounts_are_no_contract() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (date, cents) in [
            ("2026-07-03", -2695),
            ("2026-08-03", -9999),
            ("2026-09-03", -450),
            ("2026-10-03", -4289),
            ("2026-11-03", -1599),
        ] {
            save_transaction(&conn, input("giro", date, cents, "Versandhaus Nord")).unwrap();
        }
        assert!(suggestions_at(&conn, d("2026-11-24")).unwrap().is_empty());
    }
}
