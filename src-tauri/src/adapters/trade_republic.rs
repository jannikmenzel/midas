use super::{header_of, Adapter, Orders};
use crate::depot_import::{parse_with, TradeMapping};
use crate::i18n::tr;
use crate::import::{
    parse_date_any, parse_fixed, summary, Parsed, RawTransaction, Skipped, MAX_CENTS,
};

pub const ADAPTER: Adapter = Adapter {
    id: "trade_republic",
    name: "Trade Republic",
    detect: |rows| header_of(rows, HEADER).is_some(),
    bookings,
    orders,
};

const HEADER: &[&str] = &[
    "datetime",
    "date",
    "account_type",
    "category",
    "type",
    "asset_class",
    "name",
    "symbol",
    "shares",
    "price",
    "amount",
    "fee",
    "tax",
    "currency",
    "description",
    "transaction_id",
];

struct Columns {
    header: usize,
    date: usize,
    category: usize,
    kind: usize,
    name: usize,
    symbol: usize,
    shares: usize,
    price: usize,
    amount: usize,
    fee: usize,
    tax: usize,
    currency: usize,
    description: usize,
    counterparty: Option<usize>,
    iban: Option<usize>,
}

fn columns(rows: &[Vec<String>]) -> Option<Columns> {
    let header = header_of(rows, HEADER)?;
    let cells: Vec<String> = rows[header]
        .iter()
        .map(|c| c.trim().to_lowercase())
        .collect();
    let at = |name: &str| cells.iter().position(|c| c == name);
    Some(Columns {
        header,
        date: at("date")?,
        category: at("category")?,
        kind: at("type")?,
        name: at("name")?,
        symbol: at("symbol")?,
        shares: at("shares")?,
        price: at("price")?,
        amount: at("amount")?,
        fee: at("fee")?,
        tax: at("tax")?,
        currency: at("currency")?,
        description: at("description")?,
        counterparty: at("counterparty_name"),
        iban: at("counterparty_iban"),
    })
}

fn cell(r: &[String], c: Option<usize>) -> Option<String> {
    c.and_then(|c| r.get(c))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn label(kind: &str) -> Option<String> {
    let is = |words: &[&str]| words.iter().any(|w| kind.contains(w));
    Some(if is(&["INTEREST"]) {
        tr!("Interest", "Zinsen")
    } else if is(&["DIVIDEND", "DISTRIBUTION"]) {
        tr!("Dividend", "Dividende")
    } else if is(&["INPAYMENT", "DEPOSIT", "TOP_UP"]) {
        tr!("Deposit", "Einzahlung")
    } else if is(&["WITHDRAWAL", "OUTPAYMENT"]) {
        tr!("Withdrawal", "Auszahlung")
    } else if is(&["FEE"]) {
        tr!("Fee", "Gebühr")
    } else if is(&["TAX"]) {
        tr!("Tax", "Steuer")
    } else {
        return None;
    })
}

fn iban_in(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    (0..chars.len().saturating_sub(15)).find_map(|i| {
        let head = &chars[i..];
        if !(head[0].is_ascii_uppercase()
            && head[1].is_ascii_uppercase()
            && head[2].is_ascii_digit()
            && head[3].is_ascii_digit())
        {
            return None;
        }
        let len = head
            .iter()
            .take(34)
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        let candidate: String = head[..len].iter().collect();
        (len >= 15 && crate::accounts::valid_iban(&candidate)).then_some(candidate)
    })
}

fn bookings(rows: &[Vec<String>], currency: &str) -> Parsed {
    let mut out = Parsed::default();
    let Some(c) = columns(rows) else {
        return out;
    };
    let shown = [
        Some(c.date),
        Some(c.kind),
        Some(c.name),
        Some(c.amount),
        Some(c.description),
    ];
    let money = |r: &[String], col: usize| cell(r, Some(col)).and_then(|v| parse_fixed(&v, 2));
    for (i, r) in rows.iter().enumerate().skip(c.header + 1) {
        let mut skip = |reason: String| {
            out.skipped += 1;
            out.skipped_rows.push(Skipped {
                row: i + 1,
                reason,
                text: summary(r, &shown),
            });
        };
        let Some(date) = cell(r, Some(c.date)).and_then(|d| parse_date_any(&d)) else {
            skip(tr!("No date", "Kein Datum"));
            continue;
        };
        if cell(r, Some(c.currency)).is_some_and(|x| !x.eq_ignore_ascii_case(currency)) {
            out.other_currency += 1;
            continue;
        }
        let amount = money(r, c.amount)
            .map(|a| a + money(r, c.fee).unwrap_or(0) + money(r, c.tax).unwrap_or(0));
        let Some(amount) = amount.filter(|a| *a != 0) else {
            skip(tr!(
                "No amount, no money moved",
                "Kein Betrag, kein Geld bewegt"
            ));
            continue;
        };
        if amount.abs() > MAX_CENTS {
            skip(tr!("Amount implausible", "Betrag unplausibel"));
            continue;
        }
        let kind = cell(r, Some(c.kind)).unwrap_or_default();
        let purpose = cell(r, Some(c.description));
        let security = cell(r, Some(c.name));
        let merchant = || {
            purpose
                .as_deref()
                .filter(|_| kind.starts_with("CARD_"))
                .and_then(|p| p.split(", ").next())
                .map(str::to_string)
        };
        out.rows.push(RawTransaction {
            date,
            value_date: None,
            amount_cents: amount,
            order: cell(r, Some(c.category)).as_deref() == Some("TRADING")
                || (cell(r, Some(c.symbol)).is_some() && kind != "DIVIDEND"),
            counterparty: cell(r, c.counterparty)
                .or_else(|| security.clone())
                .or_else(merchant)
                .or_else(|| label(&kind)),
            iban: cell(r, c.iban)
                .map(|i| crate::accounts::normalize_iban(&i))
                .or_else(|| purpose.as_deref().and_then(iban_in)),
            purpose,
            creditor: None,
            mandate: None,
        });
    }
    out
}

fn orders(rows: &[Vec<String>]) -> Orders {
    let Some(c) = columns(rows) else {
        return (Vec::new(), Vec::new());
    };
    let mapping = TradeMapping {
        delimiter: ",".into(),
        decimal: ".".into(),
        header_row: Some(c.header),
        date_col: Some(c.date),
        kind_col: Some(c.kind),
        isin_col: Some(c.symbol),
        name_col: Some(c.name),
        quantity_col: Some(c.shares),
        price_col: Some(c.price),
        amount_col: Some(c.amount),
        fees_col: Some(c.fee),
        taxes_col: Some(c.tax),
        format: None,
    };
    parse_with(rows, &mapping).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::read_rows;

    const EXPORT: &str = "\"datetime\",\"date\",\"account_type\",\"category\",\"type\",\"asset_class\",\"name\",\"symbol\",\"shares\",\"price\",\"amount\",\"fee\",\"tax\",\"currency\",\"original_amount\",\"original_currency\",\"fx_rate\",\"description\",\"transaction_id\",\"counterparty_name\",\"counterparty_iban\"\n\
\"2026-03-01T10:00:00Z\",\"2026-03-01\",\"DEFAULT\",\"CASH\",\"CUSTOMER_INPAYMENT\",\"\",\"\",\"\",\"\",\"\",\"100.00\",\"\",\"\",\"EUR\",\"\",\"\",\"\",\"Direct Debit Top up with DE89370400440532013000\",\"t1\",\"\",\"\"\n\
\"2026-03-02T10:00:00Z\",\"2026-03-02\",\"DEFAULT\",\"TRADING\",\"BUY\",\"FUND\",\"Beispiel World ETF\",\"IE00B4L5Y983\",\"0.5\",\"100.00\",\"-50.00\",\"-1.00\",\"\",\"EUR\",\"\",\"\",\"\",\"Buy trade IE00B4L5Y983\",\"t2\",\"\",\"\"\n\
\"2026-03-03T10:00:00Z\",\"2026-03-03\",\"DEFAULT\",\"CASH\",\"CARD_TRANSACTION_INTERNATIONAL\",\"\",\"\",\"\",\"\",\"\",\"-6.88\",\"\",\"\",\"EUR\",\"\",\"\",\"\",\"BEISPIEL.COM, 8,00 $, exchange rate: 0,86\",\"t3\",\"\",\"\"\n\
\"2026-03-04T10:00:00Z\",\"2026-03-04\",\"DEFAULT\",\"CASH\",\"INTEREST_PAYMENT\",\"\",\"\",\"\",\"\",\"\",\"1.25\",\"\",\"\",\"EUR\",\"\",\"\",\"\",\"Interest payment\",\"t4\",\"\",\"\"\n\
\"2026-03-05T10:00:00Z\",\"2026-03-05\",\"DEFAULT\",\"TRADING\",\"BUY\",\"STOCK\",\"Beispiel AG\",\"DE0000000009\",\"3\",\"75.00\",\"\",\"\",\"\",\"EUR\",\"\",\"\",\"\",\"IPO allotment\",\"t5\",\"\",\"\"\n\
\"2026-03-06T10:00:00Z\",\"2026-03-06\",\"DEFAULT\",\"CASH\",\"DIVIDEND\",\"FUND\",\"Beispiel World ETF\",\"IE00B4L5Y983\",\"0.5\",\"\",\"2.40\",\"\",\"-0.40\",\"EUR\",\"\",\"\",\"\",\"Cash Dividend\",\"t6\",\"\",\"\"\n";

    fn rows() -> Vec<Vec<String>> {
        read_rows(EXPORT, b',')
    }

    #[test]
    fn recognises_the_export() {
        assert_eq!(
            crate::adapters::detect(&rows()).map(|a| a.id),
            Some("trade_republic")
        );
        assert!(
            crate::adapters::detect(&read_rows("date,amount\n2026-03-01,1.00\n", b',')).is_none()
        );
    }

    #[test]
    fn bookings_carry_fees_and_readable_names() {
        let parsed = bookings(&rows(), "EUR");
        let got: Vec<(i64, Option<&str>, Option<&str>, bool)> = parsed
            .rows
            .iter()
            .map(|r| {
                (
                    r.amount_cents,
                    r.counterparty.as_deref(),
                    r.iban.as_deref(),
                    r.order,
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    10000,
                    Some("Deposit"),
                    Some("DE89370400440532013000"),
                    false
                ),
                (-5100, Some("Beispiel World ETF"), None, true),
                (-688, Some("BEISPIEL.COM"), None, false),
                (125, Some("Interest"), None, false),
                (200, Some("Beispiel World ETF"), None, false),
            ]
        );
        assert_eq!(parsed.skipped_rows.len(), 1);
        assert_eq!(parsed.skipped_rows[0].row, 6);
        assert!(parsed.skipped_rows[0].text.contains("Beispiel AG"));
    }

    #[test]
    fn orders_come_from_trades_and_dividends() {
        let (trades, skipped) = orders(&rows());
        let got: Vec<(&str, i64, i64)> = trades
            .iter()
            .map(|t| (t.kind, t.quantity, t.fees_cents))
            .collect();
        assert_eq!(
            got,
            vec![
                ("buy", 50_000_000, 100),
                ("buy", 300_000_000, 0),
                ("dividend", 0, 0)
            ]
        );
        assert_eq!(trades[2].amount_cents, 240);
        assert_eq!(trades[2].taxes_cents, 40);
        assert_eq!(skipped.len(), 3);
        assert!(skipped[0].reason.contains("CUSTOMER_INPAYMENT"));
    }
}
