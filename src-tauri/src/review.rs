use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::names;

const SAMPLES: usize = 3;
const SUGGESTIONS: usize = 3;

#[derive(Debug, Serialize, PartialEq)]
pub struct Sample {
    pub date: String,
    pub amount_cents: i64,
    pub counterparty: Option<String>,
    pub purpose: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ReviewCard {
    pub key: String,
    pub name: String,
    pub pattern: String,
    pub direction: String,
    pub count: usize,
    pub total_cents: i64,
    pub avg_cents: i64,
    pub category_id: Option<String>,
    pub suggestions: Vec<String>,
    pub samples: Vec<Sample>,
    pub purpose: Option<String>,
    pub ids: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReviewDecision {
    pub name: String,
    pub direction: String,
    pub new_name: Option<String>,
    pub category_id: Option<String>,
    #[serde(default)]
    pub purpose: Option<String>,
    pub ids: Vec<String>,
}

const PURPOSE_WORDS: usize = 4;

fn purpose_prefix(purpose: &str) -> Option<String> {
    let folded = crate::util::fold(purpose);
    let words: Vec<&str> = folded
        .split(' ')
        .take_while(|w| !w.chars().any(|c| c.is_ascii_digit()))
        .take(PURPOSE_WORDS)
        .collect();
    (!words.is_empty() && words.iter().any(|w| w.len() > 2)).then(|| words.join(" "))
}

struct Row {
    id: String,
    date: String,
    amount: i64,
    name: Option<String>,
    counterparty: Option<String>,
    purpose: Option<String>,
    category: Option<String>,
    creditor: Option<String>,
}

fn unsure(conn: &Connection) -> AppResult<Vec<Row>> {
    let mut stmt = conn.prepare(
        "SELECT id, date, amount_cents, name, counterparty, purpose, category_id, creditor_id FROM transactions
         WHERE transfer_peer_id IS NULL AND category_locked = 0 AND (category_id IS NULL OR category_source = 'keyword')
         ORDER BY date DESC, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Row {
            id: r.get(0)?,
            date: r.get(1)?,
            amount: r.get(2)?,
            name: r.get(3)?,
            counterparty: r.get(4)?,
            purpose: r.get(5)?,
            category: r.get(6)?,
            creditor: r.get(7)?,
        })
    })?;
    let mut rows = rows.collect::<Result<Vec<_>, _>>()?;
    let linked = crate::refunds::linked_positive_ids(conn)?;
    rows.retain(|r| {
        !(linked.contains(&r.id) || r.amount > 0 && r.category.as_deref() == Some("refunds"))
    });
    Ok(rows)
}

fn favourites(conn: &Connection, direction: &str) -> AppResult<Vec<String>> {
    let sign = if direction == "out" { "<" } else { ">" };
    let mut stmt = conn.prepare(&format!(
        "SELECT t.category_id FROM transactions t JOIN categories c ON c.id = t.category_id
         WHERE t.amount_cents {sign} 0 AND c.kind <> 'transfer' AND t.category_source IN ('manual', 'rule')
         GROUP BY t.category_id ORDER BY COUNT(*) DESC LIMIT 6"
    ))?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn review_queue(conn: &Connection) -> AppResult<Vec<ReviewCard>> {
    let mut groups: HashMap<(String, &'static str), Vec<Row>> = HashMap::new();
    for row in unsure(conn)? {
        let label = row
            .name
            .clone()
            .or_else(|| row.counterparty.clone())
            .unwrap_or_default();
        let direction = if row.amount < 0 { "out" } else { "in" };
        let name_key = names::key(&label);
        let key = if !name_key.is_empty() {
            name_key
        } else if let Some(creditor) = &row.creditor {
            format!("creditor {creditor}")
        } else if let Some(pattern) = row.purpose.as_deref().and_then(purpose_prefix) {
            format!("purpose {pattern}")
        } else {
            format!("booking {}", row.id)
        };
        groups.entry((key, direction)).or_default().push(row);
    }
    let favourites = HashMap::from([
        ("out", favourites(conn, "out")?),
        ("in", favourites(conn, "in")?),
    ]);
    let mut cards: Vec<ReviewCard> = groups
        .into_iter()
        .map(|((key, direction), rows)| {
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for r in &rows {
                let label = r
                    .name
                    .as_deref()
                    .or(r.counterparty.as_deref())
                    .unwrap_or_default();
                *counts.entry(label).or_default() += 1;
            }
            let common = counts
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
                .map(|(n, _)| n.to_string())
                .unwrap_or_default();
            let mut patterns: HashMap<String, usize> = HashMap::new();
            for r in &rows {
                let raw = names::suggest(
                    r.counterparty.as_deref().unwrap_or(""),
                    r.purpose.as_deref().unwrap_or(""),
                );
                *patterns.entry(raw.unwrap_or_default()).or_default() += 1;
            }
            let pattern = patterns
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                .map(|(p, _)| p)
                .unwrap_or_default();
            let name = if pattern.is_empty() {
                common
            } else {
                pattern.clone()
            };
            let total: i64 = rows.iter().map(|r| r.amount).sum();
            let purpose = key.strip_prefix("purpose ").map(str::to_string);
            let category_id = rows.iter().find_map(|r| r.category.clone());
            let mut suggestions: Vec<String> = category_id.iter().cloned().collect();
            for f in &favourites[direction] {
                if suggestions.len() >= SUGGESTIONS {
                    break;
                }
                if !suggestions.contains(f) {
                    suggestions.push(f.clone());
                }
            }
            ReviewCard {
                key,
                name,
                pattern,
                direction: direction.to_string(),
                count: rows.len(),
                total_cents: total,
                avg_cents: total / rows.len() as i64,
                category_id,
                suggestions,
                samples: rows
                    .iter()
                    .take(SAMPLES)
                    .map(|r| Sample {
                        date: r.date.clone(),
                        amount_cents: r.amount,
                        counterparty: r.counterparty.clone(),
                        purpose: r.purpose.clone(),
                    })
                    .collect(),
                purpose,
                ids: rows.into_iter().map(|r| r.id).collect(),
            }
        })
        .collect();
    cards.sort_by(|a, b| {
        b.total_cents
            .abs()
            .cmp(&a.total_cents.abs())
            .then(b.count.cmp(&a.count))
            .then(a.name.cmp(&b.name))
    });
    Ok(cards)
}

pub fn review_count(conn: &Connection) -> AppResult<usize> {
    Ok(review_queue(conn)?.len())
}

pub fn review_decide(conn: &Connection, decision: ReviewDecision) -> AppResult<usize> {
    let tx = conn.unchecked_transaction()?;
    let direction = if decision.direction == "in" {
        "in"
    } else {
        "out"
    };
    let text = decision.name.trim();
    if names::key(text).is_empty() && decision.purpose.is_some() {
        crate::rules::remember_purpose(
            &tx,
            decision.purpose.as_deref().unwrap_or_default(),
            direction,
            decision.new_name.as_deref(),
            decision.category_id.as_deref(),
        )?;
        crate::rules::reapply(&tx)?;
    } else if names::key(text).is_empty() {
        for id in &decision.ids {
            if let Some(name) = decision
                .new_name
                .as_deref()
                .filter(|n| !n.trim().is_empty())
            {
                tx.execute(
                    "UPDATE transactions SET name = ?2 WHERE id = ?1 AND transfer_peer_id IS NULL",
                    params![id, name],
                )?;
            }
            if let Some(category) = &decision.category_id {
                tx.execute(
                    "UPDATE transactions SET category_id = ?2, category_locked = 1, category_source = 'manual', rule_id = NULL
                     WHERE id = ?1 AND transfer_peer_id IS NULL",
                    params![id, category],
                )?;
            }
        }
    } else {
        crate::rules::remember(
            &tx,
            crate::rules::Decided {
                text,
                direction,
                name: decision.new_name.as_deref(),
                category: decision.category_id.as_deref(),
                origin: "review",
            },
        )?;
        crate::rules::reapply(&tx)?;
    }
    tx.commit()?;
    Ok(decision.ids.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::rules::list_rules;
    use crate::transactions::tests::{account, input};
    use crate::transactions::{get_transaction, save_transaction};

    #[test]
    fn unsure_bookings_are_grouped_by_merchant_and_weighted() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (date, cents, who) in [
            ("2026-03-01", -450, "4711 KIOSK SONNE//BERLIN/DE"),
            ("2026-03-08", -520, "KIOSK SONNE GMBH"),
            ("2026-03-09", -9900, "Werkstatt Nord"),
            ("2026-03-10", -1299, "NETFLIX.COM"),
            ("2026-03-11", 2000, "Kiosk Sonne"),
        ] {
            save_transaction(&conn, input("giro", date, cents, who)).unwrap();
        }
        let cards = review_queue(&conn).unwrap();
        let summary: Vec<(&str, &str, usize)> = cards
            .iter()
            .map(|c| (c.name.as_str(), c.direction.as_str(), c.count))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("Werkstatt Nord", "out", 1),
                ("Kiosk Sonne", "in", 1),
                ("Kiosk Sonne", "out", 2)
            ],
            "Netflix is known, keywords stay unsure, money in and out are separate"
        );
        assert_eq!(
            cards[0].category_id.as_deref(),
            Some("car"),
            "a keyword is only a suggestion"
        );
        assert_eq!(
            cards[0].suggestions.first().map(String::as_str),
            Some("car")
        );
        assert_eq!(cards[2].avg_cents, -485);
        assert_eq!(cards[2].samples.len(), 2);
    }

    #[test]
    fn one_creditor_does_not_merge_different_merchants_into_one_card() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (date, who) in [
            ("2026-03-01", "Kino Beispiel"),
            ("2026-03-02", "Muster Software"),
        ] {
            let id = save_transaction(&conn, input("giro", date, -450, who))
                .unwrap()
                .id;
            conn.execute(
                "UPDATE transactions SET creditor_id = 'paypal' WHERE id = ?1",
                params![id],
            )
            .unwrap();
        }
        let cards = review_queue(&conn).unwrap();
        let names: Vec<&str> = cards.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Kino Beispiel", "Muster Software"]);
    }

    #[test]
    fn a_decision_becomes_a_review_rule_for_all_and_future_bookings() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let a = save_transaction(
            &conn,
            input("giro", "2026-03-01", -450, "4711 KIOSK SONNE//BERLIN/DE"),
        )
        .unwrap();
        save_transaction(&conn, input("giro", "2026-03-08", -520, "KIOSK SONNE GMBH")).unwrap();
        let card = review_queue(&conn).unwrap().remove(0);
        review_decide(
            &conn,
            ReviewDecision {
                name: card.pattern.clone(),
                direction: card.direction.clone(),
                new_name: Some("Sonnenkiosk".into()),
                category_id: Some("dining".into()),
                purpose: None,
                ids: card.ids.clone(),
            },
        )
        .unwrap();
        assert!(review_queue(&conn).unwrap().is_empty());
        let a = get_transaction(&conn, a.id).unwrap();
        assert_eq!(
            (a.name.as_deref(), a.category_id.as_deref()),
            (Some("Sonnenkiosk"), Some("dining"))
        );
        let rules = list_rules(&conn).unwrap();
        assert_eq!((rules.len(), rules[0].origin.as_str()), (1, "review"));
        let later =
            save_transaction(&conn, input("giro", "2026-04-01", -380, "KIOSK SONNE 12")).unwrap();
        assert_eq!(later.name.as_deref(), Some("Sonnenkiosk"));
        assert_eq!(later.category_id.as_deref(), Some("dining"));
    }

    #[test]
    fn a_name_on_a_card_without_a_pattern_is_kept() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut row = input("giro", "2026-03-31", 125, "");
        row.counterparty = None;
        row.purpose = None;
        let t = save_transaction(&conn, row).unwrap();
        let card = review_queue(&conn).unwrap().remove(0);
        assert_eq!(card.name, "");
        review_decide(
            &conn,
            ReviewDecision {
                name: card.pattern,
                direction: card.direction,
                new_name: Some("Erstattung Arbeitgeber".into()),
                category_id: None,
                purpose: None,
                ids: card.ids,
            },
        )
        .unwrap();
        assert_eq!(
            get_transaction(&conn, t.id.clone())
                .unwrap()
                .name
                .as_deref(),
            Some("Erstattung Arbeitgeber")
        );
        assert!(list_rules(&conn).unwrap().is_empty());
        crate::rules::reapply(&conn).unwrap();
        assert_eq!(
            get_transaction(&conn, t.id).unwrap().name.as_deref(),
            Some("Erstattung Arbeitgeber"),
            "a later rule run keeps the name"
        );
    }

    #[test]
    fn bookings_named_from_their_purpose_get_a_rule() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut row = input("giro", "2026-03-31", 125, "");
        row.counterparty = None;
        row.purpose = Some("Abrechnung 31.03.2026".into());
        let t = save_transaction(&conn, row).unwrap();
        let card = review_queue(&conn).unwrap().remove(0);
        assert_eq!(card.name, "Abrechnung");
        review_decide(
            &conn,
            ReviewDecision {
                name: card.pattern,
                direction: card.direction,
                new_name: None,
                category_id: Some("investment-income".into()),
                purpose: card.purpose,
                ids: card.ids,
            },
        )
        .unwrap();
        assert_eq!(
            get_transaction(&conn, t.id).unwrap().category_id.as_deref(),
            Some("investment-income")
        );
        let rules = list_rules(&conn).unwrap();
        assert_eq!(rules[0].match_counterparty.as_deref(), Some("Abrechnung"));
        let mut next = input("giro", "2026-06-30", 130, "");
        next.counterparty = None;
        next.purpose = Some("Abrechnung 30.06.2026".into());
        assert_eq!(
            save_transaction(&conn, next)
                .unwrap()
                .category_id
                .as_deref(),
            Some("investment-income"),
            "the rule sorts the next one"
        );
    }
}
