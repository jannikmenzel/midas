use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Duration, Months, NaiveDate};
use rusqlite::Connection;
use serde::Serialize;

use crate::assets::{load_trades, value_cents, Position, TradeRow};
use crate::benchmarks;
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
    ledger: Vec<(NaiveDate, String, i64, bool)>,
    valuations: HashMap<String, Vec<(NaiveDate, i64)>>,
    trades: Vec<(NaiveDate, TradeRow)>,
    prices: HashMap<String, Vec<(NaiveDate, i64)>>,
    history: History,
}

impl Data {
    fn load(conn: &Connection) -> AppResult<Self> {
        let accounts = conn
            .prepare("SELECT id, name, kind, color, opening_balance_cents, in_net_worth FROM accounts ORDER BY sort, name")?
            .query_map([], |r| Ok(AccountRow { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, color: r.get(3)?, opening: r.get(4)?, in_net_worth: r.get(5)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        let ledger = conn
            .prepare(
                "SELECT t.date, t.account_id, t.amount_cents, coalesce(c.kind = 'income', 0)
                 FROM transactions t LEFT JOIN categories c ON c.id = t.category_id ORDER BY t.date",
            )?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter_map(|(d, a, v, income)| Some((parse_date(&d)?, a, v, income)))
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
            history: load_history(conn)?,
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
        for (d, account, amount, _) in &self.ledger {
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
                    Basis::Depot => match self.synced_value(&a.id, day) {
                        Some((value, contribution)) => (0, value, contribution),
                        None => (
                            cash,
                            securities.get(a.id.as_str()).copied().unwrap_or(0),
                            invested.get(a.id.as_str()).copied().unwrap_or(0),
                        ),
                    },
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

    fn synced_value(&self, account: &str, day: NaiveDate) -> Option<(i64, i64)> {
        let series = self.history.get(account)?;
        if series.last()?.0 < day {
            return None;
        }
        let i = series.partition_point(|(d, _, _)| *d <= day);
        (i > 0).then(|| (series[i - 1].1, series[i - 1].2))
    }

    fn brokerage(&self) -> Vec<&str> {
        self.accounts
            .iter()
            .filter(|a| a.in_net_worth && basis(&a.kind) == Basis::Depot)
            .map(|a| a.id.as_str())
            .collect()
    }

    fn values_of(&self, day: NaiveDate, ids: &HashSet<&str>) -> i64 {
        self.at(day)
            .accounts
            .iter()
            .filter(|a| ids.contains(a.id.as_str()))
            .map(|a| a.value_cents)
            .sum()
    }

    fn flows_of(&self, ids: &HashSet<&str>) -> BTreeMap<NaiveDate, (i64, i64)> {
        let mut out: BTreeMap<NaiveDate, (i64, i64)> = BTreeMap::new();
        let mut add = |day: NaiveDate, inflow: i64, outflow: i64| {
            let e = out.entry(day).or_default();
            e.0 += inflow;
            e.1 += outflow;
        };
        for (d, account, amount, income) in &self.ledger {
            if !income && ids.contains(account.as_str()) {
                add(*d, (*amount).max(0), (-*amount).max(0));
            }
        }
        for (d, t) in &self.trades {
            if !ids.contains(t.account_id.as_str()) {
                continue;
            }
            match t.kind.as_str() {
                "buy" => add(
                    *d,
                    value_cents(t.quantity, t.price_micros) + t.fees_cents,
                    0,
                ),
                "sell" => add(
                    *d,
                    0,
                    value_cents(t.quantity, t.price_micros) - t.fees_cents - t.taxes_cents,
                ),
                "dividend" => add(*d, 0, t.amount_cents - t.taxes_cents - t.fees_cents),
                _ => {}
            }
        }
        out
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

#[derive(Debug, Serialize, PartialEq)]
pub struct ReturnPoint {
    pub date: String,
    pub value_cents: i64,
    pub return_pct: f64,
    pub benchmark_pct: Option<f64>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Benchmark {
    pub key: String,
    pub name: String,
    pub return_pct: Option<f64>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Performance {
    pub value_cents: i64,
    pub gain_cents: i64,
    pub flows_cents: i64,
    pub return_pct: f64,
    pub benchmark: Option<Benchmark>,
    pub points: Vec<ReturnPoint>,
}

type History = HashMap<String, Vec<(NaiveDate, i64, i64)>>;

fn load_history(conn: &Connection) -> AppResult<History> {
    let mut out: History = HashMap::new();
    let rows = conn
        .prepare("SELECT account_id, date, value_cents, contribution_cents FROM account_history ORDER BY date")?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (account, date, value, contribution) in rows {
        if let Some(d) = parse_date(&date) {
            out.entry(account)
                .or_default()
                .push((d, value, contribution));
        }
    }
    Ok(out)
}

fn history_value(series: &[(NaiveDate, i64, i64)], day: NaiveDate) -> i64 {
    let i = series.partition_point(|(d, _, _)| *d <= day);
    if i > 0 {
        series[i - 1].1
    } else {
        0
    }
}

pub fn performance_at(conn: &Connection, range: &str, now: NaiveDate) -> AppResult<Performance> {
    let data = Data::load(conn)?;
    let mut history = data.history.clone();
    let ids = data.brokerage();
    history.retain(|id, _| ids.contains(&id.as_str()));
    let replay: HashSet<&str> = ids
        .iter()
        .copied()
        .filter(|id| !history.contains_key(*id))
        .collect();

    let mut flows = data.flows_of(&replay);
    for series in history.values() {
        let mut before = 0;
        for (d, _, contribution) in series {
            let delta = contribution - before;
            before = *contribution;
            let e = flows.entry(*d).or_default();
            e.0 += delta.max(0);
            e.1 += (-delta).max(0);
        }
    }
    let first_history = history
        .values()
        .filter_map(|s| s.first().map(|x| x.0))
        .min();
    let first_flow = flows
        .iter()
        .find(|(_, (i, o))| *i != 0 || *o != 0)
        .map(|(d, _)| *d);
    let first = [first_history, first_flow].into_iter().flatten().min();
    let value = |day: NaiveDate| {
        let replayed = if replay.is_empty() {
            0
        } else {
            data.values_of(day, &replay)
        };
        replayed + history.values().map(|s| history_value(s, day)).sum::<i64>()
    };

    let benchmark = benchmarks::selected(conn)?;
    let series = match benchmark {
        Some(def) => benchmarks::values(conn, def.key)?,
        None => Vec::new(),
    };
    let Some(first) = first.filter(|d| *d <= now) else {
        return Ok(Performance {
            value_cents: value(now),
            gain_cents: 0,
            flows_cents: 0,
            return_pct: 0.0,
            benchmark: benchmark.map(|def| Benchmark {
                key: def.key.into(),
                name: def.name.into(),
                return_pct: None,
            }),
            points: Vec::new(),
        });
    };
    let start = range_start(range, now, Some(first));
    let samples: HashSet<NaiveDate> = sample_dates(start, now).into_iter().collect();

    let base = latest(Some(&series), start)
        .map(|p| (start, p))
        .or(series.first().copied())
        .filter(|(_, p)| *p > 0);
    let bench = |day: NaiveDate| {
        let (from, p0) = base?;
        let p = latest(Some(&series), day).filter(|_| day >= from)?;
        Some((p as f64 / p0 as f64 - 1.0) * 100.0)
    };

    let first_value = value(start);
    let mut prev = first_value;
    let mut growth = 1.0_f64;
    let mut net = 0;
    let mut points = vec![ReturnPoint {
        date: iso(start),
        value_cents: prev,
        return_pct: 0.0,
        benchmark_pct: bench(start),
    }];
    let mut day = start;
    while day < now {
        day += Duration::days(1);
        let current = value(day);
        let (inflow, outflow) = flows.get(&day).copied().unwrap_or_default();
        let invested = prev + inflow;
        if invested > 0 {
            growth *= (current + outflow) as f64 / invested as f64;
        }
        net += inflow - outflow;
        prev = current;
        if samples.contains(&day) {
            points.push(ReturnPoint {
                date: iso(day),
                value_cents: current,
                return_pct: (growth - 1.0) * 100.0,
                benchmark_pct: bench(day),
            });
        }
    }
    Ok(Performance {
        value_cents: prev,
        gain_cents: prev - first_value - net,
        flows_cents: net,
        return_pct: (growth - 1.0) * 100.0,
        benchmark: benchmark.map(|def| Benchmark {
            key: def.key.into(),
            name: def.name.into(),
            return_pct: points.last().and_then(|p| p.benchmark_pct),
        }),
        points,
    })
}

pub fn brokerage_performance(conn: &Connection, range: String) -> AppResult<Performance> {
    performance_at(conn, &range, today())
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
    fn brokerage_return_leaves_out_deposits() {
        let conn = open_in_memory();
        let s = depot(&conn);
        save_trade(&conn, trade(&s, "2026-02-10", "buy", 10.0, 100.0)).unwrap();
        save_price(&conn, s.clone(), "2026-02-28".into(), 110_000_000).unwrap();
        save_trade(&conn, trade(&s, "2026-03-01", "buy", 10.0, 110.0)).unwrap();
        save_price(&conn, s.clone(), "2026-03-01".into(), 110_000_000).unwrap();
        save_price(&conn, s.clone(), "2026-04-01".into(), 121_000_000).unwrap();
        conn.execute_batch(
            "INSERT INTO benchmark_values (benchmark, date, value_micros) VALUES
               ('msci_world', '2026-02-01', 50000000), ('msci_world', '2026-04-01', 55000000);",
        )
        .unwrap();
        crate::benchmarks::set_benchmark(&conn, Some("msci_world".into())).unwrap();

        let p = performance_at(&conn, "max", d("2026-04-01")).unwrap();
        assert_eq!(p.points.first().unwrap().date, "2026-02-10");
        assert!((p.return_pct - 21.0).abs() < 1e-9, "{}", p.return_pct);
        assert_eq!(p.value_cents, 242_000);
        assert_eq!(p.flows_cents, 110_000);
        assert_eq!(p.gain_cents, 32_000);
        let b = p.benchmark.unwrap();
        assert_eq!(b.name, "MSCI World");
        assert!((b.return_pct.unwrap() - 10.0).abs() < 1e-9);

        crate::benchmarks::set_benchmark(&conn, None).unwrap();
        assert!(performance_at(&conn, "max", d("2026-04-01"))
            .unwrap()
            .benchmark
            .is_none());
    }

    #[test]
    fn wealthfolio_history_replaces_the_replay_of_that_depot() {
        let conn = open_in_memory();
        let s = depot(&conn);
        save_trade(&conn, trade(&s, "2026-02-01", "buy", 1.0, 999.0)).unwrap();
        conn.execute_batch(
            "INSERT INTO account_history (account_id, date, value_cents, contribution_cents) VALUES
               ('depot', '2026-03-01', 100000, 100000),
               ('depot', '2026-03-02', 110000, 100000),
               ('depot', '2026-03-03', 220000, 210000),
               ('depot', '2026-03-04', 231000, 210000),
               ('depot', '2026-03-05', 121000, 100000);",
        )
        .unwrap();
        let p = performance_at(&conn, "max", d("2026-03-05")).unwrap();
        assert_eq!(p.points.first().unwrap().date, "2026-03-01");
        assert!((p.return_pct - 15.5).abs() < 1e-9, "{}", p.return_pct);
        assert_eq!(p.value_cents, 121_000);
        assert_eq!(p.gain_cents, 21_000);
    }

    #[test]
    fn brokerage_counts_interest_but_not_deposits_or_other_accounts() {
        let conn = open_in_memory();
        setup(&conn);
        conn.execute("INSERT INTO accounts (id, name, kind, created_at) VALUES ('zins', 'Zinsdepot', 'depot', '')", []).unwrap();
        save_transaction(&conn, input("zins", "2026-01-01", 100_000, "Einzahlung")).unwrap();
        let mut interest = input("zins", "2026-02-01", 1_000, "Zinsen");
        interest.category_id = Some("investment-income".into());
        save_transaction(&conn, interest).unwrap();
        save_transaction(&conn, input("zins", "2026-02-02", -50_000, "Auszahlung")).unwrap();
        let p = performance_at(&conn, "max", d("2026-02-05")).unwrap();
        assert!((p.return_pct - 1.0).abs() < 1e-9, "{}", p.return_pct);
        assert_eq!(p.gain_cents, 1_000);
        assert_eq!(p.value_cents, 51_000);
    }

    #[test]
    fn wealthfolio_history_drives_the_depot_in_net_worth() {
        let conn = open_in_memory();
        setup(&conn);
        conn.execute_batch(
            "INSERT INTO account_history (account_id, date, value_cents, contribution_cents) VALUES
               ('depot', '2026-02-10', 100000, 100000),
               ('depot', '2026-03-01', 104000, 100000),
               ('depot', '2026-03-31', 111000, 100000);",
        )
        .unwrap();
        let points = history_at(&conn, "ytd", d("2026-04-01")).unwrap();
        let at = |day: &str| points.iter().find(|p| p.date == day).unwrap();
        assert_eq!(at("2026-03-01").securities_cents, 104_000);
        assert_eq!(at("2026-03-15").securities_cents, 104_000);
        assert_eq!(at("2026-03-31").securities_cents, 111_000);
        assert_eq!(at("2026-03-31").invested_cents, 100_000);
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
