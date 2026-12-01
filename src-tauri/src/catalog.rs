use std::sync::OnceLock;

const MERCHANTS: &str = include_str!("../data/merchants.csv");
const KEYWORDS: &str = include_str!("../data/keywords.csv");

struct Entry {
    name: &'static str,
    category: &'static str,
    patterns: Vec<String>,
    keyword: bool,
}

fn tokens(s: &str) -> String {
    let words: Vec<&str> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    format!(" {} ", words.join(" ").to_lowercase())
}

fn rows(text: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    text.lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split(';').map(str::trim).collect())
}

fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let merchants = rows(MERCHANTS).map(|cols| {
            let aliases = cols.get(2).copied().unwrap_or_default();
            Entry {
                name: cols[0],
                category: cols.get(1).copied().unwrap_or_default(),
                patterns: std::iter::once(cols[0])
                    .chain(aliases.split('|').filter(|a| !a.trim().is_empty()))
                    .map(tokens)
                    .collect(),
                keyword: false,
            }
        });
        let keywords = rows(KEYWORDS).map(|cols| Entry {
            name: cols[0],
            category: cols.get(1).copied().unwrap_or_default(),
            patterns: vec![tokens(cols[0])],
            keyword: true,
        });
        merchants.chain(keywords).collect()
    })
}

#[derive(Debug, PartialEq)]
pub struct Hit {
    pub name: &'static str,
    pub category: &'static str,
    pub keyword: bool,
}

pub fn lookup(counterparty: &str, purpose: &str, allowed: impl Fn(&str) -> bool) -> Option<Hit> {
    let find = |text: &str, keyword: bool| {
        entries()
            .iter()
            .filter(|e| e.keyword == keyword && allowed(e.category))
            .filter_map(|e| {
                e.patterns
                    .iter()
                    .filter(|p| text.contains(p.as_str()))
                    .map(|p| p.len())
                    .max()
                    .map(|len| (len, e))
            })
            .max_by(|a, b| a.0.cmp(&b.0).then(std::cmp::Ordering::Greater))
            .map(|(_, e)| Hit {
                name: e.name,
                category: e.category,
                keyword: e.keyword,
            })
    };
    [tokens(counterparty), tokens(purpose)]
        .iter()
        .find_map(|text| find(text, false).or_else(|| find(text, true)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn category(counterparty: &str, purpose: &str) -> Option<&'static str> {
        lookup(counterparty, purpose, |_| true).map(|h| h.category)
    }

    #[test]
    fn finds_merchants_as_whole_words() {
        assert_eq!(category("REWE Markt GmbH", ""), Some("groceries"));
        assert_eq!(category("DM-Drogerie Markt", ""), Some("personal-care"));
        assert_eq!(category("Netflix.com", ""), Some("streaming"));
        assert_eq!(category("AMAZON PRIME*AB12", ""), Some("streaming"));
        assert_eq!(
            category("Amazon Payments Europe", ""),
            Some("online-shopping")
        );
        assert_eq!(category("Uber Eats", ""), Some("delivery"));
        assert_eq!(
            category("Arbeitgeber GmbH", "Gehalt November"),
            Some("salary")
        );
        assert_eq!(category("Admiral Club", ""), None);
        assert_eq!(category("Otto Schmidt", "Geburtstag"), None);
        assert_eq!(category("Sabine Müller", ""), None);
    }

    #[test]
    fn counterparty_wins_over_purpose_and_filter_applies() {
        assert_eq!(category("Lidl", "Erstattung Pfand"), Some("groceries"));
        assert!(lookup("Spotify AB", "", |c| c != "streaming").is_none());
        assert_eq!(
            lookup("Mieter Meier", "Miete Dezember", |c| c != "rent"),
            Some(Hit {
                name: "Miete",
                category: "rental-income",
                keyword: true,
            })
        );
        assert_eq!(
            lookup("SPOTIFY AB 4711", "", |_| true).unwrap().name,
            "Spotify"
        );
    }

    #[test]
    fn the_longest_name_wins_and_merchants_beat_keywords() {
        assert_eq!(
            lookup("UBER EATS BV", "", |_| true).unwrap().name,
            "Uber Eats"
        );
        let rewe = lookup("REWE Restaurant", "", |_| true).unwrap();
        assert_eq!((rewe.name, rewe.keyword), ("REWE", false));
        assert!(lookup("Pizzeria Roma", "", |_| true).unwrap().keyword);
        assert_eq!(lookup("DISNEY PLUS", "", |_| true).unwrap().name, "Disney+");
    }

    #[test]
    fn the_data_files_are_valid() {
        let conn = crate::db::open_in_memory();
        let known: HashSet<String> = conn
            .prepare("SELECT id FROM categories")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut seen = HashSet::new();
        for e in entries() {
            assert!(!e.name.is_empty(), "a row without a name");
            assert!(
                known.contains(e.category),
                "{}: unknown category {:?}",
                e.name,
                e.category
            );
            for p in &e.patterns {
                assert!(p.trim().len() >= 2, "{}: pattern too short", e.name);
                assert!(
                    seen.insert((p.clone(), e.keyword, e.category)),
                    "{}: {:?} appears twice",
                    e.name,
                    p
                );
            }
        }
        assert!(entries().iter().filter(|e| !e.keyword).count() > 200);
    }
}
