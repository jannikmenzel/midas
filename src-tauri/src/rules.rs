use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::matching::{Booking, Fields, Pattern, Shared, CERTAIN, PLAUSIBLE};
use crate::schedule::Frequency;
use crate::util::{clean, fold, new_id, now_ts, parse_date, required};

const PIPELINE_VERSION: u32 = 7;
const PIPELINE_KEY: &str = "derived_with";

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
    pub set_name: Option<String>,
    pub set_category_id: Option<String>,
    pub origin: String,
    pub matches: i64,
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
    #[serde(default)]
    pub set_name: Option<String>,
    pub set_category_id: Option<String>,
}

struct Matcher {
    rule: Option<String>,
    counterparty: Option<String>,
    purpose: Option<String>,
    iban: Option<String>,
    account: Option<String>,
    direction: String,
    min: Option<i64>,
    max: Option<i64>,
    name: Option<String>,
    category: Option<String>,
}

struct Candidate {
    id: String,
    account: String,
    date: Option<NaiveDate>,
    amount: i64,
    counterparty: String,
    purpose: String,
    iban: String,
    creditor: String,
    mandate: String,
    category: Option<String>,
    locked: bool,
    contract: Option<String>,
    contract_locked: bool,
    name: Option<String>,
    source: Option<String>,
    rule: Option<String>,
}

impl Candidate {
    fn booking(&self, name: &str) -> Booking {
        Booking::new(Fields {
            id: &self.id,
            account: &self.account,
            date: self.date,
            amount: self.amount,
            counterparty: &self.counterparty,
            name,
            purpose: &self.purpose,
            iban: &self.iban,
            creditor: &self.creditor,
            mandate: &self.mandate,
        })
    }
}

fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

struct Hay {
    counterparty: String,
    purpose: String,
    display: String,
}

fn padded(s: &str) -> String {
    format!(" {} ", fold(s))
}

impl Hay {
    fn of(c: &Candidate, display: &str) -> Self {
        Hay {
            counterparty: padded(&c.counterparty),
            purpose: padded(&c.purpose),
            display: padded(display),
        }
    }
}

fn needle(raw: Option<String>, words: bool) -> Option<String> {
    raw.map(|n| {
        let folded = fold(&n);
        match (folded.is_empty(), words) {
            (true, _) => "\0".to_string(),
            (false, true) => format!(" {folded} "),
            (false, false) => folded,
        }
    })
}

impl Matcher {
    fn prepared(mut self) -> Self {
        self.counterparty = needle(self.counterparty, true);
        self.purpose = needle(self.purpose, false);
        self
    }

    fn matches(&self, c: &Candidate, hay: &Hay) -> bool {
        self.counterparty.as_ref().is_none_or(|n| {
            hay.counterparty.contains(n.as_str()) || hay.display.contains(n.as_str())
        }) && self
            .purpose
            .as_ref()
            .is_none_or(|n| hay.purpose.contains(n.as_str()))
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
    }
}

struct ContractPattern {
    id: String,
    pattern: Pattern,
}

fn contract_patterns(
    conn: &Connection,
    candidates: &[Candidate],
    bookings: &[Booking],
) -> AppResult<Vec<ContractPattern>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, match_counterparty, amount_cents, frequency, interval_days, first_due, account_id FROM contracts ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, Option<String>>(7)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, matcher, amount, frequency, interval, first_due, account) = row?;
        let needle = matcher.filter(|m| !m.trim().is_empty()).unwrap_or(name);
        let mut pattern = Pattern::new(
            Some(&needle),
            Some(amount),
            Frequency::parse(&frequency, interval).ok(),
            parse_date(&first_due),
            account.as_deref(),
        );
        let core = candidates
            .iter()
            .zip(bookings)
            .filter(|(c, b)| {
                let mine = c.contract.as_deref() == Some(id.as_str());
                if c.contract_locked {
                    return mine;
                }
                let certainty = pattern.certainty(b);
                certainty >= CERTAIN || (mine && certainty >= PLAUSIBLE)
            })
            .map(|(_, b)| b.clone())
            .collect();
        pattern.learn(core);
        out.push(ContractPattern { id, pattern });
    }
    Ok(out)
}

fn matchers(conn: &Connection) -> AppResult<Vec<Matcher>> {
    let mut stmt = conn.prepare(
        "SELECT id, match_counterparty, match_purpose, match_iban, match_account_id, direction, min_cents, max_cents, set_name,
                set_category_id
         FROM rules WHERE enabled = 1
         ORDER BY (match_purpose IS NOT NULL OR match_iban IS NOT NULL OR match_account_id IS NOT NULL
                   OR min_cents IS NOT NULL OR max_cents IS NOT NULL) DESC, sort, created_at",
    )?;
    let out = stmt
        .query_map([], |r| {
            Ok(Matcher {
                rule: Some(r.get(0)?),
                counterparty: r.get(1)?,
                purpose: r.get(2)?,
                iban: r.get(3)?,
                account: r.get(4)?,
                direction: r.get(5)?,
                min: r.get(6)?,
                max: r.get(7)?,
                name: r.get(8)?,
                category: r.get(9)?,
            }
            .prepared())
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

const CANDIDATES: &str = "SELECT id, account_id, date, amount_cents, COALESCE(counterparty, ''), COALESCE(purpose, ''), COALESCE(counterparty_iban, ''),
        COALESCE(creditor_id, ''), COALESCE(mandate_ref, ''), category_id, category_locked, contract_id, contract_locked, name, category_source,
        rule_id
    FROM transactions WHERE transfer_peer_id IS NULL";

fn candidates(conn: &Connection) -> AppResult<Vec<Candidate>> {
    Ok(all_candidates(conn)?.0)
}

fn all_candidates(conn: &Connection) -> AppResult<(Vec<Candidate>, Vec<Candidate>)> {
    let linked = crate::refunds::linked_positive_ids(conn)?;
    let mut stmt = conn.prepare(CANDIDATES)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Candidate {
                id: r.get(0)?,
                account: r.get(1)?,
                date: parse_date(&r.get::<_, String>(2)?),
                amount: r.get(3)?,
                counterparty: r.get(4)?,
                purpose: r.get(5)?,
                iban: r.get(6)?,
                creditor: r.get(7)?,
                mandate: r.get(8)?,
                category: r.get(9)?,
                locked: r.get(10)?,
                contract: r.get(11)?,
                contract_locked: r.get(12)?,
                name: r.get(13)?,
                source: r.get(14)?,
                rule: r.get(15)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let (refunds, rows) = rows.into_iter().partition(|c| {
        linked.contains(&c.id) || c.amount > 0 && c.category.as_deref() == Some("refunds")
    });
    Ok((rows, refunds))
}

struct Context {
    matchers: Vec<Matcher>,
    contracts: Vec<ContractPattern>,
    kinds: HashMap<String, String>,
    contract_categories: HashMap<String, Option<String>>,
    candidates: Vec<Candidate>,
    refunds: Vec<Candidate>,
    shared: Shared,
}

impl Context {
    fn load(conn: &Connection) -> AppResult<Self> {
        let kinds = conn
            .prepare("SELECT id, kind FROM categories")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let contract_categories = conn
            .prepare("SELECT id, category_id FROM contracts")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let (candidates, refunds) = all_candidates(conn)?;
        let raw: Vec<Booking> = candidates
            .iter()
            .map(|c| c.booking(c.name.as_deref().unwrap_or_default()))
            .collect();
        let shared = Shared::of(raw.iter());
        let bookings: Vec<Booking> = raw.into_iter().map(|b| b.without(&shared)).collect();
        Ok(Context {
            matchers: matchers(conn)?,
            contracts: contract_patterns(conn, &candidates, &bookings)?,
            kinds,
            contract_categories,
            candidates,
            refunds,
            shared,
        })
    }

    fn fits(&self, category: &str, amount: i64) -> bool {
        match self.kinds.get(category).map(String::as_str) {
            Some("expense") => amount < 0,
            Some("income") => amount > 0,
            Some(_) => true,
            None => false,
        }
    }

    fn best_contract(&self, b: &Booking) -> Option<String> {
        let hits: Vec<&str> = self
            .contracts
            .iter()
            .filter_map(|c| c.pattern.hit(b))
            .collect();
        self.contracts
            .iter()
            .map(|c| {
                let specific = c.pattern.hit(b).map_or(0, str::len);
                (specific, c.pattern.certainty_beside(b, &hits), c)
            })
            .filter(|(_, certainty, _)| *certainty >= CERTAIN)
            .max_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(_, _, c)| c.id.clone())
    }
}

#[derive(Debug, PartialEq)]
struct Decision {
    name: Option<String>,
    category: Option<String>,
    contract: Option<String>,
    source: Option<&'static str>,
    rule: Option<String>,
}

struct Naming<'a> {
    suggested: Option<String>,
    hits: Vec<&'a Matcher>,
    name: Option<String>,
}

impl Naming<'_> {
    fn named(&self) -> Option<&Matcher> {
        self.hits.iter().copied().find(|m| m.name.is_some())
    }
}

fn naming<'a>(matchers: &'a [Matcher], c: &Candidate) -> Naming<'a> {
    let suggested = crate::names::suggest(&c.counterparty, &c.purpose);
    let display = suggested.as_deref().unwrap_or("");
    let hay = Hay::of(c, display);
    let hits: Vec<&Matcher> = matchers.iter().filter(|m| m.matches(c, &hay)).collect();
    let merchant = crate::catalog::lookup(display, "", |_| true).filter(|h| !h.keyword);
    let name = hits
        .iter()
        .find_map(|m| m.name.clone())
        .or_else(|| merchant.map(|h| h.name.to_string()))
        .or(suggested.clone())
        .or_else(|| c.name.clone());
    Naming {
        suggested,
        hits,
        name,
    }
}

fn decide(ctx: &Context, c: &Candidate) -> Decision {
    let naming = naming(&ctx.matchers, c);
    let display = naming.suggested.as_deref().unwrap_or("");
    let hits = &naming.hits;
    let named = naming.named();
    let name = naming.name.clone();
    let contract = if c.contract_locked {
        c.contract.clone()
    } else {
        ctx.best_contract(
            &c.booking(name.as_deref().unwrap_or_default())
                .without(&ctx.shared),
        )
    };
    if c.locked {
        return Decision {
            name,
            category: c.category.clone(),
            contract,
            source: c.category.as_ref().map(|_| "manual"),
            rule: None,
        };
    }
    let fits =
        |category: &Option<String>| category.as_ref().is_some_and(|id| ctx.fits(id, c.amount));
    let ruled = hits.iter().find(|m| m.rule.is_some() && fits(&m.category));
    let (category, source, rule) = if let Some(m) = ruled {
        (m.category.clone(), Some("rule"), m.rule.clone())
    } else if let Some(category) = contract
        .as_ref()
        .and_then(|id| ctx.contract_categories.get(id).cloned().flatten())
        .filter(|id| ctx.fits(id, c.amount))
    {
        (Some(category), Some("contract"), None)
    } else {
        let text = if display.is_empty() {
            &c.counterparty
        } else {
            display
        };
        match crate::catalog::lookup(text, &c.purpose, |id| ctx.fits(id, c.amount)) {
            Some(hit) => (
                Some(hit.category.to_string()),
                Some(if hit.keyword { "keyword" } else { "merchant" }),
                None,
            ),
            None => (None, None, None),
        }
    };
    Decision {
        name,
        category,
        contract,
        source,
        rule: rule.or_else(|| named.and_then(|m| m.rule.clone())),
    }
}

fn run(conn: &Connection, ids: Option<&[String]>) -> AppResult<usize> {
    if ids.is_none() {
        conn.execute(
            "UPDATE transactions SET rule_id = NULL,
                 category_source = CASE WHEN category_locked = 1 THEN 'manual' ELSE 'transfer' END
             WHERE transfer_peer_id IS NOT NULL
               AND coalesce(category_source, '') <> CASE WHEN category_locked = 1 THEN 'manual' ELSE 'transfer' END",
            [],
        )?;
        conn.execute(
            "UPDATE transactions SET contract_id = NULL
             WHERE transfer_peer_id IS NOT NULL AND contract_id IS NOT NULL AND contract_locked = 0",
            [],
        )?;
    }
    let ctx = Context::load(conn)?;
    let wanted: Option<HashSet<&str>> = ids.map(|ids| ids.iter().map(String::as_str).collect());
    let mut changed = 0;
    for c in ctx
        .candidates
        .iter()
        .filter(|c| wanted.as_ref().is_none_or(|w| w.contains(c.id.as_str())))
    {
        let d = decide(&ctx, c);
        let category_changed = d.category != c.category || d.contract != c.contract;
        if category_changed
            || d.name != c.name
            || d.source.map(str::to_string) != c.source
            || d.rule != c.rule
        {
            conn.execute(
                "UPDATE transactions SET name = ?2, category_id = ?3, contract_id = ?4, category_source = ?5, rule_id = ?6 WHERE id = ?1",
                params![c.id, d.name, d.category, d.contract, d.source, d.rule],
            )?;
            if category_changed {
                changed += 1;
            }
        }
    }
    for c in ctx
        .refunds
        .iter()
        .filter(|c| wanted.as_ref().is_none_or(|w| w.contains(c.id.as_str())))
    {
        let name = naming(&ctx.matchers, c).name;
        if name != c.name {
            conn.execute(
                "UPDATE transactions SET name = ?2 WHERE id = ?1",
                params![c.id, name],
            )?;
        }
    }
    Ok(changed)
}

fn naming_rule(conn: &Connection, id: &str) -> AppResult<Option<String>> {
    let matchers = matchers(conn)?;
    let (candidates, refunds) = all_candidates(conn)?;
    Ok(candidates
        .iter()
        .chain(&refunds)
        .find(|c| c.id == id)
        .and_then(|c| naming(&matchers, c).named().and_then(|m| m.rule.clone())))
}

pub fn unname(conn: &Connection, id: &str) -> AppResult<()> {
    match naming_rule(conn, id)? {
        Some(rule) => conn.execute(
            "UPDATE rules SET set_name = NULL WHERE id = ?1",
            params![rule],
        )?,
        None => conn.execute(
            "UPDATE transactions SET name = NULL WHERE id = ?1",
            params![id],
        )?,
    };
    Ok(())
}

fn payments(conn: &Connection, id: &str) -> AppResult<usize> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM transactions WHERE contract_id = ?1",
        params![id],
        |r| r.get::<_, i64>(0).map(|n| n as usize),
    )?)
}

pub fn link_contract(conn: &Connection, id: &str) -> AppResult<usize> {
    let before = payments(conn, id)?;
    run(conn, None)?;
    Ok(payments(conn, id)?.saturating_sub(before))
}

pub struct Draft<'a> {
    pub date: NaiveDate,
    pub amount: i64,
    pub counterparty: Option<&'a str>,
    pub purpose: Option<&'a str>,
    pub iban: Option<&'a str>,
    pub creditor: Option<&'a str>,
    pub mandate: Option<&'a str>,
}

#[derive(Debug, Serialize)]
pub struct DraftDecision {
    pub name: Option<String>,
    pub category_id: Option<String>,
    pub category_source: Option<String>,
}

pub fn categories_for(
    conn: &Connection,
    account: &str,
    drafts: &[Draft],
) -> AppResult<Vec<DraftDecision>> {
    let ctx = Context::load(conn)?;
    Ok(drafts
        .iter()
        .map(|d| {
            let c = Candidate {
                id: String::new(),
                account: account.to_string(),
                date: Some(d.date),
                amount: d.amount,
                counterparty: d.counterparty.unwrap_or_default().to_string(),
                purpose: d.purpose.unwrap_or_default().to_string(),
                iban: d.iban.unwrap_or_default().to_string(),
                creditor: d.creditor.unwrap_or_default().to_string(),
                mandate: d.mandate.unwrap_or_default().to_string(),
                category: None,
                locked: false,
                contract: None,
                contract_locked: false,
                name: None,
                source: None,
                rule: None,
            };
            let decided = decide(&ctx, &c);
            DraftDecision {
                name: decided.name,
                category_id: decided.category,
                category_source: decided.source.map(str::to_string),
            }
        })
        .collect())
}

pub fn apply_to(conn: &Connection, ids: &[String]) -> AppResult<usize> {
    run(conn, Some(ids))
}

pub fn reapply(conn: &Connection) -> AppResult<usize> {
    run(conn, None)
}

pub fn apply_rules(conn: &Connection) -> AppResult<usize> {
    let tx = conn.unchecked_transaction()?;
    let n = run(&tx, None)?;
    tx.commit()?;
    Ok(n)
}

fn pipeline_stamp() -> String {
    let mut hash = Sha256::new();
    hash.update(PIPELINE_VERSION.to_le_bytes());
    hash.update(include_str!("../data/merchants.csv"));
    hash.update(include_str!("../data/keywords.csv"));
    hash.finalize()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn refresh_if_stale(conn: &Connection) -> AppResult<bool> {
    let stamp = pipeline_stamp();
    let previous = crate::settings::get(conn, PIPELINE_KEY)?;
    if previous.as_deref() == Some(stamp.as_str()) {
        return Ok(false);
    }
    if previous.is_some() {
        crate::db::backup_before_migration(conn)?;
    }
    let tx = conn.unchecked_transaction()?;
    run(&tx, None)?;
    crate::settings::set(&tx, PIPELINE_KEY, &stamp)?;
    tx.commit()?;
    Ok(true)
}

fn direction_of(amount: i64) -> &'static str {
    if amount < 0 {
        "out"
    } else {
        "in"
    }
}

fn plain_rule(
    conn: &Connection,
    text: &str,
    direction: &str,
) -> AppResult<Option<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, origin, match_counterparty FROM rules
         WHERE direction = ?1 AND match_purpose IS NULL AND match_iban IS NULL AND match_account_id IS NULL
           AND min_cents IS NULL AND max_cents IS NULL AND match_counterparty IS NOT NULL",
    )?;
    let wanted = fold(text);
    let found = stmt
        .query_map(params![direction], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .filter_map(Result::ok)
        .find(|(_, _, pattern)| fold(pattern) == wanted)
        .map(|(id, origin, _)| (id, origin));
    Ok(found)
}

pub struct Decided<'a> {
    pub text: &'a str,
    pub direction: &'a str,
    pub name: Option<&'a str>,
    pub category: Option<&'a str>,
    pub origin: &'a str,
}

pub fn remember(conn: &Connection, d: Decided) -> AppResult<String> {
    let text = d.text.trim();
    if text.is_empty() {
        return Err(msg(tr!("Nothing to match", "Nichts zum Wiedererkennen")));
    }
    let name = d
        .name
        .map(str::trim)
        .filter(|n| !n.is_empty() && fold(n) != fold(text));
    match plain_rule(conn, text, d.direction)? {
        Some((id, origin)) => {
            let keep = if origin == "manual" {
                "manual"
            } else {
                d.origin
            };
            conn.execute(
                "UPDATE rules SET set_name = coalesce(?2, set_name), set_category_id = coalesce(?3, set_category_id), origin = ?4
                 WHERE id = ?1",
                params![id, name, d.category, keep],
            )?;
            Ok(id)
        }
        None => {
            let id = new_id();
            conn.execute(
                "INSERT INTO rules (id, name, enabled, sort, match_counterparty, direction, set_name, set_category_id, origin, created_at)
                 VALUES (?1, ?2, 1, (SELECT COALESCE(MAX(sort), 0) + 1 FROM rules), ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, name.unwrap_or(text), text, d.direction, name, d.category, d.origin, now_ts()],
            )?;
            Ok(id)
        }
    }
}

pub fn remember_purpose(
    conn: &Connection,
    purpose: &str,
    direction: &str,
    name: Option<&str>,
    category: Option<&str>,
) -> AppResult<String> {
    let wanted = fold(purpose);
    if wanted.is_empty() {
        return Err(msg(tr!("Nothing to match", "Nichts zum Wiedererkennen")));
    }
    let name = name.map(str::trim).filter(|n| !n.is_empty());
    let existing: Option<String> = conn
        .prepare(
            "SELECT id, match_purpose FROM rules WHERE direction = ?1 AND match_counterparty IS NULL AND match_iban IS NULL
               AND match_account_id IS NULL AND min_cents IS NULL AND max_cents IS NULL AND match_purpose IS NOT NULL",
        )?
        .query_map(params![direction], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .filter_map(Result::ok)
        .find(|(_, p)| fold(p) == wanted)
        .map(|(id, _)| id);
    if let Some(id) = existing {
        conn.execute(
            "UPDATE rules SET set_name = coalesce(?2, set_name), set_category_id = coalesce(?3, set_category_id) WHERE id = ?1",
            params![id, name, category],
        )?;
        return Ok(id);
    }
    let id = new_id();
    conn.execute(
        "INSERT INTO rules (id, name, enabled, sort, match_purpose, direction, set_name, set_category_id, origin, created_at)
         VALUES (?1, ?2, 1, (SELECT COALESCE(MAX(sort), 0) + 1 FROM rules), ?3, ?4, ?5, ?6, 'review', ?7)",
        params![id, name.unwrap_or(purpose), purpose, direction, name, category, now_ts()],
    )?;
    Ok(id)
}

pub fn teach(conn: &Connection, id: &str) -> AppResult<bool> {
    type Row = (String, String, i64, Option<String>, Option<String>);
    let found: Option<Row> = conn
        .query_row(
            "SELECT coalesce(counterparty, ''), coalesce(purpose, ''), amount_cents, category_id, rule_id
             FROM transactions WHERE id = ?1 AND transfer_peer_id IS NULL",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((counterparty, purpose, amount, Some(category), rule)) = found else {
        return Ok(false);
    };
    let plain = |rule: &str| -> AppResult<bool> {
        Ok(conn
            .query_row(
                "SELECT 1 FROM rules WHERE id = ?1 AND match_counterparty IS NOT NULL AND match_purpose IS NULL AND match_iban IS NULL
                   AND match_account_id IS NULL AND min_cents IS NULL AND max_cents IS NULL",
                params![rule],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    };
    if let Some(rule) = rule.filter(|r| plain(r).unwrap_or(false)) {
        conn.execute(
            "UPDATE rules SET set_category_id = ?2 WHERE id = ?1",
            params![rule, category],
        )?;
        return Ok(true);
    }
    let Some(text) = crate::names::suggest(&counterparty, &purpose) else {
        return Ok(false);
    };
    remember(
        conn,
        Decided {
            text: &text,
            direction: direction_of(amount),
            name: None,
            category: Some(&category),
            origin: "learned",
        },
    )?;
    Ok(true)
}

pub fn rename(conn: &Connection, id: &str, name: &str) -> AppResult<()> {
    if let Some(rule) = naming_rule(conn, id)? {
        conn.execute(
            "UPDATE rules SET set_name = ?2 WHERE id = ?1",
            params![rule, name],
        )?;
        return Ok(());
    }
    let (counterparty, purpose, amount): (String, String, i64) = conn.query_row(
        "SELECT coalesce(counterparty, ''), coalesce(purpose, ''), amount_cents FROM transactions WHERE id = ?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let direction = direction_of(amount);
    let Some(text) = crate::names::suggest(&counterparty, &purpose) else {
        if fold(&purpose).is_empty() {
            conn.execute(
                "UPDATE transactions SET name = ?2 WHERE id = ?1",
                params![id, name],
            )?;
        } else {
            remember_purpose(conn, &purpose, direction, Some(name), None)?;
        }
        return Ok(());
    };
    if fold(name) == fold(&text) {
        if let Some((rule, _)) = plain_rule(conn, &text, direction)? {
            conn.execute(
                "UPDATE rules SET set_name = NULL WHERE id = ?1",
                params![rule],
            )?;
        }
        return Ok(());
    }
    remember(
        conn,
        Decided {
            text: &text,
            direction,
            name: Some(name),
            category: None,
            origin: "rename",
        },
    )?;
    Ok(())
}

pub fn learned_to_rules(conn: &Connection) -> AppResult<()> {
    type Group = (String, Vec<String>);
    let mut groups: HashMap<(String, &'static str), Group> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT coalesce(counterparty, ''), coalesce(purpose, ''), amount_cents, category_id FROM transactions
         WHERE category_locked = 1 AND category_id IS NOT NULL AND transfer_peer_id IS NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    for row in rows {
        let (counterparty, purpose, amount, category) = row?;
        let Some(name) = crate::names::suggest(&counterparty, &purpose) else {
            continue;
        };
        let key = crate::names::key(&name);
        if key.is_empty() {
            continue;
        }
        groups
            .entry((key, direction_of(amount)))
            .or_insert_with(|| (name.clone(), Vec::new()))
            .1
            .push(category);
    }
    let ctx = Context::load(conn)?;
    let mut keys: Vec<_> = groups.into_iter().collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0));
    for ((_, direction), (name, categories)) in keys {
        let first = &categories[0];
        if categories.iter().any(|c| c != first) {
            continue;
        }
        let sign = if direction == "out" { -1 } else { 1 };
        let known = crate::catalog::lookup(&name, "", |id| ctx.fits(id, sign))
            .is_some_and(|h| h.category == first && !h.keyword);
        if known {
            continue;
        }
        remember(
            conn,
            Decided {
                text: &name,
                direction,
                name: None,
                category: Some(first),
                origin: "learned",
            },
        )?;
    }
    run(conn, None)?;
    Ok(())
}

pub fn list_rules(conn: &Connection) -> AppResult<Vec<Rule>> {
    let mut stmt = conn.prepare(
        "SELECT r.id, r.name, r.enabled, r.match_counterparty, r.match_purpose, r.match_iban, r.match_account_id, r.direction, r.min_cents,
                r.max_cents, r.set_name, r.set_category_id, r.origin,
                (SELECT COUNT(*) FROM transactions t WHERE t.rule_id = r.id)
         FROM rules r
         ORDER BY (r.match_purpose IS NOT NULL OR r.match_iban IS NOT NULL OR r.match_account_id IS NOT NULL
                   OR r.min_cents IS NOT NULL OR r.max_cents IS NOT NULL) DESC, r.sort, r.created_at",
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
                set_name: r.get(10)?,
                set_category_id: r.get(11)?,
                origin: r.get(12)?,
                matches: r.get(13)?,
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
    set_name: Option<String>,
    category: Option<String>,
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
        set_name: clean(input.set_name.clone()),
        category: clean(input.set_category_id.clone()),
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
    if needs_action && c.category.is_none() && c.set_name.is_none() {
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
                     direction = ?8, min_cents = ?9, max_cents = ?10, set_name = ?11, set_category_id = ?12, origin = 'manual'
                 WHERE id = ?1",
                params![id, c.name, input.enabled, c.counterparty, c.purpose, c.iban, c.account, c.direction, input.min_cents, input.max_cents, c.set_name, c.category],
            )?;
            id.clone()
        }
        None => {
            let id = new_id();
            tx.execute(
                "INSERT INTO rules (id, name, enabled, sort, match_counterparty, match_purpose, match_iban, match_account_id, direction, min_cents,
                     max_cents, set_name, set_category_id, origin, created_at)
                 VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(sort), 0) + 1 FROM rules), ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'manual', ?13)",
                params![id, c.name, input.enabled, c.counterparty, c.purpose, c.iban, c.account, c.direction, input.min_cents, input.max_cents, c.set_name, c.category, now_ts()],
            )?;
            id
        }
    };
    tx.commit()?;
    Ok(id)
}

pub fn delete_rule(conn: &Connection, id: String) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM rules WHERE id = ?1", params![id])?;
    run(&tx, None)?;
    tx.commit()?;
    Ok(())
}

pub fn preview_rule(conn: &Connection, input: RuleInput) -> AppResult<i64> {
    let c = cleaned(&input, false)?;
    let m = Matcher {
        rule: None,
        counterparty: c.counterparty,
        purpose: c.purpose,
        iban: c.iban,
        account: c.account,
        direction: c.direction,
        min: input.min_cents,
        max: input.max_cents,
        name: None,
        category: None,
    }
    .prepared();
    Ok(candidates(conn)?
        .iter()
        .filter(|cand| m.matches(cand, &Hay::of(cand, cand.name.as_deref().unwrap_or(""))))
        .count() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::{save_contract, tests::input as contract_input};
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
            set_name: None,
            set_category_id: Some(category.into()),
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
    fn a_rule_that_only_renames_counts_its_matches() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut r = rule("kiosk sonne", "groceries");
        r.set_name = Some("Sonnenkiosk".into());
        r.set_category_id = None;
        let id = save_rule(&conn, r).unwrap();
        let t = save_transaction(&conn, input("giro", "2026-02-01", -350, "KIOSK SONNE")).unwrap();
        assert_eq!(t.name.as_deref(), Some("Sonnenkiosk"));
        assert_eq!(list_rules(&conn).unwrap()[0].matches, 1);
        assert_eq!(source_of(&conn, &t.id).2.as_deref(), Some(id.as_str()));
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

    fn source_of(conn: &Connection, id: &str) -> (Option<String>, Option<String>, Option<String>) {
        conn.query_row(
            "SELECT name, category_source, rule_id FROM transactions WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    }

    #[test]
    fn bookings_get_a_clean_name_and_the_source_of_their_category() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let shop = save_transaction(
            &conn,
            input(
                "giro",
                "2026-02-01",
                -350,
                "4711 BEISPIEL BACKSTUBE//BERLIN/DE",
            ),
        )
        .unwrap();
        assert_eq!(shop.name.as_deref(), Some("Beispiel Backstube"));
        assert_eq!(shop.category_source, None);
        let rewe =
            save_transaction(&conn, input("giro", "2026-02-01", -2350, "REWE MARKT GMBH")).unwrap();
        assert_eq!(rewe.name.as_deref(), Some("REWE"));
        assert_eq!(rewe.category_source.as_deref(), Some("merchant"));
        let cafe =
            save_transaction(&conn, input("giro", "2026-02-02", -420, "Pizzeria Nord")).unwrap();
        assert_eq!(cafe.category_source.as_deref(), Some("keyword"));
        let id = save_rule(&conn, rule("backstube", "dining")).unwrap();
        apply_rules(&conn).unwrap();
        assert_eq!(
            source_of(&conn, &shop.id),
            (
                Some("Beispiel Backstube".into()),
                Some("rule".into()),
                Some(id.clone())
            )
        );
        assert_eq!(list_rules(&conn).unwrap()[0].matches, 1);
        delete_rule(&conn, id).unwrap();
        assert_eq!(
            source_of(&conn, &shop.id).1,
            None,
            "deleting the rule takes its category back"
        );
    }

    #[test]
    fn rules_can_rename_and_specific_rules_come_first() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let small = save_transaction(
            &conn,
            input("giro", "2026-02-01", -500, "BEISPIEL VERSAND EU"),
        )
        .unwrap();
        let big = save_transaction(
            &conn,
            input("giro", "2026-02-02", -25_000, "BEISPIEL VERSAND EU"),
        )
        .unwrap();
        let mut plain = rule("beispiel versand", "online-shopping");
        plain.set_name = Some("Beispiel".into());
        save_rule(&conn, plain).unwrap();
        let mut costly = rule("beispiel versand", "electronics");
        costly.min_cents = Some(10_000);
        save_rule(&conn, costly).unwrap();
        apply_rules(&conn).unwrap();
        let small = get_transaction(&conn, small.id).unwrap();
        let big = get_transaction(&conn, big.id).unwrap();
        assert_eq!(small.name.as_deref(), Some("Beispiel"));
        assert_eq!(small.category_id.as_deref(), Some("online-shopping"));
        assert_eq!(
            big.category_id.as_deref(),
            Some("electronics"),
            "the rule with a condition wins"
        );
        assert_eq!(
            big.name.as_deref(),
            Some("Beispiel"),
            "the name comes from the rule that sets one"
        );
    }

    #[test]
    fn learning_creates_a_visible_rule_that_outlives_the_booking() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut first = input("giro", "2026-02-01", -890, "Laden Am Eck 0815");
        first.category_id = Some("hobbies".into());
        let first = save_transaction(&conn, first).unwrap();
        let rules = list_rules(&conn).unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(
            (
                rules[0].origin.as_str(),
                rules[0].set_category_id.as_deref()
            ),
            ("learned", Some("hobbies"))
        );
        crate::transactions::delete_transactions(&conn, vec![first.id]).unwrap();
        let later = save_transaction(
            &conn,
            input("giro", "2026-03-01", -700, "LADEN AM ECK 0816"),
        )
        .unwrap();
        assert_eq!(later.category_id.as_deref(), Some("hobbies"));
        assert_eq!(later.category_source.as_deref(), Some("rule"));
        let mut again = input("giro", "2026-03-02", -100, "Laden am Eck");
        again.category_id = Some("household".into());
        save_transaction(&conn, again).unwrap();
        let rules = list_rules(&conn).unwrap();
        assert_eq!(
            rules.len(),
            1,
            "the same rule is updated, not a second one added"
        );
        assert_eq!(rules[0].set_category_id.as_deref(), Some("household"));
    }

    #[test]
    fn locked_categories_become_rules_once() {
        let conn = open_in_memory();
        account(&conn, "giro");
        for (date, cents, name, category) in [
            ("2026-01-01", -500, "Kiosk Sonne", "dining"),
            ("2026-01-08", -600, "KIOSK SONNE 12", "dining"),
            ("2026-01-02", -900, "Laden Mond", "hobbies"),
            ("2026-01-09", -900, "Laden Mond", "household"),
            ("2026-01-03", -1299, "NETFLIX.COM", "streaming"),
        ] {
            conn.execute(
                "INSERT INTO transactions (id, account_id, date, amount_cents, counterparty, category_id, category_locked, created_at, updated_at)
                 VALUES (?1, 'giro', ?2, ?3, ?4, ?5, 1, '', '')",
                params![crate::util::new_id(), date, cents, name, category],
            )
            .unwrap();
        }
        learned_to_rules(&conn).unwrap();
        let rules = list_rules(&conn).unwrap();
        let names: Vec<&str> = rules
            .iter()
            .map(|r| r.match_counterparty.as_deref().unwrap())
            .collect();
        assert_eq!(
            names,
            vec!["Kiosk Sonne"],
            "mixed categories and known merchants stay without a rule"
        );
        assert_eq!(rules[0].origin, "learned");
    }

    #[test]
    fn derived_data_is_refreshed_once_per_pipeline() {
        let conn = open_in_memory();
        account(&conn, "giro");
        conn.execute(
            "INSERT INTO transactions (id, account_id, date, amount_cents, counterparty, created_at, updated_at)
             VALUES ('t', 'giro', '2026-01-01', -1299, 'NETFLIX.COM', '', '')",
            [],
        )
        .unwrap();
        conn.execute("DELETE FROM settings WHERE key = ?1", [PIPELINE_KEY])
            .unwrap();
        assert!(refresh_if_stale(&conn).unwrap());
        assert_eq!(source_of(&conn, "t").1.as_deref(), Some("merchant"));
        assert!(!refresh_if_stale(&conn).unwrap());
    }

    #[test]
    fn names_match_as_whole_words_but_purposes_as_text() {
        let conn = open_in_memory();
        account(&conn, "giro");
        save_rule(&conn, rule("dm", "personal-care")).unwrap();
        let admin = save_transaction(
            &conn,
            input("giro", "2026-02-01", -900, "ADMINISTRATION SERVICES"),
        )
        .unwrap();
        assert_ne!(admin.category_id.as_deref(), Some("personal-care"));
        let shop =
            save_transaction(&conn, input("giro", "2026-02-01", -900, "DM Filiale 12")).unwrap();
        assert_eq!(shop.category_id.as_deref(), Some("personal-care"));
        let mut by_purpose = rule("x", "fees");
        by_purpose.match_counterparty = None;
        by_purpose.match_purpose = Some("00042-7".into());
        save_rule(&conn, by_purpose).unwrap();
        let mut fee = input("giro", "2026-02-02", -2000, "Kasse");
        fee.purpose = Some("900000042-7 Beitrag".into());
        assert_eq!(
            save_transaction(&conn, fee).unwrap().category_id.as_deref(),
            Some("fees")
        );
    }

    #[test]
    fn changing_a_renamed_booking_updates_its_rule() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut renamed = rule("kiosk sonne", "dining");
        renamed.set_name = Some("Sonnenkiosk".into());
        save_rule(&conn, renamed).unwrap();
        let t =
            save_transaction(&conn, input("giro", "2026-02-01", -450, "KIOSK SONNE 12")).unwrap();
        assert_eq!(t.name.as_deref(), Some("Sonnenkiosk"));
        let mut edit = input("giro", "2026-02-01", -450, "KIOSK SONNE 12");
        edit.id = Some(t.id);
        edit.category_id = Some("hobbies".into());
        save_transaction(&conn, edit).unwrap();
        let rules = list_rules(&conn).unwrap();
        assert_eq!(rules.len(), 1, "no second rule for the shown name");
        assert_eq!(rules[0].set_category_id.as_deref(), Some("hobbies"));
        let next =
            save_transaction(&conn, input("giro", "2026-03-01", -500, "KIOSK SONNE 13")).unwrap();
        assert_eq!(next.category_id.as_deref(), Some("hobbies"));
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

    #[test]
    fn a_contract_does_not_assign_a_category_for_the_wrong_direction() {
        let conn = open_in_memory();
        account(&conn, "giro");
        let mut c = contract_input("Hochschule Nord", 30000, "monthly", "2026-01-01");
        c.category_id = Some("education".into());
        c.match_counterparty = Some("Hochschule Nord".into());
        let id = save_contract(&conn, c).unwrap();

        let t =
            save_transaction(&conn, input("giro", "2026-03-01", 30000, "Hochschule Nord")).unwrap();
        assert_eq!(t.contract_id.as_deref(), Some(id.as_str()));
        assert_ne!(t.category_id.as_deref(), Some("education"));
    }
}
