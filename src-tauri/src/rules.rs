use std::collections::HashMap;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::util::{clean, contains_folded, new_id, normalize_name, now_ts, required};

#[derive(Debug, Serialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub match_counterparty: Option<String>,
    pub match_purpose: Option<String>,
    pub match_iban: Option<String>,
    pub match_account_id: Option<String>,
    pub direction: String,
    pub min_cents: Option<i64>,
    pub max_cents: Option<i64>,
    pub set_category_id: Option<String>,
    pub set_contract_id: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RuleInput {
    pub id: Option<String>,
    pub name: String,
    pub enabled: bool,
    pub match_counterparty: Option<String>,
    pub match_purpose: Option<String>,
    pub match_iban: Option<String>,
    pub match_account_id: Option<String>,
    pub direction: String,
    pub min_cents: Option<i64>,
    pub max_cents: Option<i64>,
    pub set_category_id: Option<String>,
    pub set_contract_id: Option<String>,
}

struct Matcher {
    counterparty: Option<String>,
    purpose: Option<String>,
    iban: Option<String>,
    account: Option<String>,
    direction: String,
    min: Option<i64>,
    max: Option<i64>,
    amount: Option<i64>,
    or_purpose: bool,
    category: Option<String>,
    contract: Option<String>,
}

const CONTRACT_TOLERANCE_PERCENT: i64 = 35;

pub fn near_amount(amount: i64, expected: i64) -> bool {
    (amount - expected).abs() * 100 <= expected.abs() * CONTRACT_TOLERANCE_PERCENT
}

struct Candidate {
    id: String,
    account: String,
    amount: i64,
    counterparty: String,
    purpose: String,
    iban: String,
    category: Option<String>,
    locked: bool,
    contract: Option<String>,
}

fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

impl Matcher {
    fn matches(&self, c: &Candidate) -> bool {
        let contains = |needle: &Option<String>, hay: &str| {
            needle.as_ref().is_none_or(|n| contains_folded(hay, n))
        };
        let named = contains(&self.counterparty, &c.counterparty)
            || (self.or_purpose && contains(&self.counterparty, &c.purpose));
        named
            && contains(&self.purpose, &c.purpose)
            && self
                .iban
                .as_ref()
                .is_none_or(|i| squash(i) == squash(&c.iban))
            && self.account.as_ref().is_none_or(|a| *a == c.account)
            && match self.direction.as_str() {
                "in" => c.amount > 0,
                "out" => c.amount < 0,
                _ => true,
            }
            && self.min.is_none_or(|m| c.amount.abs() >= m)
            && self.max.is_none_or(|m| c.amount.abs() <= m)
            && self.amount.is_none_or(|a| near_amount(c.amount, a))
    }
}

fn matchers(conn: &Connection) -> AppResult<Vec<Matcher>> {
    let mut stmt = conn.prepare(
        "SELECT match_counterparty, match_purpose, match_iban, match_account_id, direction, min_cents, max_cents, set_category_id, set_contract_id
         FROM rules WHERE enabled = 1 ORDER BY sort, created_at",
    )?;
    let mut out = stmt
        .query_map([], |r| {
            Ok(Matcher {
                counterparty: r.get(0)?,
                purpose: r.get(1)?,
                iban: r.get(2)?,
                account: r.get(3)?,
                direction: r.get(4)?,
                min: r.get(5)?,
                max: r.get(6)?,
                amount: None,
                or_purpose: false,
                category: r.get(7)?,
                contract: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    out.extend(contract_matchers(conn)?);
    Ok(out)
}

fn contract_matchers(conn: &Connection) -> AppResult<Vec<Matcher>> {
    let mut stmt = conn.prepare(
        "SELECT id, match_counterparty, amount_cents, category_id FROM contracts
         WHERE trim(coalesce(match_counterparty, '')) <> '' ORDER BY length(match_counterparty) DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let amount: i64 = r.get(2)?;
        Ok(Matcher {
            counterparty: Some(r.get(1)?),
            purpose: None,
            iban: None,
            account: None,
            direction: if amount < 0 { "out" } else { "in" }.into(),
            min: None,
            max: None,
            amount: Some(amount),
            or_purpose: true,
            category: r.get(3)?,
            contract: Some(r.get(0)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn link_contract(conn: &Connection, id: &str) -> AppResult<usize> {
    let contracts = contract_matchers(conn)?;
    let Some(own) = contracts.iter().find(|m| m.contract.as_deref() == Some(id)) else {
        return Ok(0);
    };
    let mut n = 0;
    for c in candidates(conn, None)?
        .into_iter()
        .filter(|c| c.contract.is_none())
    {
        let first = contracts.iter().find(|m| m.matches(&c));
        if first.and_then(|m| m.contract.as_deref()) != Some(id) {
            continue;
        }
        n += conn.execute(
            "UPDATE transactions SET contract_id = ?2,
                 category_id = CASE WHEN category_locked = 0 AND category_id IS NULL THEN ?3 ELSE category_id END
             WHERE id = ?1",
            params![c.id, id, own.category],
        )?;
    }
    Ok(n)
}

fn candidates(conn: &Connection, ids: Option<&[String]>) -> AppResult<Vec<Candidate>> {
    let base = "SELECT id, account_id, amount_cents, COALESCE(counterparty, ''), COALESCE(purpose, ''), COALESCE(counterparty_iban, ''),
                       category_id, category_locked, contract_id
                FROM transactions WHERE transfer_peer_id IS NULL";
    let map = |r: &rusqlite::Row| {
        Ok(Candidate {
            id: r.get(0)?,
            account: r.get(1)?,
            amount: r.get(2)?,
            counterparty: r.get(3)?,
            purpose: r.get(4)?,
            iban: r.get(5)?,
            category: r.get(6)?,
            locked: r.get(7)?,
            contract: r.get(8)?,
        })
    };
    let rows = match ids {
        Some(ids) => {
            let json = serde_json::to_string(ids)?;
            let mut stmt = conn.prepare(&format!(
                "{base} AND id IN (SELECT value FROM json_each(?1))"
            ))?;
            let rows = stmt
                .query_map(params![json], map)?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        }
        None => {
            let mut stmt = conn.prepare(base)?;
            let rows = stmt.query_map([], map)?.collect::<Result<Vec<_>, _>>()?;
            rows
        }
    };
    Ok(rows)
}

fn learn_key(counterparty: &str, amount: i64) -> Option<String> {
    let name = normalize_name(counterparty);
    (!name.is_empty()).then(|| format!("{}:{name}", if amount < 0 { "out" } else { "in" }))
}

struct Auto {
    learned: HashMap<String, String>,
    kinds: HashMap<String, String>,
}

impl Auto {
    fn load(conn: &Connection) -> AppResult<Self> {
        let kinds = conn
            .prepare("SELECT id, kind FROM categories")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut learned = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT counterparty, amount_cents, category_id FROM transactions
             WHERE category_locked = 1 AND category_id IS NOT NULL AND counterparty IS NOT NULL AND transfer_peer_id IS NULL
             ORDER BY updated_at, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (counterparty, amount, category) = row?;
            if let Some(key) = learn_key(&counterparty, amount) {
                learned.insert(key, category);
            }
        }
        Ok(Auto { learned, kinds })
    }

    fn category(&self, c: &Candidate) -> Option<String> {
        if let Some(category) =
            learn_key(&c.counterparty, c.amount).and_then(|k| self.learned.get(&k))
        {
            return Some(category.clone());
        }
        crate::catalog::lookup(&c.counterparty, &c.purpose, |id| {
            match self.kinds.get(id).map(String::as_str) {
                Some("expense") => c.amount < 0,
                Some("income") => c.amount > 0,
                Some(_) => true,
                None => false,
            }
        })
        .map(|hit| hit.category.to_string())
    }
}

fn decide(matchers: &[Matcher], auto: &Auto, c: &Candidate) -> (Option<String>, Option<String>) {
    let mut category = c.category.clone();
    let mut contract = c.contract.clone();
    let mut category_set = c.locked;
    for m in matchers.iter().filter(|m| m.matches(c)) {
        if !category_set && m.category.is_some() {
            category = m.category.clone();
            category_set = true;
        }
        if contract.is_none() && m.contract.is_some() {
            contract = m.contract.clone();
        }
    }
    if !category_set {
        if let Some(found) = auto.category(c) {
            category = Some(found);
        }
    }
    (category, contract)
}

fn run(conn: &Connection, ids: Option<&[String]>) -> AppResult<usize> {
    let matchers = matchers(conn)?;
    let auto = Auto::load(conn)?;
    let mut changed = 0;
    for c in candidates(conn, ids)? {
        let (category, contract) = decide(&matchers, &auto, &c);
        if category != c.category || contract != c.contract {
            conn.execute(
                "UPDATE transactions SET category_id = ?2, contract_id = ?3 WHERE id = ?1",
                params![c.id, category, contract],
            )?;
            changed += 1;
        }
    }
    Ok(changed)
}

pub struct Draft<'a> {
    pub amount: i64,
    pub counterparty: Option<&'a str>,
    pub purpose: Option<&'a str>,
    pub iban: Option<&'a str>,
}

pub fn categories_for(
    conn: &Connection,
    account: &str,
    drafts: &[Draft],
) -> AppResult<Vec<Option<String>>> {
    let matchers = matchers(conn)?;
    let auto = Auto::load(conn)?;
    Ok(drafts
        .iter()
        .map(|d| {
            let c = Candidate {
                id: String::new(),
                account: account.to_string(),
                amount: d.amount,
                counterparty: d.counterparty.unwrap_or_default().to_string(),
                purpose: d.purpose.unwrap_or_default().to_string(),
                iban: d.iban.unwrap_or_default().to_string(),
                category: None,
                locked: false,
                contract: None,
            };
            decide(&matchers, &auto, &c).0
        })
        .collect())
}

pub fn apply_to(conn: &Connection, ids: &[String]) -> AppResult<usize> {
    run(conn, Some(ids))
}

pub fn learn(conn: &Connection, counterparty: Option<&str>, amount: i64) -> AppResult<usize> {
    let Some(key) = counterparty.and_then(|c| learn_key(c, amount)) else {
        return Ok(0);
    };
    let mut stmt = conn.prepare(
        "SELECT id, counterparty, amount_cents FROM transactions
         WHERE category_locked = 0 AND counterparty IS NOT NULL AND transfer_peer_id IS NULL",
    )?;
    let ids: Vec<String> = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .filter_map(Result::ok)
        .filter(|(_, c, a)| learn_key(c, *a).as_ref() == Some(&key))
        .map(|(id, _, _)| id)
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    run(conn, Some(&ids))
}

pub fn apply_rules(conn: &Connection) -> AppResult<usize> {
    let tx = conn.unchecked_transaction()?;
    let n = run(&tx, None)?;
    tx.commit()?;
    Ok(n)
}

pub fn list_rules(conn: &Connection) -> AppResult<Vec<Rule>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, enabled, match_counterparty, match_purpose, match_iban, match_account_id, direction, min_cents, max_cents,
                set_category_id, set_contract_id
         FROM rules ORDER BY sort, created_at",
    )?;
    let rules = stmt
        .query_map([], |r| {
            Ok(Rule {
                id: r.get(0)?,
                name: r.get(1)?,
                enabled: r.get(2)?,
                match_counterparty: r.get(3)?,
                match_purpose: r.get(4)?,
                match_iban: r.get(5)?,
                match_account_id: r.get(6)?,
                direction: r.get(7)?,
                min_cents: r.get(8)?,
                max_cents: r.get(9)?,
                set_category_id: r.get(10)?,
                set_contract_id: r.get(11)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rules)
}

struct Cleaned {
    name: String,
    counterparty: Option<String>,
    purpose: Option<String>,
    iban: Option<String>,
    account: Option<String>,
    direction: String,
    category: Option<String>,
    contract: Option<String>,
}

fn cleaned(input: &RuleInput, needs_action: bool) -> AppResult<Cleaned> {
    let c = Cleaned {
        name: required(&input.name, &tr!("Name", "Name"))?,
        counterparty: clean(input.match_counterparty.clone()),
        purpose: clean(input.match_purpose.clone()),
        iban: clean(input.match_iban.clone()),
        account: clean(input.match_account_id.clone()),
        direction: if matches!(input.direction.as_str(), "in" | "out") {
            input.direction.clone()
        } else {
            "any".into()
        },
        category: clean(input.set_category_id.clone()),
        contract: clean(input.set_contract_id.clone()),
    };
    let has_condition = c.counterparty.is_some()
        || c.purpose.is_some()
        || c.iban.is_some()
        || input.min_cents.is_some()
        || input.max_cents.is_some();
    if !has_condition {
        return Err(msg(tr!(
            "Add at least one condition",
            "Mindestens eine Bedingung angeben"
        )));
    }
    if needs_action && c.category.is_none() && c.contract.is_none() {
        return Err(msg(tr!(
            "Choose what the rule should set",
            "Festlegen, was die Regel setzen soll"
        )));
    }
    Ok(c)
}

pub fn save_rule(conn: &Connection, input: RuleInput) -> AppResult<String> {
    let c = cleaned(&input, true)?;
    let tx = conn.unchecked_transaction()?;
    let id = match &input.id {
        Some(id) => {
            tx.execute(
                "UPDATE rules SET name = ?2, enabled = ?3, match_counterparty = ?4, match_purpose = ?5, match_iban = ?6, match_account_id = ?7,
                     direction = ?8, min_cents = ?9, max_cents = ?10, set_category_id = ?11, set_contract_id = ?12
                 WHERE id = ?1",
                params![id, c.name, input.enabled, c.counterparty, c.purpose, c.iban, c.account, c.direction, input.min_cents, input.max_cents, c.category, c.contract],
            )?;
            id.clone()
        }
        None => {
            let id = new_id();
            tx.execute(
                "INSERT INTO rules (id, name, enabled, sort, match_counterparty, match_purpose, match_iban, match_account_id, direction, min_cents,
                     max_cents, set_category_id, set_contract_id, created_at)
                 VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(sort), 0) + 1 FROM rules), ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![id, c.name, input.enabled, c.counterparty, c.purpose, c.iban, c.account, c.direction, input.min_cents, input.max_cents, c.category, c.contract, now_ts()],
            )?;
            id
        }
    };
    tx.commit()?;
    Ok(id)
}

pub fn delete_rule(conn: &Connection, id: String) -> AppResult<()> {
    conn.execute("DELETE FROM rules WHERE id = ?1", params![id])?;
    Ok(())
}

pub fn preview_rule(conn: &Connection, input: RuleInput) -> AppResult<i64> {
    let c = cleaned(&input, false)?;
    let m = Matcher {
        counterparty: c.counterparty,
        purpose: c.purpose,
        iban: c.iban,
        account: c.account,
        direction: c.direction,
        min: input.min_cents,
        max: input.max_cents,
        amount: None,
        or_purpose: false,
        category: None,
        contract: None,
    };
    Ok(candidates(conn, None)?
        .iter()
        .filter(|cand| m.matches(cand))
        .count() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::transactions::tests::{account, input};
    use crate::transactions::{get_transaction, save_transaction};

    fn rule(counterparty: &str, category: &str) -> RuleInput {
        RuleInput {
            id: None,
            name: counterparty.into(),
            enabled: true,
            match_counterparty: Some(counterparty.into()),
            match_purpose: None,
            match_iban: None,
            match_account_id: None,
            direction: "out".into(),
            min_cents: None,
            max_cents: None,
            set_category_id: Some(category.into()),
            set_contract_id: None,
        }
    }

    #[test]
    fn new_transactions_get_category_from_rules() {
        let conn = open_in_memory();
        account(&conn, "giro");
        save_rule(&conn, rule("rewe", "groceries")).unwrap();
        let t =
            save_transaction(&conn, input("giro", "2026-02-01", -2350, "REWE Markt GmbH")).unwrap();
        assert_eq!(t.category_id.as_deref(), Some("groceries"));

        let refund =
            save_transaction(&conn, input("giro", "2026-02-02", 500, "REWE Markt GmbH")).unwrap();
        assert_eq!(refund.category_id, None);
    }

    #[test]
    fn manual_category_is_kept() {
        let conn = open_in_memory();
        account(&conn, "giro");
        save_rule(&conn, rule("rewe", "groceries")).unwrap();
        let mut t = input("giro", "2026-02-01", -2350, "REWE");
        t.category_id = Some("household".into());
        let t = save_transaction(&conn, t).unwrap();
        assert_eq!(t.category_id.as_deref(), Some("household"));
        apply_rules(&conn).unwrap();
        assert_eq!(
            get_transaction(&conn, t.id).unwrap().category_id.as_deref(),
            Some("household")
        );
    }

    #[test]
    fn apply_rules_updates_existing_and_preview_counts() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let t =
            save_transaction(&conn, input("giro", "2026-02-01", -1299, "Klangwerk AB")).unwrap();
        assert_eq!(
            preview_rule(&conn, rule("klangwerk", "streaming")).unwrap(),
            1
        );
        save_rule(&conn, rule("klangwerk", "streaming")).unwrap();
        assert_eq!(apply_rules(&conn).unwrap(), 1);
        assert_eq!(apply_rules(&conn).unwrap(), 0);
        assert_eq!(
            get_transaction(&conn, t.id).unwrap().category_id.as_deref(),
            Some("streaming")
        );
    }

    #[test]
    fn unknown_merchants_learn_from_manual_choice() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let first = save_transaction(
            &conn,
            input("giro", "2026-02-01", -890, "Café Kranich 0815"),
        )
        .unwrap();
        let second = save_transaction(
            &conn,
            input("giro", "2026-02-08", -1240, "CAFÉ KRANICH 0816"),
        )
        .unwrap();
        let income =
            save_transaction(&conn, input("giro", "2026-02-09", 500, "Café Kranich")).unwrap();
        assert_eq!(first.category_id.as_deref(), Some("dining"));
        let mut edit = input("giro", "2026-02-01", -890, "Café Kranich 0815");
        edit.id = Some(first.id.clone());
        edit.category_id = Some("hobbies".into());
        let saved = save_transaction(&conn, edit).unwrap();
        assert_eq!(saved.learned, 1);
        assert_eq!(
            get_transaction(&conn, second.id)
                .unwrap()
                .category_id
                .as_deref(),
            Some("hobbies")
        );
        assert_ne!(
            get_transaction(&conn, income.id)
                .unwrap()
                .category_id
                .as_deref(),
            Some("hobbies")
        );
        let later =
            save_transaction(&conn, input("giro", "2026-03-01", -700, "Café Kranich")).unwrap();
        assert_eq!(later.category_id.as_deref(), Some("hobbies"));
    }

    #[test]
    fn catalog_sorts_known_merchants_by_direction() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let netflix =
            save_transaction(&conn, input("giro", "2026-02-01", -1399, "NETFLIX.COM")).unwrap();
        assert_eq!(netflix.category_id.as_deref(), Some("streaming"));
        let mut salary = input("giro", "2026-02-27", 285_000, "Arbeitgeber GmbH");
        salary.purpose = Some("Gehalt Februar".into());
        assert_eq!(
            save_transaction(&conn, salary)
                .unwrap()
                .category_id
                .as_deref(),
            Some("salary")
        );
    }

    #[test]
    fn rules_need_condition_and_action() {
        let conn = open_in_memory();
        let mut r = rule("x", "streaming");
        r.match_counterparty = None;
        assert!(save_rule(&conn, r).is_err());
        let mut r = rule("x", "streaming");
        r.set_category_id = None;
        assert!(save_rule(&conn, r).is_err());
    }
}
