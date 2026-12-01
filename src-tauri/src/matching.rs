use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use chrono::NaiveDate;

use crate::schedule::Frequency;
use crate::util::{fold, purpose_tokens};

pub const CERTAIN: f64 = 0.9;
pub const PLAUSIBLE: f64 = 0.2;

const BIAS: f64 = -3.0;
const AMOUNT_SPAN: f64 = 0.5;
const ON_TIME: f64 = 0.1;
const OFF_TIME: f64 = 0.4;
const PARTIAL_NAME: f64 = 0.6;
const STABLE_SHARE: f64 = 0.6;
const SHARED_NAMES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weights {
    pub name: f64,
    pub amount: f64,
    pub mandate: f64,
    pub iban: f64,
    pub purpose: f64,
    pub timing: f64,
    pub account: f64,
}

pub const DEFAULT_WEIGHTS: Weights = Weights {
    name: 3.0,
    amount: 2.5,
    mandate: 2.5,
    iban: 2.0,
    purpose: 1.5,
    timing: 1.0,
    account: 1.5,
};

pub struct Fields<'a> {
    pub id: &'a str,
    pub account: &'a str,
    pub date: Option<NaiveDate>,
    pub amount: i64,
    pub counterparty: &'a str,
    pub name: &'a str,
    pub purpose: &'a str,
    pub iban: &'a str,
    pub creditor: &'a str,
    pub mandate: &'a str,
}

#[derive(Debug, Clone)]
pub struct Booking {
    pub id: String,
    pub account: String,
    pub date: Option<NaiveDate>,
    pub amount: i64,
    pub key: String,
    text: String,
    purpose: String,
    words: HashSet<String>,
    tokens: HashSet<String>,
    iban: Option<String>,
    creditor: Option<String>,
    mandate: Option<String>,
}

fn padded(s: &str) -> String {
    let folded = fold(s);
    if folded.is_empty() {
        String::new()
    } else {
        format!(" {folded} ")
    }
}

fn present(s: &str) -> Option<String> {
    let squashed: String = s
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase();
    (!squashed.is_empty()).then_some(squashed)
}

fn words_of(text: &str) -> HashSet<String> {
    words(&crate::names::key(text))
}

fn words(key: &str) -> HashSet<String> {
    key.split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

impl Booking {
    pub fn new(f: Fields) -> Self {
        let shown = if f.name.trim().is_empty() {
            f.counterparty
        } else {
            f.name
        };
        let key = crate::names::key(shown);
        Booking {
            id: f.id.to_string(),
            account: f.account.to_string(),
            date: f.date,
            amount: f.amount,
            words: words(&key),
            key,
            text: format!("{}{}", padded(f.counterparty), padded(f.name)),
            purpose: padded(f.purpose),
            tokens: purpose_tokens(f.purpose).into_iter().collect(),
            iban: present(f.iban),
            creditor: present(f.creditor),
            mandate: present(f.mandate),
        }
    }

    pub fn without(mut self, shared: &Shared) -> Self {
        for value in [&mut self.iban, &mut self.creditor, &mut self.mandate] {
            if value.as_ref().is_some_and(|v| shared.0.contains(v)) {
                *value = None;
            }
        }
        self
    }

    pub fn identifiers(&self) -> impl Iterator<Item = &str> {
        [&self.iban, &self.creditor, &self.mandate]
            .into_iter()
            .filter_map(|v| v.as_deref())
    }
}

pub struct Shared(HashSet<String>);

impl Shared {
    pub fn of<'a>(bookings: impl Iterator<Item = &'a Booking>) -> Self {
        let mut names: HashMap<&str, HashSet<&str>> = HashMap::new();
        for b in bookings.filter(|b| !b.key.is_empty()) {
            for value in b.identifiers() {
                names.entry(value).or_default().insert(&b.key);
            }
        }
        Shared(
            names
                .into_iter()
                .filter(|(_, keys)| keys.len() > SHARED_NAMES)
                .map(|(value, _)| value.to_string())
                .collect(),
        )
    }
}

fn dice(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    2.0 * a.intersection(b).count() as f64 / (a.len() + b.len()) as f64
}

fn closeness(amount: i64, expected: i64) -> f64 {
    if expected == 0 {
        return if amount == 0 { 1.0 } else { 0.0 };
    }
    if amount.signum() != expected.signum() {
        return 0.0;
    }
    let deviation = (amount - expected).abs() as f64 / expected.abs() as f64;
    (1.0 - deviation / AMOUNT_SPAN).max(0.0)
}

fn offset(date: NaiveDate, anchor: NaiveDate, period: f64) -> (f64, f64) {
    debug_assert!(period > 0.0);
    let days = (date - anchor).num_days().abs() as f64;
    let cycles = (days / period).round();
    ((days - cycles * period).abs() / period, cycles)
}

fn on_schedule(share: f64) -> f64 {
    ((OFF_TIME - share) / (OFF_TIME - ON_TIME)).clamp(0.0, 1.0)
}

fn mode_share<T: Eq + Hash>(values: impl Iterator<Item = T>) -> (f64, usize) {
    let mut counts: HashMap<T, usize> = HashMap::new();
    let mut n = 0;
    for v in values {
        *counts.entry(v).or_default() += 1;
        n += 1;
    }
    if n < 2 {
        return (0.0, n);
    }
    let top = counts.values().copied().max().unwrap_or(0) as f64 / n as f64;
    let floor = 1.0 / n as f64;
    ((top - floor) / (1.0 - floor), n)
}

fn true_share(values: impl Iterator<Item = bool>) -> (f64, usize) {
    let (hits, n) = values.fold((0, 0), |(h, n), v| (h + usize::from(v), n + 1));
    (if n == 0 { 0.0 } else { hits as f64 / n as f64 }, n)
}

fn adapt(base: f64, (consistency, samples): (f64, usize)) -> f64 {
    if samples < 2 {
        return base;
    }
    let confidence = ((samples - 1) as f64 / 3.0).min(1.0);
    base * (1.0 + (consistency - 0.5) * confidence)
}

pub struct Pattern {
    needle: Option<String>,
    needle_words: HashSet<String>,
    amount: Option<i64>,
    frequency: Option<Frequency>,
    anchor: Option<NaiveDate>,
    account: Option<String>,
    core: Vec<Booking>,
    tokens: HashMap<String, usize>,
    with_tokens: usize,
    needle_share: f64,
    weights: Weights,
}

impl Pattern {
    pub fn new(
        needle: Option<&str>,
        amount: Option<i64>,
        frequency: Option<Frequency>,
        anchor: Option<NaiveDate>,
        account: Option<&str>,
    ) -> Self {
        let needle = needle.map(padded).filter(|n| !n.is_empty());
        Pattern {
            needle_words: needle.as_deref().map(words_of).unwrap_or_default(),
            needle,
            amount: amount.filter(|a| *a != 0),
            frequency,
            anchor,
            account: account.map(str::to_string),
            core: Vec::new(),
            tokens: HashMap::new(),
            with_tokens: 0,
            needle_share: 0.0,
            weights: DEFAULT_WEIGHTS,
        }
    }

    pub fn hit(&self, b: &Booking) -> Option<&str> {
        self.needle
            .as_deref()
            .filter(|n| b.text.contains(n) || b.purpose.contains(n))
    }

    pub fn learn(&mut self, core: Vec<Booking>) {
        self.tokens.clear();
        self.with_tokens = 0;
        for b in core.iter().filter(|b| !b.tokens.is_empty()) {
            self.with_tokens += 1;
            for t in &b.tokens {
                *self.tokens.entry(t.clone()).or_default() += 1;
            }
        }
        let stable = self.stable(None);
        let purpose = if stable.is_empty() {
            (0.0, 0)
        } else {
            true_share(
                core.iter()
                    .filter(|b| !b.tokens.is_empty())
                    .map(|b| stable.iter().all(|t| b.tokens.contains(*t))),
            )
        };
        let timing = match self.frequency {
            Some(freq) => {
                let mut dates: Vec<NaiveDate> = core.iter().filter_map(|b| b.date).collect();
                dates.sort_unstable();
                let period = freq.mean_days();
                let (share, gaps) = true_share(dates.windows(2).map(|w| {
                    let (share, cycles) = offset(w[1], w[0], period);
                    cycles >= 1.0 && share <= ON_TIME
                }));
                (share, gaps + 1)
            }
            None => (0.0, 0),
        };
        self.needle_share = if core.is_empty() {
            0.0
        } else {
            core.iter().filter(|b| self.hit(b).is_some()).count() as f64 / core.len() as f64
        };
        let d = DEFAULT_WEIGHTS;
        self.weights = Weights {
            name: adapt(
                d.name,
                mode_share(
                    core.iter()
                        .map(|b| b.key.as_str())
                        .filter(|k| !k.is_empty()),
                ),
            ),
            amount: adapt(d.amount, mode_share(core.iter().map(|b| b.amount))),
            mandate: adapt(
                d.mandate,
                mode_share(core.iter().filter_map(|b| b.mandate.as_deref())),
            ),
            iban: adapt(
                d.iban,
                mode_share(core.iter().filter_map(|b| b.iban.as_deref())),
            ),
            purpose: adapt(d.purpose, purpose),
            timing: adapt(d.timing, timing),
            account: d.account,
        };
        self.core = core;
    }

    fn others<'a>(&'a self, b: &'a Booking) -> impl Iterator<Item = &'a Booking> + 'a {
        self.core.iter().filter(move |m| m.id != b.id)
    }

    fn stable(&self, without: Option<&Booking>) -> Vec<&String> {
        let own =
            without.filter(|b| !b.tokens.is_empty() && self.core.iter().any(|m| m.id == b.id));
        let n = self.with_tokens - usize::from(own.is_some());
        if n < 2 {
            return Vec::new();
        }
        self.tokens
            .iter()
            .filter(|(t, count)| {
                let count = **count - usize::from(own.is_some_and(|b| b.tokens.contains(*t)));
                count as f64 >= n as f64 * STABLE_SHARE
            })
            .map(|(t, _)| t)
            .collect()
    }

    fn name(&self, b: &Booking, shadowed: bool) -> Option<f64> {
        if shadowed {
            return Some(0.0);
        }
        if self.hit(b).is_some() {
            return Some(1.0);
        }
        if b.words.is_empty() || (self.needle.is_none() && self.core.is_empty()) {
            return None;
        }
        let learned = if !b.key.is_empty() && self.others(b).any(|m| m.key == b.key) {
            1.0
        } else {
            self.others(b)
                .map(|m| PARTIAL_NAME * dice(&m.words, &b.words))
                .fold(0.0, f64::max)
        };
        let partial = PARTIAL_NAME * dice(&self.needle_words, &b.words);
        Some(partial.max(learned * (1.0 - self.needle_share)))
    }

    fn purpose(&self, b: &Booking) -> Option<f64> {
        if b.tokens.is_empty() {
            return None;
        }
        let stable = self.stable(Some(b));
        if stable.is_empty() {
            return None;
        }
        let found = stable.iter().filter(|t| b.tokens.contains(**t)).count();
        Some(found as f64 / stable.len() as f64)
    }

    fn amount(&self, b: &Booking) -> Option<f64> {
        self.others(b)
            .map(|m| m.amount)
            .chain(self.amount)
            .map(|e| closeness(b.amount, e))
            .reduce(f64::max)
    }

    fn timing(&self, b: &Booking) -> Option<f64> {
        let (freq, date) = (self.frequency?, b.date?);
        let period = freq.mean_days();
        self.others(b)
            .filter_map(|m| m.date)
            .map(|a| offset(date, a, period))
            .filter(|(_, cycles)| *cycles >= 1.0)
            .map(|(share, _)| share)
            .reduce(f64::min)
            .or_else(|| self.anchor.map(|a| offset(date, a, period).0))
            .map(on_schedule)
    }

    fn iban(&self, b: &Booking) -> Option<f64> {
        let own = b.iban.as_deref()?;
        let mut known = self.others(b).filter_map(|m| m.iban.as_deref()).peekable();
        known.peek()?;
        Some(if known.any(|i| i == own) { 1.0 } else { 0.0 })
    }

    fn mandate(&self, b: &Booking) -> Option<f64> {
        let same = |pick: fn(&Booking) -> Option<&str>| -> Option<bool> {
            let own = pick(b)?;
            let mut known = self.others(b).filter_map(pick).peekable();
            known.peek()?;
            Some(known.any(|k| k == own))
        };
        let creditor = same(|m| m.creditor.as_deref());
        match same(|m| m.mandate.as_deref()) {
            Some(true) => Some(1.0),
            Some(false) => Some(if creditor == Some(true) { 0.3 } else { 0.0 }),
            None => creditor.map(|c| if c { 0.8 } else { 0.0 }),
        }
    }

    fn account(&self, b: &Booking) -> Option<f64> {
        let account = self.account.as_deref()?;
        Some(if account == b.account { 1.0 } else { 0.0 })
    }

    pub fn certainty(&self, b: &Booking) -> f64 {
        self.certainty_beside(b, &[])
    }

    pub fn certainty_beside(&self, b: &Booking, hits: &[&str]) -> f64 {
        let shadowed = self
            .hit(b)
            .is_some_and(|own| hits.iter().any(|h| h.len() > own.len() && h.contains(own)));
        let w = &self.weights;
        let logit: f64 = [
            (w.name, self.name(b, shadowed)),
            (w.amount, self.amount(b)),
            (w.mandate, self.mandate(b)),
            (w.iban, self.iban(b)),
            (w.purpose, self.purpose(b)),
            (w.timing, self.timing(b)),
            (w.account, self.account(b)),
        ]
        .into_iter()
        .filter_map(|(weight, similarity)| similarity.map(|s| weight * (2.0 * s - 1.0)))
        .sum();
        1.0 / (1.0 + (-(BIAS + logit)).exp())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    struct B {
        id: &'static str,
        date: &'static str,
        amount: i64,
        counterparty: &'static str,
        purpose: &'static str,
        iban: &'static str,
        mandate: &'static str,
        account: &'static str,
    }

    impl Default for B {
        fn default() -> Self {
            B {
                id: "x",
                date: "2026-03-01",
                amount: -1299,
                counterparty: "",
                purpose: "",
                iban: "",
                mandate: "",
                account: "giro",
            }
        }
    }

    fn booking(b: B) -> Booking {
        Booking::new(Fields {
            id: b.id,
            account: b.account,
            date: Some(d(b.date)),
            amount: b.amount,
            counterparty: b.counterparty,
            name: "",
            purpose: b.purpose,
            iban: b.iban,
            creditor: "",
            mandate: b.mandate,
        })
    }

    fn monthly(needle: &str, amount: i64) -> Pattern {
        Pattern::new(
            Some(needle),
            Some(amount),
            Some(Frequency::Monthly),
            Some(d("2026-01-01")),
            Some("giro"),
        )
    }

    fn history(counterparty: &'static str, amounts: &[i64]) -> Vec<Booking> {
        const DATES: [&str; 6] = [
            "2026-01-01",
            "2026-02-01",
            "2026-03-01",
            "2026-04-01",
            "2026-05-01",
            "2026-06-01",
        ];
        const IDS: [&str; 6] = ["h0", "h1", "h2", "h3", "h4", "h5"];
        amounts
            .iter()
            .enumerate()
            .map(|(i, amount)| {
                booking(B {
                    id: IDS[i],
                    date: DATES[i],
                    amount: *amount,
                    counterparty,
                    ..Default::default()
                })
            })
            .collect()
    }

    #[test]
    fn name_amount_and_schedule_together_are_certain() {
        let p = monthly("Streamdienst", -1299);
        let b = booking(B {
            date: "2026-03-02",
            counterparty: "STREAMDIENST.COM",
            ..Default::default()
        });
        assert!(p.certainty(&b) >= CERTAIN);
    }

    #[test]
    fn no_single_feature_decides_alone() {
        let p = monthly("Streamdienst", -1299);
        let far = booking(B {
            amount: -24999,
            counterparty: "STREAMDIENST.COM",
            ..Default::default()
        });
        let stranger = booking(B {
            counterparty: "Kiosk Sonne",
            ..Default::default()
        });
        assert!(p.certainty(&far) < CERTAIN, "the name alone is not enough");
        assert!(
            p.certainty(&stranger) < CERTAIN,
            "amount and date alone are not enough"
        );
    }

    #[test]
    fn strong_evidence_outweighs_one_mismatch() {
        let mut p = monthly("Sparplan Muster", -3500);
        let core: Vec<Booking> = ["2026-01-01", "2026-02-01", "2026-03-01"]
            .iter()
            .zip(["c0", "c1", "c2"])
            .map(|(date, id)| {
                booking(B {
                    id,
                    date,
                    amount: -3500,
                    counterparty: "Sparplan Muster",
                    purpose: "Sparplan Ausfuehrung Depot",
                    iban: "DE00 1234",
                    mandate: "M-42",
                    ..Default::default()
                })
            })
            .collect();
        p.learn(core);
        let raised = booking(B {
            date: "2026-04-01",
            amount: -15000,
            counterparty: "Sparplan Muster",
            purpose: "Sparplan Ausfuehrung Depot",
            iban: "DE001234",
            mandate: "M-42",
            ..Default::default()
        });
        assert!(p.certainty(&raised) >= CERTAIN);
        let renamed = booking(B {
            date: "2026-04-01",
            amount: -3500,
            counterparty: "Neue Firma",
            purpose: "Sparplan Ausfuehrung Depot",
            iban: "DE001234",
            mandate: "M-42",
            ..Default::default()
        });
        assert!(
            p.certainty(&renamed) >= CERTAIN,
            "a new name is outweighed by mandate, account and amount"
        );
    }

    #[test]
    fn cent_exact_history_weighs_the_amount_higher() {
        let mut steady = monthly("Muster", -1000);
        steady.learn(history("Muster", &[-1000, -1000, -1000, -1000]));
        let mut swinging = monthly("Muster", -1000);
        swinging.learn(history("Muster", &[-800, -1300, -950, -1100]));
        assert!(steady.weights.amount > DEFAULT_WEIGHTS.amount);
        assert!(swinging.weights.amount < DEFAULT_WEIGHTS.amount);
        assert!(steady.weights.timing > DEFAULT_WEIGHTS.timing);

        let changed = booking(B {
            id: "new",
            date: "2026-05-01",
            amount: -2500,
            counterparty: "Muster",
            ..Default::default()
        });
        assert!(steady.certainty(&changed) < swinging.certainty(&changed));
    }

    #[test]
    fn a_booking_does_not_vouch_for_itself() {
        let mut p = Pattern::new(Some("Muster"), None, None, None, None);
        let only = history("Muster", &[-1000]);
        p.learn(only.clone());
        assert_eq!(p.amount(&only[0]), None);
        assert_eq!(p.iban(&only[0]), None);
    }

    #[test]
    fn learned_names_count_like_the_needle() {
        let mut p = monthly("Gutschrift", 125);
        p.learn(history("Abrechnung", &[125, 125, 125]));
        let next = booking(B {
            id: "new",
            date: "2026-04-01",
            amount: 125,
            counterparty: "Abrechnung",
            ..Default::default()
        });
        assert!(p.certainty(&next) >= CERTAIN);
    }

    #[test]
    fn a_more_specific_name_weakens_a_shorter_one() {
        let mut world = monthly("Index Fonds", -3300);
        world.learn(history("Index Fonds", &[-3300, -3300, -3300]));
        let small = booking(B {
            id: "new",
            date: "2026-04-01",
            amount: -3300,
            counterparty: "Index Fonds Klein",
            ..Default::default()
        });
        let alone = world.certainty(&small);
        let beside = world.certainty_beside(&small, &[" index fonds klein "]);
        assert!(beside < alone);
        assert!(beside < CERTAIN);
    }

    #[test]
    fn a_shared_shop_name_is_weak_when_the_needle_marks_the_payments() {
        let mut prime = monthly("ABOPLUS", -449);
        let core = ["2026-01-01", "2026-02-01", "2026-03-01"]
            .iter()
            .zip(["p0", "p1", "p2"])
            .map(|(date, id)| {
                booking(B {
                    id,
                    date,
                    amount: -449,
                    counterparty: "Versandhaus",
                    purpose: "D01-0000001 ABOPLUS DE",
                    ..Default::default()
                })
            })
            .collect();
        prime.learn(core);
        let purchase = booking(B {
            date: "2026-04-01",
            amount: -424,
            counterparty: "Versandhaus",
            purpose: "302-0000000-0000000 Versandhaus.de",
            ..Default::default()
        });
        assert!(prime.certainty(&purchase) < CERTAIN);
    }

    #[test]
    fn an_account_shared_by_many_shops_is_no_evidence() {
        let via = |id, date, shop: &'static str| {
            booking(B {
                id,
                date,
                amount: -7999,
                counterparty: shop,
                iban: "XX00 0000",
                mandate: "SAMMEL",
                ..Default::default()
            })
        };
        let all = [
            via("a", "2024-05-03", "Beispiel Abo"),
            via("b", "2025-05-03", "Beispiel Abo"),
            via("c", "2025-01-10", "Muster Mode"),
            via("d", "2025-02-10", "Nordlicht Pizza"),
            via("e", "2025-03-10", "Kino Beispiel"),
        ];
        let shared = Shared::of(all.iter());
        let all: Vec<Booking> = all.into_iter().map(|b| b.without(&shared)).collect();
        let mut p = Pattern::new(
            Some("Beispiel Abo"),
            Some(-7999),
            Some(Frequency::Yearly),
            Some(d("2024-05-03")),
            Some("giro"),
        );
        p.learn(all[..2].to_vec());
        let other = via("f", "2025-05-03", "Muster Mode").without(&shared);
        assert_eq!(p.iban(&other), None);
        assert_eq!(p.mandate(&other), None);
        assert!(p.certainty(&other) < CERTAIN);

        let own = |id| via(id, "2025-05-03", "Hausverwaltung");
        let few = [own("g"), own("h")];
        assert!(Shared::of(few.iter()).0.is_empty());
    }

    #[test]
    fn no_single_mismatch_rules_a_booking_out() {
        let full = |id| B {
            id,
            date: "2026-01-01",
            amount: -1000,
            counterparty: "Muster Verlag",
            purpose: "Abo Zeitschrift Monatlich",
            iban: "XX00 1111",
            mandate: "M-1",
            ..Default::default()
        };
        let mut p = monthly("Muster Verlag", -1000);
        let dates = ["2026-01-01", "2026-02-01", "2026-03-01"];
        p.learn(
            ["a", "b", "c"]
                .into_iter()
                .zip(dates)
                .map(|(id, date)| booking(B { date, ..full(id) }))
                .collect(),
        );
        let next = || B {
            date: "2026-04-01",
            ..full("n")
        };
        for (feature, b) in [
            (
                "name",
                B {
                    counterparty: "Ganz Anders",
                    ..next()
                },
            ),
            (
                "amount",
                B {
                    amount: -9000,
                    ..next()
                },
            ),
            (
                "mandate",
                B {
                    mandate: "M-2",
                    ..next()
                },
            ),
            (
                "iban",
                B {
                    iban: "XX00 2222",
                    ..next()
                },
            ),
            (
                "purpose",
                B {
                    purpose: "Sonstiges Etwas",
                    ..next()
                },
            ),
            (
                "timing",
                B {
                    date: "2026-04-16",
                    ..next()
                },
            ),
            (
                "account",
                B {
                    account: "karte",
                    ..next()
                },
            ),
        ] {
            assert!(
                p.certainty(&booking(b)) >= CERTAIN,
                "{feature} alone rules it out"
            );
        }
    }

    #[test]
    fn mandate_and_creditor_are_compared_separately() {
        let with = |id, creditor, mandate| {
            Booking::new(Fields {
                id,
                account: "giro",
                date: Some(d("2026-01-01")),
                amount: -1000,
                counterparty: "Muster",
                name: "",
                purpose: "",
                iban: "",
                creditor,
                mandate,
            })
        };
        let mut p = Pattern::new(Some("Muster"), None, None, None, None);
        p.learn(vec![with("a", "DE00ZZZ1", "")]);
        assert_eq!(p.mandate(&with("b", "", "M-1")), None, "nothing to compare");
        assert_eq!(p.mandate(&with("c", "DE00ZZZ1", "M-1")), Some(0.8));
        p.learn(vec![with("a", "DE00ZZZ1", "M-1")]);
        assert_eq!(p.mandate(&with("d", "DE00ZZZ1", "M-2")), Some(0.3));
        assert_eq!(p.mandate(&with("e", "DE00ZZZ9", "M-2")), Some(0.0));
    }

    #[test]
    fn a_second_payment_on_the_same_day_is_not_on_schedule() {
        let mut p = Pattern::new(Some("Muster"), None, Some(Frequency::Monthly), None, None);
        p.learn(history("Muster", &[-1000, -1000]));
        let double = booking(B {
            id: "new",
            date: "2026-02-03",
            amount: -1000,
            counterparty: "Muster",
            ..Default::default()
        });
        assert!(p.timing(&double).is_some_and(|t| t > 0.9));
        let middle = booking(B {
            id: "mid",
            date: "2026-02-16",
            amount: -1000,
            counterparty: "Muster",
            ..Default::default()
        });
        assert_eq!(p.timing(&middle), Some(0.0));
    }

    #[test]
    fn purposes_that_never_repeat_do_not_count_as_consistent() {
        let mut p = monthly("Muster", -1000);
        let core = ["2026-01-01", "2026-02-01", "2026-03-01", "2026-04-01"]
            .iter()
            .zip(["a", "b", "c", "d"])
            .zip([
                "Alpha Beitrag",
                "Bravo Zahlung",
                "Charlie Gebuehr",
                "Delta Rechnung",
            ])
            .map(|((date, id), purpose)| {
                booking(B {
                    id,
                    date,
                    amount: -1000,
                    counterparty: "Muster",
                    purpose,
                    ..Default::default()
                })
            })
            .collect();
        p.learn(core);
        assert_eq!(p.weights.purpose, DEFAULT_WEIGHTS.purpose);
    }

    #[test]
    fn late_payments_and_small_price_changes_still_fit() {
        let p = monthly("Streamdienst", -1299);
        let late = booking(B {
            date: "2026-03-08",
            amount: -1399,
            counterparty: "STREAMDIENST.COM",
            ..Default::default()
        });
        assert!(p.certainty(&late) >= CERTAIN);
    }
}
