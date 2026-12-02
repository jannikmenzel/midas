use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Local, NaiveDate};
use serde::Serialize;
use serde_json::Value;

use crate::assets::{valid_isin, QTY};
use crate::depot_import::{SecurityRef, SyncedTrade};
use crate::i18n::tr;
use crate::import::{Parsed, RawTransaction};

#[derive(Debug, Clone, Serialize)]
pub struct WealthfolioAccount {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub currency: String,
    pub group: Option<String>,
}

pub fn accounts_of(value: &Value) -> Vec<WealthfolioAccount> {
    value
        .get("accounts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| {
            Some(WealthfolioAccount {
                id: a.get("id")?.as_str()?.to_string(),
                name: a.get("name")?.as_str()?.to_string(),
                kind: a
                    .get("accountType")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                currency: a
                    .get("currency")
                    .and_then(Value::as_str)
                    .unwrap_or("EUR")
                    .to_string(),
                group: a.get("group").and_then(Value::as_str).map(str::to_string),
            })
        })
        .collect()
}

fn security_kind(instrument: &str) -> &'static str {
    match instrument.to_uppercase().as_str() {
        "EQUITY" | "STOCK" => "stock",
        "ETF" => "etf",
        "FUND" | "MUTUAL_FUND" | "MUTUALFUND" => "fund",
        "BOND" | "FIXED_INCOME" => "bond",
        "CRYPTO" | "CRYPTOCURRENCY" => "crypto",
        "COMMODITY" | "METAL" => "commodity",
        _ => "other",
    }
}

pub fn security_of(value: &Value) -> Option<SecurityRef> {
    let a = value.get("asset")?;
    let text = |k: &str| {
        a.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    Some(SecurityRef {
        name: text("name").or_else(|| text("symbol"))?,
        isin: text("isin")
            .map(|i| i.to_uppercase().replace(' ', ""))
            .filter(|i| valid_isin(i)),
        symbol: a
            .pointer("/providerSymbols/YAHOO")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        kind: security_kind(&text("instrumentType").unwrap_or_default()),
    })
}

fn scaled(value: Option<f64>, factor: f64) -> i64 {
    value
        .map(|v| (v.abs() * factor).round() as i64)
        .unwrap_or(0)
}

fn day_of(raw: &str) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Local).date_naive())
        .ok()
        .or_else(|| NaiveDate::parse_from_str(raw.get(..10)?, "%Y-%m-%d").ok())
}

fn posted(a: &Value) -> bool {
    a.get("status")
        .and_then(Value::as_str)
        .is_none_or(|s| s.eq_ignore_ascii_case("POSTED"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub asset_id: String,
    pub trade: SyncedTrade,
}

pub fn orders(activities: &[Value]) -> (Vec<Order>, usize) {
    let mut out = Vec::new();
    let mut skipped = 0;
    for a in activities {
        let text = |k: &str| a.get(k).and_then(Value::as_str);
        let number = |k: &str| a.get(k).and_then(Value::as_f64);
        let (Some(id), Some(asset_id), Some(date), true) = (
            text("id"),
            text("assetId"),
            text("date").and_then(day_of),
            posted(a),
        ) else {
            skipped += 1;
            continue;
        };
        let quantity = scaled(number("quantity"), QTY as f64);
        let amount = scaled(number("amount"), 100.0);
        let base = |kind: &'static str| SyncedTrade {
            external_id: id.to_string(),
            security: SecurityRef {
                name: String::new(),
                isin: None,
                symbol: None,
                kind: "other",
            },
            date,
            kind,
            quantity,
            price_micros: scaled(number("unitPrice"), 1_000_000.0),
            amount_cents: 0,
            fees_cents: scaled(number("fee"), 100.0),
            taxes_cents: 0,
        };
        let trade = match text("activityType").unwrap_or_default() {
            "BUY" | "TRANSFER_IN" if quantity > 0 => Some(base("buy")),
            "SELL" | "TRANSFER_OUT" if quantity > 0 => Some(base("sell")),
            "DIVIDEND" if amount > 0 => Some(SyncedTrade {
                quantity: 0,
                price_micros: 0,
                amount_cents: amount,
                ..base("dividend")
            }),
            "SPLIT" if number("amount").unwrap_or(0.0) > 0.0 => Some(SyncedTrade {
                quantity: scaled(number("amount"), QTY as f64),
                price_micros: 0,
                fees_cents: 0,
                ..base("split")
            }),
            _ => None,
        };
        match trade {
            Some(trade) => out.push(Order {
                asset_id: asset_id.to_string(),
                trade,
            }),
            None => skipped += 1,
        }
    }
    (out, skipped)
}

pub fn with_securities(
    orders: Vec<Order>,
    securities: &HashMap<String, SecurityRef>,
) -> (Vec<SyncedTrade>, HashSet<String>) {
    let mut trades = Vec::new();
    let mut unknown = HashSet::new();
    for order in orders {
        match securities.get(&order.asset_id) {
            Some(security) => trades.push(SyncedTrade {
                security: security.clone(),
                ..order.trade
            }),
            None => {
                unknown.insert(order.trade.external_id);
            }
        }
    }
    (trades, unknown)
}

fn cash_label(kind: &str) -> Option<(i64, String)> {
    Some(match kind {
        "DEPOSIT" => (1, tr!("Deposit", "Einzahlung")),
        "TRANSFER_IN" => (1, tr!("Transfer", "Übertrag")),
        "INTEREST" => (1, tr!("Interest", "Zinsen")),
        "DIVIDEND" => (1, tr!("Dividend", "Dividende")),
        "CREDIT" => (1, tr!("Credit", "Gutschrift")),
        "WITHDRAWAL" => (-1, tr!("Withdrawal", "Auszahlung")),
        "TRANSFER_OUT" => (-1, tr!("Transfer", "Übertrag")),
        "FEE" => (-1, tr!("Fee", "Gebühr")),
        "TAX" => (-1, tr!("Tax", "Steuer")),
        _ => return None,
    })
}

fn note(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    let text = match (text.ends_with(']'), text.rfind(" [")) {
        (true, Some(i)) => text[..i].trim(),
        _ => text,
    };
    (!text.is_empty()).then(|| text.to_string())
}

pub fn bookings(activities: &[Value], currency: &str) -> Parsed {
    let mut rows = Vec::new();
    let mut skipped = 0;
    let mut other_currency = 0;
    let mut balance: Option<(NaiveDate, i64)> = None;
    for a in activities {
        let text = |k: &str| a.get(k).and_then(Value::as_str);
        let number = |k: &str| a.get(k).and_then(Value::as_f64);
        let (Some(date), Some((sign, label)), true) = (
            text("date").and_then(day_of),
            cash_label(text("activityType").unwrap_or_default()),
            posted(a),
        ) else {
            skipped += 1;
            continue;
        };
        if text("currency").is_some_and(|c| !c.eq_ignore_ascii_case(currency)) {
            other_currency += 1;
            continue;
        }
        let cents = scaled(number("amount").or(number("fee")), 100.0);
        if cents == 0 {
            skipped += 1;
            continue;
        }
        if text("cashBalanceScope") == Some("ROW") && balance.is_none_or(|(d, _)| date > d) {
            if let Some(b) = number("cashBalance") {
                balance = Some((date, (b * 100.0).round() as i64));
            }
        }
        rows.push(RawTransaction {
            date,
            value_date: None,
            amount_cents: sign * cents,
            counterparty: Some(label),
            iban: None,
            purpose: note(text("notes")),
            creditor: None,
            mandate: None,
            order: false,
        });
    }
    Parsed {
        rows,
        skipped,
        other_currency,
        balance,
        ..Default::default()
    }
}

pub fn valuations(value: &Value) -> Vec<(NaiveDate, i64, i64)> {
    let cents = |v: &Value, k: &str| {
        v.get(k)
            .and_then(Value::as_f64)
            .map(|x| (x * 100.0).round() as i64)
    };
    value
        .get("valuations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some((
                NaiveDate::parse_from_str(v.get("date")?.as_str()?.get(..10)?, "%Y-%m-%d").ok()?,
                cents(v, "totalValue")?,
                cents(v, "netContribution")?,
            ))
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    pub fn activity(
        id: &str,
        kind: &str,
        date: &str,
        quantity: f64,
        price: f64,
        amount: f64,
    ) -> Value {
        json!({
            "id": id,
            "date": format!("{date}T12:00:00+00:00"),
            "activityType": kind,
            "status": "POSTED",
            "assetId": "asset-1",
            "quantity": quantity,
            "unitPrice": price,
            "amount": amount,
            "fee": 1.0,
            "currency": "EUR"
        })
    }

    pub fn cash(id: &str, kind: &str, date: &str, amount: f64, balance: f64) -> Value {
        json!({
            "id": id, "date": format!("{date}T09:00:00+00:00"), "activityType": kind, "status": "POSTED",
            "amount": amount, "currency": "EUR", "notes": format!("Beispiel {id} [09:00:00.000]"),
            "cashBalance": balance, "cashBalanceScope": "ROW"
        })
    }

    #[test]
    fn valuations_become_daily_values() {
        let value = json!({ "valuations": [
            { "date": "2026-09-04", "totalValue": 1495.0079, "netContribution": 1501, "currency": "EUR" },
            { "date": "2026-09-05", "totalValue": null, "netContribution": 1501 }
        ] });
        assert_eq!(
            valuations(&value),
            vec![(
                NaiveDate::from_ymd_opt(2026, 9, 4).unwrap(),
                149_501,
                150_100
            )]
        );
    }

    #[test]
    fn activities_become_orders() {
        let (orders, skipped) = orders(&[
            activity("a", "BUY", "2026-11-11", 1.5, 154.94, 233.41),
            activity("b", "SELL", "2026-11-12", 0.5, 160.0, 79.0),
            activity("c", "DIVIDEND", "2026-11-13", 0.0, 0.0, 2.34),
            activity("d", "SPLIT", "2026-11-14", 0.0, 0.0, 4.0),
            activity("e", "DEPOSIT", "2026-11-15", 0.0, 0.0, 100.0),
            json!({ "id": "f", "activityType": "WITHDRAWAL", "date": "2026-11-16T00:00:00Z", "amount": 5.0 }),
        ]);
        let trades: Vec<&SyncedTrade> = orders.iter().map(|o| &o.trade).collect();
        assert_eq!(skipped, 2);
        assert_eq!(trades.len(), 4);
        assert_eq!(trades[0].kind, "buy");
        assert_eq!(trades[0].quantity, 150_000_000);
        assert_eq!(trades[0].price_micros, 154_940_000);
        assert_eq!(trades[0].fees_cents, 100);
        assert_eq!(trades[1].kind, "sell");
        assert_eq!(trades[2].kind, "dividend");
        assert_eq!(trades[2].amount_cents, 234);
        assert_eq!(trades[2].quantity, 0);
        assert_eq!(trades[3].kind, "split");
        assert_eq!(trades[3].quantity, 400_000_000);
    }

    #[test]
    fn pending_activities_and_cash_transfers_are_left_out() {
        let mut pending = activity("a", "BUY", "2026-11-11", 1.0, 10.0, 11.0);
        pending["status"] = json!("PENDING");
        let mut cash = activity("b", "TRANSFER_OUT", "2026-11-11", 0.0, 0.0, 773.02);
        cash["assetId"] = Value::Null;
        let (orders, skipped) = orders(&[pending, cash]);
        assert!(orders.is_empty());
        assert_eq!(skipped, 2);
    }

    #[test]
    fn orders_without_a_known_security_are_kept_aside() {
        let (orders, _) = orders(&[activity("a", "BUY", "2026-11-11", 1.0, 10.0, 11.0)]);
        let (trades, unknown) = with_securities(orders, &HashMap::new());
        assert!(trades.is_empty());
        assert!(unknown.contains("a"));
    }

    #[test]
    fn only_yahoo_symbols_are_taken() {
        let security = security_of(&json!({ "asset": {
            "name": "Beispiel AG", "symbol": "BSP", "isin": "de0000000009",
            "instrumentType": "EQUITY", "providerSymbols": { "YAHOO": "BSP.F" }
        }}))
        .unwrap();
        assert_eq!(security.isin.as_deref(), Some("DE0000000009"));
        assert_eq!(security.symbol.as_deref(), Some("BSP.F"));
        assert_eq!(security.kind, "stock");
        let bare = security_of(
            &json!({ "asset": { "name": "Neu AG", "symbol": "NEU", "isin": "DE0000000009" }}),
        )
        .unwrap();
        assert_eq!(bare.symbol, None);
    }

    #[test]
    fn cash_activities_become_bookings() {
        let parsed = bookings(
            &[
                cash("c", "INTEREST", "2026-11-30", 1.25, 1001.25),
                cash("b", "WITHDRAWAL", "2026-11-20", 100.0, 1000.0),
                cash("a", "DEPOSIT", "2026-11-01", 1100.0, 1100.0),
                cash("d", "BUY", "2026-11-02", 5.0, 0.0),
            ],
            "EUR",
        );
        assert_eq!(parsed.skipped, 1);
        let amounts: Vec<i64> = parsed.rows.iter().map(|r| r.amount_cents).collect();
        assert_eq!(amounts, vec![125, -10000, 110000]);
        assert_eq!(parsed.rows[0].purpose.as_deref(), Some("Beispiel c"));
        assert_eq!(
            parsed.balance,
            Some((NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(), 100125))
        );
    }
}
