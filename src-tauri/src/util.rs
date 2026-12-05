pub use mid_core::util::*;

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
