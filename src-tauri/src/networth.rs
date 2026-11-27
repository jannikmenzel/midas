use std::collections::HashMap;

use chrono::{Datelike, Duration, Months, NaiveDate};
use rusqlite::Connection;
use serde::Serialize;

use crate::assets::{load_trades, value_cents, Position, TradeRow};
use crate::error::AppResult;
use crate::util::{iso, parse_date, today};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Basis {
    Ledger,
    Depot,
    Valuation,
}

pub fn basis(kind: &str) -> Basis {
    match kind {
        "depot" | "crypto" => Basis::Depot,
        "loan" | "property" | "vehicle" | "other" => Basis::Valuation,
        _ => Basis::Ledger,
    }
}

pub fn group(kind: &str) -> &'static str {
    match kind {
        "checking" | "savings" | "cash" => "cash",
        "depot" | "crypto" => "investments",
        "property" | "vehicle" | "other" => "tangible",
        _ => "liabilities",
    }
}

struct AccountRow {
    id: String,
    name: String,
    kind: String,
    color: String,
    opening: i64,
    in_net_worth: bool,
}

struct Data {
    accounts: Vec<AccountRow>,
    ledger: Vec<(NaiveDate, String, i64)>,
    valuations: HashMap<String, Vec<(NaiveDate, i64)>>,
    trades: Vec<(NaiveDate, TradeRow)>,
    prices: HashMap<String, Vec<(NaiveDate, i64)>>,
}

impl Data {
    fn load(conn: &Connection) -> AppResult<Self> {
        let accounts = conn
            .prepare("SELECT id, name, kind, color, opening_balance_cents, in_net_worth FROM accounts ORDER BY sort, name")?
            .query_map([], |r| Ok(AccountRow { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, color: r.get(3)?, opening: r.get(4)?, in_net_worth: r.get(5)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        let ledger = conn
            .prepare("SELECT date, account_id, amount_cents FROM transactions ORDER BY date")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter_map(|(d, a, v)| Some((parse_date(&d)?, a, v)))
            .collect();
        let mut valuations: HashMap<String, Vec<(NaiveDate, i64)>> = HashMap::new();
        let rows = conn
            .prepare("SELECT account_id, date, value_cents FROM valuations ORDER BY date")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (account, date, value) in rows {
            if let Some(d) = parse_date(&date) {
                valuations.entry(account).or_default().push((d, value));
            }
        }
        let trades = load_trades(conn)?
            .into_iter()
            .filter_map(|t| Some((parse_date(&t.date)?, t)))
            .collect();
        let mut prices: HashMap<String, Vec<(NaiveDate, i64)>> = HashMap::new();
        let rows = conn
            .prepare("SELECT security_id, date, price_micros FROM prices ORDER BY date")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (security, date, price) in rows {
            if let Some(d) = parse_date(&date) {
                prices.entry(security).or_default().push((d, price));
            }
        }
        Ok(Self {
            accounts,
            ledger,
            valuations,
            trades,
            prices,
        })
    }

    fn first_date(&self) -> Option<NaiveDate> {
        let a = self.ledger.first().map(|l| l.0);
        let b = self.trades.first().map(|t| t.0);
        let c = self
            .valuations
            .values()
            .filter_map(|v| v.first().map(|x| x.0))
            .min();
        [a, b, c].into_iter().flatten().min()
    }

    fn at(&self, day: NaiveDate) -> Snapshot {
        let mut ledger: HashMap<&str, i64> = HashMap::new();
        for (d, account, amount) in &self.ledger {
            if *d > day {
                break;
            }
            *ledger.entry(account.as_str()).or_default() += amount;
        }
        let mut positions: HashMap<(&str, &str), Position> = HashMap::new();
        for (d, t) in &self.trades {
            if *d > day {
                break;
            }
            let _ = positions
                .entry((t.account_id.as_str(), t.security_id.as_str()))
                .or_default()
                .apply(t);
        }
        let mut securities: HashMap<&str, i64> = HashMap::new();
        let mut invested: HashMap<&str, i64> = HashMap::new();
        for ((account, security), pos) in &positions {
            let price = latest(self.prices.get(*security), day).unwrap_or(pos.last_price_micros);
            *securities.entry(account).or_default() += value_cents(pos.quantity, price);
            *invested.entry(account).or_default() += pos.cost_cents;
        }
        let accounts = self
            .accounts
            .iter()
            .map(|a| {
                let cash = a.opening + ledger.get(a.id.as_str()).copied().unwrap_or(0);
                let (cash, sec, inv) = match basis(&a.kind) {
                    Basis::Ledger => (cash, 0, 0),
                    Basis::Depot => (
                        cash,
                        securities.get(a.id.as_str()).copied().unwrap_or(0),
                        invested.get(a.id.as_str()).copied().unwrap_or(0),
                    ),
                    Basis::Valuation => {
                        let v = latest(self.valuations.get(&a.id), day).unwrap_or(0);
                        (if a.kind == "loan" { -v.abs() } else { v }, 0, 0)
                    }
                };
                AccountValue {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    kind: a.kind.clone(),
                    color: a.color.clone(),
                    in_net_worth: a.in_net_worth,
                    value_cents: cash + sec,
                    cash_cents: cash,
                    securities_cents: sec,
                    invested_cents: inv,
                }
            })
            .collect();
        Snapshot { accounts }
    }
}

fn latest(series: Option<&Vec<(NaiveDate, i64)>>, day: NaiveDate) -> Option<i64> {
    let series = series?;
    let i = series.partition_point(|(d, _)| *d <= day);
    (i > 0).then(|| series[i - 1].1)
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountValue {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub color: String,
    pub in_net_worth: bool,
    pub value_cents: i64,
    pub cash_cents: i64,
    pub securities_cents: i64,
    pub invested_cents: i64,
}

struct Snapshot {
    accounts: Vec<AccountValue>,
}

impl Snapshot {
    fn counted(&self) -> impl Iterator<Item = &AccountValue> {
        self.accounts.iter().filter(|a| a.in_net_worth)
    }

    fn total(&self) -> i64 {
        self.counted().map(|a| a.value_cents).sum()
    }
}

pub fn account_values(
    conn: &Connection,
    day: NaiveDate,
) -> AppResult<HashMap<String, AccountValue>> {
    Ok(Data::load(conn)?
        .at(day)
        .accounts
        .into_iter()
        .map(|a| (a.id.clone(), a))
        .collect())
}

#[derive(Debug, Serialize)]
pub struct Group {
    pub key: String,
    pub value_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct NetWorth {
    pub total_cents: i64,
    pub assets_cents: i64,
    pub liabilities_cents: i64,
    pub securities_cents: i64,
    pub invested_cents: i64,
    pub groups: Vec<Group>,
    pub accounts: Vec<AccountValue>,
}

pub fn net_worth_at(conn: &Connection, day: NaiveDate) -> AppResult<NetWorth> {
    let snap = Data::load(conn)?.at(day);
    let mut groups: Vec<Group> = Vec::new();
    for a in snap.counted() {
        let key = if a.value_cents < 0 {
            "liabilities"
        } else {
            group(&a.kind)
        };
        match groups.iter_mut().find(|g| g.key == key) {
            Some(g) => g.value_cents += a.value_cents,
            None => groups.push(Group {
                key: key.into(),
                value_cents: a.value_cents,
            }),
        }
    }
    let order = ["cash", "investments", "tangible", "liabilities"];
    groups.sort_by_key(|g| order.iter().position(|k| *k == g.key));
    Ok(NetWorth {
        total_cents: snap.total(),
        assets_cents: snap
            .counted()
            .filter(|a| a.value_cents > 0)
            .map(|a| a.value_cents)
            .sum(),
        liabilities_cents: snap
            .counted()
            .filter(|a| a.value_cents < 0)
            .map(|a| -a.value_cents)
            .sum(),
        securities_cents: snap.counted().map(|a| a.securities_cents).sum(),
        invested_cents: snap.counted().map(|a| a.invested_cents).sum(),
        groups,
        accounts: snap.accounts,
    })
}

pub fn net_worth(conn: &Connection) -> AppResult<NetWorth> {
    net_worth_at(conn, today())
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Point {
    pub date: String,
    pub total_cents: i64,
    pub securities_cents: i64,
    pub invested_cents: i64,
}

const MAX_POINTS: i64 = 180;

pub fn sample_dates(start: NaiveDate, end: NaiveDate) -> Vec<NaiveDate> {
    if start >= end {
        return vec![end];
    }
    let days = (end - start).num_days();
    let step = ((days + MAX_POINTS - 1) / MAX_POINTS).max(1);
    let mut out: Vec<NaiveDate> = (0..)
        .map(|i| start + Duration::days(i * step))
        .take_while(|d| *d < end)
        .collect();
    out.push(end);
    out
}

pub fn range_start(range: &str, now: NaiveDate, first: Option<NaiveDate>) -> NaiveDate {
    let back = |m: u32| now.checked_sub_months(Months::new(m)).unwrap_or(now);
    let start = match range {
        "1m" => back(1),
        "3m" => back(3),
        "6m" => back(6),
        "ytd" => NaiveDate::from_ymd_opt(now.year(), 1, 1).unwrap_or(now),
        "1y" => back(12),
        "5y" => back(60),
        _ => first.unwrap_or_else(|| back(12)),
    };
    first.map_or(start, |f| start.max(f.min(now)))
}

pub fn history_at(conn: &Connection, range: &str, now: NaiveDate) -> AppResult<Vec<Point>> {
    let data = Data::load(conn)?;
    let start = range_start(range, now, data.first_date());
    Ok(sample_dates(start, now)
        .into_iter()
        .map(|d| {
            let snap = data.at(d);
            Point {
                date: iso(d),
                total_cents: snap.total(),
                securities_cents: snap.counted().map(|a| a.securities_cents).sum(),
                invested_cents: snap.counted().map(|a| a.invested_cents).sum(),
            }
        })
        .collect())
}

pub fn net_worth_history(conn: &Connection, range: String) -> AppResult<Vec<Point>> {
    history_at(conn, &range, today())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::tests::{depot, trade};
    use crate::assets::{save_price, save_trade, save_valuation, ValuationInput};
    use crate::db::open_in_memory;
    use crate::transactions::save_transaction;
    use crate::transactions::tests::input;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn setup(conn: &Connection) {
        conn.execute("INSERT INTO accounts (id, name, kind, opening_balance_cents, created_at) VALUES ('giro', 'Giro', 'checking', 100000, '')", []).unwrap();
        conn.execute("INSERT INTO accounts (id, name, kind, created_at) VALUES ('kredit', 'Autokredit', 'loan', '')", []).unwrap();
        conn.execute("INSERT INTO accounts (id, name, kind, in_net_worth, created_at) VALUES ('kasse', 'Kasse', 'cash', 0, '')", []).unwrap();
        save_transaction(conn, input("giro", "2026-02-01", 250000, "Gehalt")).unwrap();
        save_transaction(conn, input("giro", "2026-03-01", -50000, "Miete")).unwrap();
        save_transaction(conn, input("kasse", "2026-03-01", 99999, "x")).unwrap();
        save_valuation(
            conn,
            ValuationInput {
                id: None,
                account_id: "kredit".into(),
                date: "2026-01-15".into(),
                value_cents: 800000,
                note: None,
            },
        )
        .unwrap();
        save_valuation(
            conn,
            ValuationInput {
                id: None,
                account_id: "kredit".into(),
                date: "2026-03-15".into(),
                value_cents: 700000,
                note: None,
            },
        )
        .unwrap();
        let s = depot(conn);
        save_trade(conn, trade(&s, "2026-02-10", "buy", 10.0, 100.0)).unwrap();
        save_price(conn, s, "2026-03-20".into(), 120_000_000).unwrap();
    }

    #[test]
    fn net_worth_combines_cash_depot_and_liabilities() {
        let conn = open_in_memory();
        setup(&conn);
        let nw = net_worth_at(&conn, d("2026-04-01")).unwrap();
        assert_eq!(nw.securities_cents, 120_000);
        assert_eq!(nw.invested_cents, 100_000);
        assert_eq!(nw.liabilities_cents, 700_000);
        assert_eq!(nw.total_cents, 300_000 + 120_000 - 700_000);
        let keys: Vec<&str> = nw.groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, vec!["cash", "investments", "liabilities"]);
        let kasse = nw.accounts.iter().find(|a| a.id == "kasse").unwrap();
        assert_eq!(kasse.value_cents, 99_999);
    }

    #[test]
    fn history_replays_values_over_time() {
        let conn = open_in_memory();
        setup(&conn);
        let points = history_at(&conn, "ytd", d("2026-04-01")).unwrap();
        assert_eq!(points.first().unwrap().date, "2026-01-15");
        assert_eq!(points.last().unwrap().date, "2026-04-01");
        let at = |day: &str| points.iter().find(|p| p.date == day).unwrap();
        assert_eq!(at("2026-01-20").total_cents, 100_000 - 800_000);
        assert_eq!(at("2026-02-15").securities_cents, 100_000);
        assert_eq!(at("2026-04-01").securities_cents, 120_000);
    }

    #[test]
    fn ranges_start_at_the_first_data() {
        let now = d("2026-04-01");
        let first = Some(d("2025-06-15"));
        assert_eq!(range_start("5y", now, first), d("2025-06-15"));
        assert_eq!(range_start("max", now, first), d("2025-06-15"));
        assert_eq!(range_start("6m", now, first), d("2025-10-01"));
        assert_eq!(range_start("5y", now, None), d("2021-04-01"));
    }

    #[test]
    fn sampling_is_bounded() {
        let dates = sample_dates(d("2016-01-01"), d("2026-01-01"));
        assert!(dates.len() <= MAX_POINTS as usize + 1);
        assert_eq!(*dates.last().unwrap(), d("2026-01-01"));
        assert_eq!(sample_dates(d("2026-01-01"), d("2026-01-31")).len(), 31);
    }
}
