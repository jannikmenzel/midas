use rusqlite::{params, Connection};

use crate::error::AppResult;
use crate::util::fold;

const INTERMEDIARIES: &[&str] = &["paypal", "klarna"];
const PURCHASE_AT: &[&str] = &["ihr einkauf bei ", "your purchase at "];
const LEGAL_FORMS: &[&str] = &[
    "gmbh", "mbh", "ag", "se", "kg", "ohg", "ug", "ev", "e v", "gbr", "kgaa", "co", "aoer", "aor",
    "sa", "s a", "sarl", "s a r l", "sca", "s c a", "bv", "b v", "nv", "n v", "ltd", "llc", "inc",
    "plc", "spa", "srl", "ab", "as", "oy",
];

fn purchase_at(purpose: &str) -> Option<String> {
    let lower = purpose.to_lowercase();
    PURCHASE_AT.iter().find_map(|marker| {
        let start = lower.find(marker)? + marker.len();
        let rest = purpose.get(start..)?;
        let end = rest.find([',', '/', ';']).unwrap_or(rest.len());
        let name = rest[..end].trim();
        (!name.is_empty()).then(|| name.to_string())
    })
}

fn terminal_name(raw: &str) -> &str {
    if let Some(i) = raw.find("//") {
        return &raw[..i];
    }
    let parts: Vec<&str> = raw.split('/').collect();
    let country = parts
        .last()
        .is_some_and(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_uppercase()));
    if parts.len() >= 3 && country {
        return parts[0];
    }
    raw
}

fn is_legal_form(words: &[&str]) -> bool {
    LEGAL_FORMS.contains(&fold(&words.join(" ")).as_str())
}

fn shouting(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() > 3 && letters.iter().all(|c| c.is_uppercase())
}

fn tidy_case(word: &str) -> String {
    if word.chars().filter(|c| c.is_alphabetic()).count() <= 3 {
        return word.to_string();
    }
    let mut out = String::new();
    let mut start = true;
    for c in word.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = !c.is_alphanumeric() && c != '\'';
    }
    out
}

fn expand_umlauts(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'Ä' => out.push_str("AE"),
            'Ö' => out.push_str("OE"),
            'Ü' => out.push_str("UE"),
            _ => out.push(c),
        }
    }
    out
}

fn german_umlauts(raw: &str) -> String {
    let expanded = expand_umlauts(raw);
    expanded
        .split_whitespace()
        .map(|word| {
            let chars: Vec<char> = word.chars().collect();
            if chars.iter().filter(|c| c.is_alphabetic()).count() < 5 {
                return word.to_string();
            }
            let mut out = String::with_capacity(word.len());
            let mut i = 0;
            while i < chars.len() {
                let pair = chars.get(i + 1).copied().map(|next| (chars[i], next));
                let umlaut = match pair {
                    Some((a, b)) if matches!(a, 'a' | 'A') && matches!(b, 'e' | 'E') => {
                        Some(('ä', 'Ä'))
                    }
                    Some((o, e)) if matches!(o, 'o' | 'O') && matches!(e, 'e' | 'E') => {
                        Some(('ö', 'Ö'))
                    }
                    Some((u, e)) if matches!(u, 'u' | 'U') && matches!(e, 'e' | 'E') => {
                        Some(('ü', 'Ü'))
                    }
                    _ => None,
                };
                if let Some((lower, upper)) = umlaut {
                    let before = i.checked_sub(1).and_then(|j| chars.get(j)).copied();
                    let after = chars.get(i + 2).copied();
                    let ending: String = chars[i + 2..].iter().collect::<String>().to_lowercase();
                    let skip = matches!(pair, Some(('u' | 'U', 'e' | 'E')))
                        && before.is_some_and(|c| {
                            matches!(
                                c,
                                'a' | 'A'
                                    | 'e'
                                    | 'E'
                                    | 'i'
                                    | 'I'
                                    | 'o'
                                    | 'O'
                                    | 'u'
                                    | 'U'
                                    | 'q'
                                    | 'Q'
                            )
                        })
                        || matches!(pair, Some(('a' | 'A', 'e' | 'E')))
                            && i > 0
                            && after.is_some_and(|c| matches!(c, 'r' | 'R'))
                        || i > 0 && matches!(ending.as_str(), "l" | "ll");
                    if skip {
                        out.push(chars[i]);
                        i += 1;
                    } else {
                        let shout = (before.is_none() && chars[i].is_uppercase())
                            || (before.is_some_and(|c| c.is_uppercase())
                                && after.is_some_and(|c| c.is_uppercase()));
                        out.push(if shout { upper } else { lower });
                        i += 2;
                    }
                } else {
                    out.push(chars[i]);
                    i += 1;
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn trim_fragments<'a>(words: &'a [&'a str]) -> &'a [&'a str] {
    let mut end = words.len();
    loop {
        if end <= 1 {
            break;
        }
        let last = words[end - 1];
        if last.eq_ignore_ascii_case("re") {
            end -= 1;
        } else if end > 2 && last.chars().count() == 1 && words[end - 2] == "-" {
            end -= 2;
        } else {
            break;
        }
    }
    &words[..end]
}

pub fn restore(raw: &str) -> String {
    let unfolded = german_umlauts(raw.trim());
    let words: Vec<&str> = unfolded.split_whitespace().collect();
    trim_fragments(&words).join(" ")
}

fn clean(raw: &str) -> Option<String> {
    let restored = restore(raw);
    let entity = terminal_name(&restored);
    let entity = entity.split(',').next().unwrap_or(entity);
    let mut words: Vec<&str> = entity
        .split_whitespace()
        .filter(|w| !w.chars().all(|c| c.is_ascii_digit()))
        .collect();
    'trim: while words.len() > 1 {
        for n in (1..=3.min(words.len() - 1)).rev() {
            if is_legal_form(&words[words.len() - n..]) {
                words.truncate(words.len() - n);
                continue 'trim;
            }
        }
        break;
    }
    let loud = shouting(&words.join(" "));
    let joined = words
        .iter()
        .map(|w| if loud { tidy_case(w) } else { w.to_string() })
        .collect::<Vec<_>>()
        .join(" ");
    let name = joined
        .trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, ')' | '+' | '\''))
        .trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn purpose_name(purpose: &str) -> Option<String> {
    let words: Vec<&str> = purpose
        .split_whitespace()
        .take_while(|w| !w.chars().any(|c| c.is_ascii_digit()))
        .take(3)
        .collect();
    clean(&words.join(" "))
}

pub fn suggest(counterparty: &str, purpose: &str) -> Option<String> {
    let folded = fold(counterparty);
    if INTERMEDIARIES
        .iter()
        .any(|i| folded.split(' ').any(|w| w == *i))
    {
        if let Some(merchant) = purchase_at(purpose) {
            return clean(&merchant);
        }
    }
    clean(counterparty).or_else(|| purpose_name(purpose))
}

pub fn key(name: &str) -> String {
    fold(name)
        .split(' ')
        .filter(|w| {
            !w.is_empty() && !w.chars().all(|c| c.is_ascii_digit()) && !LEGAL_FORMS.contains(w)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn reclean(conn: &Connection) -> AppResult<()> {
    let targets = [
        ("contracts", "name"),
        ("contracts", "match_counterparty"),
        ("rules", "name"),
        ("rules", "match_counterparty"),
        ("rules", "set_name"),
    ];
    for (table, column) in targets {
        let sql = format!("SELECT id, {column} FROM {table} WHERE {column} IS NOT NULL");
        let mut stmt = conn.prepare(&sql)?;
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        drop(stmt);
        for (id, raw) in rows {
            let next = restore(&raw);
            if next != raw {
                let sql = format!("UPDATE {table} SET {column} = ?2 WHERE id = ?1");
                conn.execute(&sql, params![id, next])?;
            }
        }
    }
    crate::rules::reapply(conn)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(cp: &str) -> Option<String> {
        suggest(cp, "")
    }

    #[test]
    fn card_terminal_formats_keep_the_shop() {
        assert_eq!(
            s("4711 BAECKEREI MUSTER//BERLIN/DE").as_deref(),
            Some("Bäckerei Muster")
        );
        assert_eq!(
            s("Drogerie Beispiel/Hauptstr. 1/Hamburg/DE").as_deref(),
            Some("Drogerie Beispiel")
        );
        assert_eq!(
            s("Auf der Heide 12/34").as_deref(),
            Some("Auf der Heide 12/34")
        );
    }

    #[test]
    fn legal_forms_numbers_and_departments_go() {
        assert_eq!(
            s("Beispiel Versand GmbH").as_deref(),
            Some("Beispiel Versand")
        );
        assert_eq!(
            s("MUSTER EU S.A R.L., NIEDERLASSUNG DEUTSCHLAND").as_deref(),
            Some("Muster EU")
        );
        assert_eq!(
            s("Stadtwerk Musterstadt, AoeR").as_deref(),
            Some("Stadtwerk Musterstadt")
        );
        assert_eq!(
            s("00123 BURGER BEISPIEL").as_deref(),
            Some("Burger Beispiel")
        );
        assert_eq!(
            s("GmbH").as_deref(),
            Some("GmbH"),
            "a name is never removed completely"
        );
    }

    #[test]
    fn shouting_becomes_normal_case_but_short_acronyms_stay() {
        assert_eq!(
            s("BEISPIEL MARKT-HALLE").as_deref(),
            Some("Beispiel Markt-Halle")
        );
        assert_eq!(s("ABC Beispiel").as_deref(), Some("ABC Beispiel"));
        assert_eq!(
            s("ABCD Beispiel").as_deref(),
            Some("ABCD Beispiel"),
            "an acronym in a normal name stays"
        );
        assert_eq!(s("Erika Mustermann").as_deref(), Some("Erika Mustermann"));
    }

    #[test]
    fn payment_providers_name_the_shop_from_the_purpose() {
        assert_eq!(
            suggest(
                "PayPal Europe S.a.r.l. et Cie S.C.A",
                "1031/PP.1234.PP/. Beispiel Shop, Ihr Einkauf bei Beispiel Shop"
            )
            .as_deref(),
            Some("Beispiel Shop")
        );
        assert_eq!(
            suggest("Klarna Bank AB", "Your purchase at Muster Moden").as_deref(),
            Some("Muster Moden")
        );
        assert_eq!(
            suggest(
                "PayPal Europe S.a.r.l. et Cie S.C.A",
                "PP.1234.PP/ABBUCHUNG VOM PAYPAL-KONTO"
            )
            .as_deref(),
            Some("PayPal Europe S.a.r.l. et Cie")
        );
        assert_eq!(s(""), None);
    }

    #[test]
    fn long_purposes_without_a_counterparty_get_a_short_name() {
        assert_eq!(
            suggest("", "Abrechnung 30.12.2024 siehe Anlage Abrechnung 30.12.2024 Information zur Abrechnung").as_deref(),
            Some("Abrechnung")
        );
        assert_eq!(
            suggest("", "Zahlung im Einzugsverfahren mit Zahlungsrechnung").as_deref(),
            Some("Zahlung im Einzugsverfahren")
        );
    }

    #[test]
    fn keys_group_spellings_of_one_merchant() {
        assert_eq!(key("Beispiel Markt GmbH"), key("BEISPIEL MARKT"));
        assert_eq!(key("Muster-Bäck 0042"), key("muster baeck"));
        assert_ne!(key("Beispiel Markt"), key("Beispiel Mode"));
    }

    #[test]
    fn bank_fragments_do_not_become_part_of_the_name() {
        assert_eq!(
            s("Muster Restaurant Musterstadt - H").as_deref(),
            Some("Muster Restaurant Musterstadt")
        );
        assert_eq!(s("Kantine Muster re").as_deref(), Some("Kantine Muster"));
        assert_eq!(
            suggest(
                "Muster Restaurant",
                "1000000000001/. Muster Restaurant Musterstadt - H, Ihr Einkauf bei Muster Restaurant Musterstadt - H"
            )
            .as_deref(),
            Some("Muster Restaurant")
        );
    }

    #[test]
    fn migration_recleans_stored_names() {
        let conn = crate::db::open_in_memory();
        conn.execute(
            "INSERT INTO accounts (id, name, kind, created_at) VALUES ('giro', 'Giro', 'checking', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO transactions (id, account_id, date, amount_cents, counterparty, created_at, updated_at)
             VALUES ('t1', 'giro', '2026-11-17', -1000, 'Muster Haeuser  Musterstadt', '2026-01-01', '2026-01-01'),
                    ('t2', 'giro', '2026-11-18', -2000, 'Musterär Allgemeine Vers', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO contracts (id, name, account_id, amount_cents, frequency, first_due, match_counterparty, created_at, updated_at)
             VALUES ('c1', 'Muster Haeuser  Musterstadt', 'giro', 67500, 'quarterly', '2026-01-26', 'Muster Haeuser  Musterstadt', '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        reclean(&conn).unwrap();
        let tx: (String, String) = conn
            .query_row(
                "SELECT counterparty, name FROM transactions WHERE id = 't1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            tx.0, "Muster Haeuser  Musterstadt",
            "the bank text stays as it was"
        );
        assert_eq!(tx.1, "Muster Häuser Musterstadt");
        let healed: String = conn
            .query_row("SELECT name FROM transactions WHERE id = 't2'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(healed, "Musteraer Allgemeine Vers");
        let contract: (String, String) = conn
            .query_row(
                "SELECT name, match_counterparty FROM contracts WHERE id = 'c1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(contract.0, "Muster Häuser Musterstadt");
        assert_eq!(contract.1, "Muster Häuser Musterstadt");
    }

    #[test]
    fn transliterated_umlauts_come_back() {
        assert_eq!(
            s("Muster Haeuser  Musterstadt gGmbH").as_deref(),
            Some("Muster Häuser Musterstadt gGmbH")
        );
        assert_eq!(
            s("Baeckerei Beispiel").as_deref(),
            Some("Bäckerei Beispiel")
        );
        assert_eq!(s("MUSTER STRASSE 12").as_deref(), Some("Muster Strasse"));
        assert_eq!(s("Musterfirma GmbH").as_deref(), Some("Musterfirma"));
        assert_eq!(
            s("Musterversicherung").as_deref(),
            Some("Musterversicherung")
        );
        assert_eq!(s("Aerztehaus").as_deref(), Some("Ärztehaus"));
        assert_eq!(
            s("Beispiel Markt Musterstadt/An der Musterstr. 1/Musterstadt/DE").as_deref(),
            Some("Beispiel Markt Musterstadt")
        );
    }

    #[test]
    fn names_with_ae_or_ue_before_a_final_l_stay() {
        assert_eq!(s("Michael Beispiel").as_deref(), Some("Michael Beispiel"));
        assert_eq!(s("Manuel Muster").as_deref(), Some("Manuel Muster"));
        assert_eq!(s("Aktuell Verlag").as_deref(), Some("Aktuell Verlag"));
        assert_eq!(s("Mueller Muster").as_deref(), Some("Müller Muster"));
    }

    #[test]
    fn wrong_umlauts_heal_themselves() {
        assert_eq!(s("Musterqüt").as_deref(), Some("Musterquet"));
        assert_eq!(
            s("Musterär Allgemeine Vers").as_deref(),
            Some("Musteraer Allgemeine Vers")
        );
        assert_eq!(
            s("Beispiel Markt Muesterstadt/An der Musterstr. 1/Musterstadt/DE").as_deref(),
            Some("Beispiel Markt Müsterstadt")
        );
        assert_eq!(s("Bäckerei Muster").as_deref(), Some("Bäckerei Muster"));
    }

    #[test]
    fn restoring_twice_changes_nothing() {
        for raw in [
            "Muster Haeuser  Musterstadt gGmbH",
            "Baeckerei Beispiel",
            "Gluecksklee",
            "Musterqüt",
            "Musterär Allgemeine Vers",
            "Kantine Muster re",
            "Muster Restaurant Musterstadt - H",
        ] {
            assert_eq!(restore(&restore(raw)), restore(raw), "{raw}");
        }
    }
}
