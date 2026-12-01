use chrono::{Local, NaiveDate, Utc};

use crate::error::{msg, AppResult};
use crate::i18n::tr;

pub fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn required(v: &str, what: &str) -> AppResult<String> {
    let v = v.trim();
    if v.is_empty() {
        return Err(msg(tr!("{what} is missing", "{what} fehlt")));
    }
    Ok(v.to_string())
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn now_ts() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10).unwrap_or(s), "%Y-%m-%d").ok()
}

pub fn date_arg(s: &str) -> AppResult<NaiveDate> {
    parse_date(s).ok_or_else(|| msg(tr!("Invalid date: {s}", "Ungültiges Datum: {s}")))
}

pub fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn normalize_name(s: &str) -> String {
    let mut out = String::new();
    for word in s.to_lowercase().split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() || word.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

const GENERIC_PURPOSE_WORDS: &[&str] = &[
    "abbuchung",
    "beitrag",
    "einzahlung",
    "entgelt",
    "gutschrift",
    "rechnung",
    "website",
    "zahlung",
];

pub fn purpose_tokens(s: &str) -> Vec<String> {
    fold(s)
        .split(' ')
        .map(str::to_string)
        .filter(|w| {
            w.chars().count() >= 5
                && !w.chars().any(|c| c.is_ascii_digit())
                && !GENERIC_PURPOSE_WORDS.contains(&w.as_str())
        })
        .collect()
}

pub fn fold(s: &str) -> String {
    let mut plain = String::new();
    for c in s.to_lowercase().chars() {
        match c {
            'ä' => plain.push_str("ae"),
            'ö' => plain.push_str("oe"),
            'ü' => plain.push_str("ue"),
            'ß' => plain.push_str("ss"),
            c if c.is_alphanumeric() => plain.push(c),
            _ => plain.push(' '),
        }
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            c if c.is_ascii_alphanumeric() => out.push(c),
            _ => {
                if !out.ends_with('-') {
                    out.push('-')
                }
            }
        }
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_drops_numbers_and_punctuation() {
        assert_eq!(normalize_name("NETFLIX.COM 4711/0815"), "netflix com");
        assert_eq!(
            normalize_name("  Stadtwerke  München GmbH "),
            "stadtwerke münchen gmbh"
        );
    }

    #[test]
    fn slugify_handles_umlauts() {
        assert_eq!(slugify("Küche & Bad"), "kueche-bad");
    }

    #[test]
    fn purpose_tokens_skip_numbers_short_and_generic_words() {
        assert_eq!(
            purpose_tokens("KFN123 Miete 7/2026 Rechnung Wohnungsmiete Güter"),
            vec!["miete", "wohnungsmiete", "gueter"]
        );
        assert_eq!(
            purpose_tokens("D01-0000000 AMZNPrime DE AB12"),
            vec!["amznprime".to_string()]
        );
        assert!(purpose_tokens("Entgelt 7/2026").is_empty());
    }
}
