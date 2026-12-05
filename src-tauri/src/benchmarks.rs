use std::time::Duration;

use chrono::NaiveDate;
use rusqlite::{params, Connection};
use serde_json::Value;

use crate::db::AppState;
use crate::error::{msg, AppError, AppResult};
use crate::i18n::tr;
use crate::quotes::{QuoteProvider, Yahoo};
use crate::settings;
use crate::util::{iso, today};

pub const KEY: &str = "benchmark";
const REFRESHED_KEY: &str = "benchmark_refreshed_on";
const SHORT_RANGE_DAYS: i64 = 80;

pub enum Source {
    Yahoo(&'static str),
    Eurostat,
}

pub struct Definition {
    pub key: &'static str,
    pub name: &'static str,
    pub source: Source,
}

pub const ALL: &[Definition] = &[
    Definition {
        key: "msci_world",
        name: "MSCI World",
        source: Source::Yahoo("EUNL.DE"),
    },
    Definition {
        key: "msci_acwi",
        name: "MSCI ACWI",
        source: Source::Yahoo("IUSQ.DE"),
    },
    Definition {
        key: "msci_acwi_imi",
        name: "MSCI ACWI IMI",
        source: Source::Yahoo("SPYI.DE"),
    },
    Definition {
        key: "sp500",
        name: "S&P 500",
        source: Source::Yahoo("SXR8.DE"),
    },
    Definition {
        key: "inflation",
        name: "Inflation",
        source: Source::Eurostat,
    },
];

const EUROSTAT: &str = "https://ec.europa.eu/eurostat/api/dissemination/statistics/1.0/data/prc_hicp_minr?format=JSON&geo=DE&coicop18=TOTAL&unit=I25&sinceTimePeriod=2000-01";

pub fn find(key: &str) -> Option<&'static Definition> {
    ALL.iter().find(|d| d.key == key)
}

pub fn selected(conn: &Connection) -> AppResult<Option<&'static Definition>> {
    Ok(settings::get(conn, KEY)?.and_then(|k| find(&k)))
}

pub fn set_benchmark(conn: &Connection, key: Option<String>) -> AppResult<()> {
    match key {
        Some(key) => {
            if find(&key).is_none() {
                return Err(msg(tr!(
                    "Unknown benchmark {key}",
                    "Unbekannter Vergleichswert {key}"
                )));
            }
            settings::set(conn, KEY, &key)?;
        }
        None => {
            conn.execute("DELETE FROM settings WHERE key = ?1", params![KEY])?;
        }
    }
    conn.execute(
        "DELETE FROM settings WHERE key = ?1",
        params![REFRESHED_KEY],
    )?;
    Ok(())
}

pub fn values(conn: &Connection, key: &str) -> AppResult<Vec<(NaiveDate, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT date, value_micros FROM benchmark_values WHERE benchmark = ?1 ORDER BY date",
    )?;
    let rows = stmt
        .query_map(params![key], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(d, v)| Some((crate::util::parse_date(&d)?, v)))
        .collect())
}

pub fn parse_eurostat(json: &Value) -> Option<Vec<(NaiveDate, i64)>> {
    let index = json
        .pointer("/dimension/time/category/index")?
        .as_object()?;
    let values = json.get("value")?.as_object()?;
    let mut out: Vec<(NaiveDate, i64)> = index
        .iter()
        .filter_map(|(month, i)| {
            let day = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").ok()?;
            let v = values.get(&i.as_u64()?.to_string())?.as_f64()?;
            Some((day, (v * 1_000_000.0).round() as i64))
        })
        .collect();
    out.sort();
    Some(out)
}

fn eurostat() -> AppResult<Vec<(NaiveDate, i64)>> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .user_agent("Midas")
        .build();
    let body = agent
        .get(EUROSTAT)
        .call()
        .map_err(|e| {
            msg(tr!(
                "Eurostat not reachable: {e}",
                "Eurostat nicht erreichbar: {e}"
            ))
        })?
        .into_string()?;
    parse_eurostat(&serde_json::from_str(&body)?).ok_or_else(|| {
        msg(tr!(
            "Eurostat sent no inflation data",
            "Eurostat hat keine Inflationsdaten geliefert"
        ))
    })
}

fn history_range(last: Option<NaiveDate>, today: NaiveDate) -> &'static str {
    match last {
        Some(last) if today - last <= chrono::Duration::days(SHORT_RANGE_DAYS) => "3mo",
        _ => "10y",
    }
}

fn store(conn: &Connection, key: &str, values: &[(NaiveDate, i64)]) -> AppResult<()> {
    let tx = conn.unchecked_transaction()?;
    for (day, v) in values {
        tx.execute(
            "INSERT INTO benchmark_values (benchmark, date, value_micros) VALUES (?1, ?2, ?3)
             ON CONFLICT(benchmark, date) DO UPDATE SET value_micros = excluded.value_micros",
            params![key, iso(*day), v],
        )?;
    }
    settings::set(&tx, REFRESHED_KEY, &iso(today()))?;
    tx.commit()?;
    Ok(())
}

pub fn refresh_with(
    state: &AppState,
    provider: &dyn QuoteProvider,
    force: bool,
) -> AppResult<bool> {
    let (def, last) = {
        let conn = state.conn()?;
        let Some(def) = selected(&conn)? else {
            return Ok(false);
        };
        let fresh = settings::get(&conn, REFRESHED_KEY)?.as_deref() == Some(iso(today()).as_str());
        if fresh && !force {
            return Ok(false);
        }
        if matches!(def.source, Source::Yahoo(_)) && !settings::get_settings(&conn)?.quotes_enabled
        {
            return Err(msg(tr!(
                "Turn on the price service in the settings to load the comparison",
                "Schalte in den Einstellungen den Kursdienst ein, um den Vergleich zu laden"
            )));
        }
        let last: Option<String> = conn.query_row(
            "SELECT max(date) FROM benchmark_values WHERE benchmark = ?1",
            params![def.key],
            |r| r.get(0),
        )?;
        (def, last.as_deref().and_then(crate::util::parse_date))
    };
    let values = match def.source {
        Source::Yahoo(symbol) => {
            provider
                .history(symbol, history_range(last, today()))?
                .closes
        }
        Source::Eurostat => eurostat()?,
    };
    store(&*state.conn()?, def.key, &values)?;
    Ok(true)
}

#[tauri::command]
pub async fn refresh_benchmark(app: tauri::AppHandle, force: bool) -> AppResult<bool> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        refresh_with(&app.state::<AppState>(), &Yahoo::new(), force)
    })
    .await
    .map_err(|e| AppError::Msg(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::quotes::Chart;
    use serde_json::json;
    use std::cell::RefCell;

    struct Fake {
        calls: RefCell<Vec<String>>,
    }

    impl QuoteProvider for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn resolve(&self, _: &str, _: &str) -> AppResult<Option<String>> {
            Ok(None)
        }
        fn history(&self, symbol: &str, range: &str) -> AppResult<Chart> {
            self.calls.borrow_mut().push(format!("{symbol}:{range}"));
            Ok(Chart {
                currency: "EUR".into(),
                closes: vec![(today() - chrono::Duration::days(1), 99_000_000)],
            })
        }
    }

    #[test]
    fn a_long_pause_loads_the_full_history_again() {
        let day = |s: &str| crate::util::parse_date(s).unwrap();
        let now = day("2026-12-02");
        assert_eq!(history_range(None, now), "10y");
        assert_eq!(history_range(Some(day("2026-11-20")), now), "3mo");
        assert_eq!(history_range(Some(day("2026-09-13")), now), "3mo");
        assert_eq!(history_range(Some(day("2026-09-12")), now), "10y");
    }

    #[test]
    fn eurostat_months_become_values() {
        let json = json!({
            "value": { "0": 100.56, "1": 100.94 },
            "dimension": { "time": { "category": { "index": { "2026-02": 1, "2026-01": 0 } } } }
        });
        assert_eq!(
            parse_eurostat(&json).unwrap(),
            vec![
                (NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), 100_560_000),
                (NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(), 100_940_000)
            ]
        );
        assert!(parse_eurostat(&json!({})).is_none());
    }

    #[test]
    fn refresh_loads_the_selected_index_once_a_day() {
        let conn = open_in_memory();
        assert!(set_benchmark(&conn, Some("nope".into())).is_err());
        set_benchmark(&conn, Some("msci_world".into())).unwrap();
        let state = AppState::new(conn, std::env::temp_dir());
        let fake = Fake {
            calls: RefCell::new(Vec::new()),
        };
        assert!(refresh_with(&state, &fake, false).is_err());
        settings::set(&state.conn().unwrap(), "quotes_enabled", "1").unwrap();
        assert!(refresh_with(&state, &fake, false).unwrap());
        assert!(!refresh_with(&state, &fake, false).unwrap());
        assert!(refresh_with(&state, &fake, true).unwrap());
        assert_eq!(*fake.calls.borrow(), vec!["EUNL.DE:10y", "EUNL.DE:3mo"]);
        assert_eq!(
            values(&state.conn().unwrap(), "msci_world").unwrap().len(),
            1
        );
    }
}
