use std::time::Duration;

use chrono::{DateTime, NaiveDate};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;

use crate::db::AppState;
use crate::error::{msg, AppResult};
use crate::i18n::tr;
use crate::settings;
use crate::util::{iso, now_ts};

pub trait QuoteProvider {
    fn name(&self) -> &'static str;
    fn resolve(&self, isin: &str, currency: &str) -> AppResult<Option<String>>;
    fn history(&self, symbol: &str, range: &str) -> AppResult<Chart>;
}

#[derive(Debug, PartialEq)]
pub struct Chart {
    pub currency: String,
    pub closes: Vec<(NaiveDate, i64)>,
}

pub struct Yahoo {
    agent: ureq::Agent,
}

impl Yahoo {
    pub fn new() -> Self {
        Self {
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(15))
                .user_agent("Mozilla/5.0 (compatible; Midas)")
                .build(),
        }
    }

    fn get(&self, url: &str) -> AppResult<Value> {
        let body = self
            .agent
            .get(url)
            .call()
            .map_err(|e| {
                msg(tr!(
                    "Price service not reachable: {e}",
                    "Kursdienst nicht erreichbar: {e}"
                ))
            })?
            .into_string()?;
        Ok(serde_json::from_str(&body)?)
    }
}

impl QuoteProvider for Yahoo {
    fn name(&self) -> &'static str {
        "yahoo"
    }

    fn resolve(&self, isin: &str, currency: &str) -> AppResult<Option<String>> {
        let json = self.get(&format!("https://query1.finance.yahoo.com/v1/finance/search?q={isin}&quotesCount=10&newsCount=0"))?;
        Ok(pick_symbol(&json, currency))
    }

    fn history(&self, symbol: &str, range: &str) -> AppResult<Chart> {
        if !crate::assets::valid_symbol(symbol) {
            return Err(msg(tr!(
                "The ticker {symbol} is not valid",
                "Das Kürzel {symbol} ist ungültig"
            )));
        }
        let json = self.get(&format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?range={range}&interval=1d"
        ))?;
        parse_chart(&json)
            .ok_or_else(|| msg(tr!("No prices for {symbol}", "Keine Kurse für {symbol}")))
    }
}

const EUR_SUFFIXES: &[&str] = &[
    ".DE", ".F", ".SG", ".MU", ".BE", ".DU", ".HM", ".HA", ".PA", ".MI", ".VI", ".AS",
];

pub fn pick_symbol(json: &Value, currency: &str) -> Option<String> {
    let symbols: Vec<&str> = json
        .get("quotes")?
        .as_array()?
        .iter()
        .filter_map(|q| q.get("symbol")?.as_str())
        .filter(|s| crate::assets::valid_symbol(s))
        .collect();
    let preferred = match currency {
        "EUR" => EUR_SUFFIXES
            .iter()
            .find_map(|suf| symbols.iter().find(|s| s.ends_with(suf))),
        "USD" => symbols.iter().find(|s| !s.contains('.')),
        "GBP" => symbols.iter().find(|s| s.ends_with(".L")),
        "CHF" => symbols.iter().find(|s| s.ends_with(".SW")),
        _ => None,
    };
    preferred.or(symbols.first()).map(|s| s.to_string())
}

pub fn parse_chart(json: &Value) -> Option<Chart> {
    let result = json.get("chart")?.get("result")?.get(0)?;
    let mut currency = result.get("meta")?.get("currency")?.as_str()?.to_string();
    let scale = if currency == "GBp" || currency == "GBX" {
        currency = "GBP".into();
        0.01
    } else {
        1.0
    };
    let stamps = result.get("timestamp")?.as_array()?;
    let closes = result
        .get("indicators")?
        .get("quote")?
        .get(0)?
        .get("close")?
        .as_array()?;
    let mut out: Vec<(NaiveDate, i64)> = Vec::new();
    for (t, c) in stamps.iter().zip(closes.iter()) {
        let (Some(t), Some(c)) = (t.as_i64(), c.as_f64()) else {
            continue;
        };
        let Some(day) = DateTime::from_timestamp(t, 0).map(|d| d.date_naive()) else {
            continue;
        };
        let micros = (c * scale * 1_000_000.0).round() as i64;
        if micros <= 0 {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.0 == day => last.1 = micros,
            _ => out.push((day, micros)),
        }
    }
    (!out.is_empty()).then_some(Chart {
        currency,
        closes: out,
    })
}

struct Target {
    id: String,
    name: String,
    isin: Option<String>,
    symbol: Option<String>,
    currency: String,
    has_prices: bool,
}

fn targets(conn: &Connection) -> AppResult<Vec<Target>> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.name, s.isin, s.symbol, s.currency, EXISTS (SELECT 1 FROM prices p WHERE p.security_id = s.id)
         FROM securities s WHERE EXISTS (SELECT 1 FROM trades t WHERE t.security_id = s.id)",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Target {
            id: r.get(0)?,
            name: r.get(1)?,
            isin: r.get(2)?,
            symbol: r.get(3)?,
            currency: r.get(4)?,
            has_prices: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Debug, Serialize, PartialEq)]
pub struct QuoteRefresh {
    pub updated: usize,
    pub prices: usize,
    pub failed: Vec<String>,
}

enum Fetched {
    Ok {
        id: String,
        symbol: Option<String>,
        closes: Vec<(NaiveDate, i64)>,
    },
    Failed(String),
}

fn fetch(provider: &dyn QuoteProvider, t: &Target) -> Fetched {
    let symbol = match (&t.symbol, &t.isin) {
        (Some(s), _) => Ok(Some(s.clone())),
        (None, Some(isin)) => provider.resolve(isin, &t.currency),
        (None, None) => Ok(None),
    };
    let Ok(Some(symbol)) = symbol else {
        return Fetched::Failed(t.name.clone());
    };
    let range = if t.has_prices { "1mo" } else { "1y" };
    let closes = match provider.history(&symbol, range) {
        Ok(chart) if chart.currency == t.currency => Some(chart.closes),
        Ok(chart) => {
            let fx = provider.history(&format!("{}{}=X", chart.currency, t.currency), range);
            match fx.ok().and_then(|fx| convert(&chart.closes, &fx.closes)) {
                Some(closes) => Some(closes),
                None => {
                    return Fetched::Failed(tr!(
                        "{} (quoted in {})",
                        "{} (notiert in {})",
                        t.name,
                        chart.currency
                    ))
                }
            }
        }
        Err(_) => None,
    };
    match closes {
        Some(closes) => Fetched::Ok {
            id: t.id.clone(),
            symbol: t.symbol.is_none().then_some(symbol),
            closes,
        },
        None => Fetched::Failed(t.name.clone()),
    }
}

pub fn convert(
    closes: &[(NaiveDate, i64)],
    rates: &[(NaiveDate, i64)],
) -> Option<Vec<(NaiveDate, i64)>> {
    let first = rates.first()?.1;
    Some(
        closes
            .iter()
            .map(|(day, price)| {
                let rate = rates
                    .iter()
                    .take_while(|(d, _)| d <= day)
                    .last()
                    .map_or(first, |(_, r)| *r);
                (*day, (*price as i128 * rate as i128 / 1_000_000) as i64)
            })
            .collect(),
    )
}

fn store(conn: &Connection, provider: &str, fetched: Vec<Fetched>) -> AppResult<QuoteRefresh> {
    let tx = conn.unchecked_transaction()?;
    let mut result = QuoteRefresh {
        updated: 0,
        prices: 0,
        failed: Vec::new(),
    };
    for f in fetched {
        match f {
            Fetched::Ok { id, symbol, closes } => {
                if let Some(symbol) = symbol {
                    tx.execute(
                        "UPDATE securities SET symbol = ?2 WHERE id = ?1 AND symbol IS NULL",
                        params![id, symbol],
                    )?;
                }
                for (day, price) in closes {
                    tx.execute(
                        "INSERT INTO prices (security_id, date, price_micros, source) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(security_id, date) DO UPDATE SET price_micros = excluded.price_micros, source = excluded.source
                         WHERE prices.source <> 'manual'",
                        params![id, iso(day), price, provider],
                    )?;
                    result.prices += 1;
                }
                result.updated += 1;
            }
            Fetched::Failed(name) => result.failed.push(name),
        }
    }
    settings::set(&tx, "quotes_refreshed_at", &now_ts())?;
    tx.commit()?;
    Ok(result)
}

pub fn refresh_with(state: &AppState, provider: &dyn QuoteProvider) -> AppResult<QuoteRefresh> {
    let list = {
        let conn = state.conn()?;
        if !settings::get_settings(&conn)?.quotes_enabled {
            return Err(msg(tr!(
                "The price service is turned off in the settings",
                "Der Kursdienst ist in den Einstellungen aus"
            )));
        }
        targets(&conn)?
    };
    let fetched: Vec<Fetched> = list.iter().map(|t| fetch(provider, t)).collect();
    let conn = state.conn()?;
    store(&conn, provider.name(), fetched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use serde_json::json;
    use std::cell::RefCell;

    #[test]
    fn picks_a_symbol_in_the_right_currency() {
        let json = json!({ "quotes": [{ "symbol": "IWDA.AS" }, { "symbol": "EUNL.DE" }, { "symbol": "SWDA.L" }] });
        assert_eq!(pick_symbol(&json, "EUR").as_deref(), Some("EUNL.DE"));
        assert_eq!(pick_symbol(&json, "GBP").as_deref(), Some("SWDA.L"));
        assert_eq!(pick_symbol(&json!({ "quotes": [] }), "EUR"), None);
    }

    #[test]
    fn converts_foreign_closes_with_the_rate_of_that_day() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        let closes = [
            (day(18), 100_000_000),
            (day(19), 110_000_000),
            (day(21), 120_000_000),
        ];
        let rates = [(day(19), 900_000), (day(20), 800_000)];
        assert_eq!(
            convert(&closes, &rates),
            Some(vec![
                (day(18), 90_000_000),
                (day(19), 99_000_000),
                (day(21), 96_000_000)
            ])
        );
        assert_eq!(convert(&closes, &[]), None);
    }

    #[test]
    fn parses_daily_closes_and_skips_gaps() {
        let json = json!({ "chart": { "result": [{
            "meta": { "currency": "EUR" },
            "timestamp": [1763625600, 1763712000, 1763798400],
            "indicators": { "quote": [{ "close": [101.5, null, 102.25] }] }
        }] } });
        let chart = parse_chart(&json).unwrap();
        assert_eq!(chart.currency, "EUR");
        assert_eq!(chart.closes.len(), 2);
        assert_eq!(chart.closes[1].1, 102_250_000);
        assert!(parse_chart(&json!({ "chart": { "result": null } })).is_none());
    }

    #[test]
    fn pence_are_converted() {
        let json = json!({ "chart": { "result": [{ "meta": { "currency": "GBp" }, "timestamp": [1763625600], "indicators": { "quote": [{ "close": [250.0] }] } }] } });
        assert_eq!(
            parse_chart(&json).unwrap(),
            Chart {
                currency: "GBP".into(),
                closes: vec![(NaiveDate::from_ymd_opt(2025, 11, 20).unwrap(), 2_500_000)]
            }
        );
    }

    struct Fake {
        calls: RefCell<Vec<String>>,
    }

    impl QuoteProvider for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn resolve(&self, isin: &str, _: &str) -> AppResult<Option<String>> {
            self.calls.borrow_mut().push(isin.into());
            Ok(Some("EUNL.DE".into()))
        }
        fn history(&self, symbol: &str, range: &str) -> AppResult<Chart> {
            self.calls.borrow_mut().push(format!("{symbol}:{range}"));
            Ok(Chart {
                currency: "EUR".into(),
                closes: vec![(NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(), 99_000_000)],
            })
        }
    }

    #[test]
    fn refresh_requires_opt_in_and_keeps_manual_prices() {
        let conn = open_in_memory();
        let s = crate::assets::tests::depot(&conn);
        crate::assets::save_trade(
            &conn,
            crate::assets::tests::trade(&s, "2026-01-10", "buy", 1.0, 100.0),
        )
        .unwrap();
        crate::assets::save_price(&conn, s.clone(), "2026-11-20".into(), 98_000_000).unwrap();
        let state = AppState::new(conn, std::env::temp_dir());
        let fake = Fake {
            calls: RefCell::new(Vec::new()),
        };
        assert!(refresh_with(&state, &fake).is_err());
        assert!(fake.calls.borrow().is_empty());

        settings::set(&state.conn().unwrap(), "quotes_enabled", "1").unwrap();
        let r = refresh_with(&state, &fake).unwrap();
        assert_eq!((r.updated, r.failed.len()), (1, 0));
        assert_eq!(
            *fake.calls.borrow(),
            vec!["IE00B4L5Y983".to_string(), "EUNL.DE:1mo".to_string()]
        );
        let conn = state.conn().unwrap();
        assert_eq!(
            crate::assets::list_prices(&conn, s.clone()).unwrap()[0].price_micros,
            98_000_000
        );
        let symbol: Option<String> = conn
            .query_row(
                "SELECT symbol FROM securities WHERE id = ?1",
                params![s],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(symbol.as_deref(), Some("EUNL.DE"));
    }
}
