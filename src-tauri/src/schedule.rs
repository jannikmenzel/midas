use chrono::{Duration, Months, NaiveDate};

use crate::error::{msg, AppResult};
use crate::i18n::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    Weekly,
    Biweekly,
    Monthly,
    Quarterly,
    HalfYearly,
    Yearly,
    Custom(i64),
}

impl Frequency {
    pub fn parse(raw: &str, interval_days: Option<i64>) -> AppResult<Self> {
        Ok(match raw {
            "weekly" => Self::Weekly,
            "biweekly" => Self::Biweekly,
            "monthly" => Self::Monthly,
            "quarterly" => Self::Quarterly,
            "half_yearly" => Self::HalfYearly,
            "yearly" => Self::Yearly,
            "custom" => match interval_days {
                Some(d) if (1..=3660).contains(&d) => Self::Custom(d),
                _ => {
                    return Err(msg(tr!(
                        "Enter the interval in days",
                        "Abstand in Tagen angeben"
                    )))
                }
            },
            other => {
                return Err(msg(tr!(
                    "Unknown frequency: {other}",
                    "Unbekannter Turnus: {other}"
                )))
            }
        })
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Weekly => "weekly",
            Self::Biweekly => "biweekly",
            Self::Monthly => "monthly",
            Self::Quarterly => "quarterly",
            Self::HalfYearly => "half_yearly",
            Self::Yearly => "yearly",
            Self::Custom(_) => "custom",
        }
    }

    fn months(self) -> Option<u32> {
        match self {
            Self::Monthly => Some(1),
            Self::Quarterly => Some(3),
            Self::HalfYearly => Some(6),
            Self::Yearly => Some(12),
            _ => None,
        }
    }

    fn days(self) -> i64 {
        match self {
            Self::Weekly => 7,
            Self::Biweekly => 14,
            Self::Custom(d) => d,
            Self::Monthly => 30,
            Self::Quarterly => 91,
            Self::HalfYearly => 182,
            Self::Yearly => 365,
        }
    }

    pub fn mean_days(self) -> f64 {
        match self.months() {
            Some(m) => 365.25 / 12.0 * m as f64,
            None => self.days() as f64,
        }
    }

    pub fn nth(self, first: NaiveDate, n: u32) -> NaiveDate {
        match self.months() {
            Some(m) => add_months(first, m * n),
            None => first + Duration::days(self.days() * n as i64),
        }
    }

    pub fn next_on_or_after(self, first: NaiveDate, from: NaiveDate) -> NaiveDate {
        if first >= from {
            return first;
        }
        let approx = ((from - first).num_days() / self.days()).max(0) as u32;
        let mut n = approx.saturating_sub(1);
        loop {
            let d = self.nth(first, n);
            if d >= from {
                return d;
            }
            n += 1;
        }
    }

    pub fn monthly_cents(self, amount: i64) -> i64 {
        let per_month = match self {
            Self::Weekly => amount as f64 * 52.0 / 12.0,
            Self::Biweekly => amount as f64 * 26.0 / 12.0,
            Self::Monthly => amount as f64,
            Self::Quarterly => amount as f64 / 3.0,
            Self::HalfYearly => amount as f64 / 6.0,
            Self::Yearly => amount as f64 / 12.0,
            Self::Custom(d) => amount as f64 * 365.25 / 12.0 / d as f64,
        };
        per_month.round() as i64
    }

    pub fn from_gap(days: f64) -> Option<Self> {
        [
            (Self::Weekly, 7.0, 2.0),
            (Self::Biweekly, 14.0, 3.0),
            (Self::Monthly, 30.4, 5.0),
            (Self::Quarterly, 91.3, 10.0),
            (Self::HalfYearly, 182.6, 15.0),
            (Self::Yearly, 365.25, 20.0),
        ]
        .into_iter()
        .find(|(_, center, tol)| (days - center).abs() <= *tol)
        .map(|(f, _, _)| f)
    }
}

pub fn add_months(d: NaiveDate, months: u32) -> NaiveDate {
    d.checked_add_months(Months::new(months)).unwrap_or(d)
}

pub fn sub_notice(d: NaiveDate, value: i64, unit: &str) -> NaiveDate {
    match unit {
        "days" => d - Duration::days(value),
        "weeks" => d - Duration::weeks(value),
        _ => d
            .checked_sub_months(Months::new(value.max(0) as u32))
            .unwrap_or(d),
    }
}

#[derive(Debug, PartialEq)]
pub struct Term {
    pub ends_on: NaiveDate,
    pub cancel_by: NaiveDate,
}

pub fn term(
    start: NaiveDate,
    min_term_months: u32,
    renewal_months: u32,
    notice: (i64, &str),
    today: NaiveDate,
) -> Term {
    let (value, unit) = notice;
    let mut end = add_months(start, min_term_months);
    if renewal_months == 0 {
        let earliest = match unit {
            "days" => today + Duration::days(value),
            "weeks" => today + Duration::weeks(value),
            _ => add_months(today, value.max(0) as u32),
        };
        let ends_on = end.max(earliest);
        return Term {
            ends_on,
            cancel_by: sub_notice(ends_on, value, unit).max(today),
        };
    }
    let mut k = 0;
    while sub_notice(end, value, unit) < today {
        k += 1;
        end = add_months(add_months(start, min_term_months), renewal_months * k);
    }
    Term {
        ends_on: end,
        cancel_by: sub_notice(end, value, unit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn monthly_keeps_the_anchor_day_and_clamps_month_end() {
        let f = Frequency::Monthly;
        assert_eq!(f.nth(d("2026-01-31"), 1), d("2026-02-28"));
        assert_eq!(f.nth(d("2026-01-31"), 2), d("2026-03-31"));
        assert_eq!(
            f.next_on_or_after(d("2026-01-31"), d("2026-04-02")),
            d("2026-04-30")
        );
        assert_eq!(
            f.next_on_or_after(d("2026-01-15"), d("2026-01-15")),
            d("2026-01-15")
        );
    }

    #[test]
    fn next_due_for_day_based_frequencies() {
        assert_eq!(
            Frequency::Weekly.next_on_or_after(d("2026-01-01"), d("2026-01-10")),
            d("2026-01-15")
        );
        assert_eq!(
            Frequency::Custom(10).next_on_or_after(d("2026-01-01"), d("2026-01-11")),
            d("2026-01-11")
        );
        assert_eq!(
            Frequency::Yearly.next_on_or_after(d("2024-02-29"), d("2026-01-01")),
            d("2026-02-28")
        );
    }

    #[test]
    fn normalizes_to_monthly_cost() {
        assert_eq!(Frequency::Yearly.monthly_cents(-12000), -1000);
        assert_eq!(Frequency::Quarterly.monthly_cents(-3000), -1000);
        assert_eq!(Frequency::Weekly.monthly_cents(-1200), -5200);
    }

    #[test]
    fn classifies_gaps() {
        assert_eq!(Frequency::from_gap(31.0), Some(Frequency::Monthly));
        assert_eq!(Frequency::from_gap(364.0), Some(Frequency::Yearly));
        assert_eq!(Frequency::from_gap(50.0), None);
    }

    #[test]
    fn fixed_term_with_yearly_renewal() {
        let t = term(d("2025-03-01"), 24, 12, (3, "months"), d("2026-11-24"));
        assert_eq!(
            t,
            Term {
                ends_on: d("2027-03-01"),
                cancel_by: d("2026-12-01")
            }
        );
        let t = term(d("2025-03-01"), 24, 12, (3, "months"), d("2026-12-02"));
        assert_eq!(
            t,
            Term {
                ends_on: d("2028-03-01"),
                cancel_by: d("2027-12-01")
            }
        );
    }

    #[test]
    fn open_ended_after_minimum_term() {
        let t = term(d("2024-01-01"), 12, 0, (1, "months"), d("2026-11-24"));
        assert_eq!(
            t,
            Term {
                ends_on: d("2026-12-24"),
                cancel_by: d("2026-11-24")
            }
        );
        let t = term(d("2026-06-01"), 12, 0, (14, "days"), d("2026-11-24"));
        assert_eq!(
            t,
            Term {
                ends_on: d("2027-06-01"),
                cancel_by: d("2027-05-18")
            }
        );
    }
}
