const MERCHANTS: &[(&str, &[&str])] = &[
    (
        "streaming",
        &[
            "Netflix",
            "Spotify",
            "Disney Plus",
            "Disney+",
            "DAZN",
            "Sky Deutschland",
            "WOW",
            "Joyn",
            "RTL+",
            "Apple Music",
            "Deezer",
            "YouTube Premium",
            "Audible",
            "Crunchyroll",
            "Paramount+",
            "Amazon Prime",
            "Prime Video",
        ],
    ),
    (
        "software",
        &[
            "Apple.com",
            "iCloud",
            "Google Play",
            "Google One",
            "Microsoft",
            "Adobe",
            "Dropbox",
            "1Password",
            "OpenAI",
            "ChatGPT",
            "Anthropic",
            "GitHub",
            "JetBrains",
            "Notion",
            "Proton",
            "Steam",
            "PlayStation",
            "Nintendo",
            "Xbox",
        ],
    ),
    (
        "memberships",
        &[
            "McFit",
            "FitX",
            "Urban Sports",
            "Clever Fit",
            "John Reed",
            "Fitness First",
            "ADAC",
            "Mitgliedsbeitrag",
            "Vereinsbeitrag",
        ],
    ),
    (
        "groceries",
        &[
            "REWE",
            "EDEKA",
            "Lidl",
            "Aldi",
            "Netto",
            "Penny",
            "Kaufland",
            "Norma",
            "Globus",
            "Tegut",
            "Hit Markt",
            "Marktkauf",
            "Alnatura",
            "Denns",
            "Bio Company",
            "Flink",
            "Getir",
            "Picnic",
            "Knuspr",
            "HelloFresh",
        ],
    ),
    (
        "delivery",
        &["Lieferando", "Wolt", "Uber Eats", "Domino's", "Dominos"],
    ),
    (
        "dining",
        &[
            "McDonalds",
            "McDonald's",
            "Burger King",
            "KFC",
            "Subway",
            "Starbucks",
            "Vapiano",
            "Restaurant",
            "Gaststätte",
            "Pizzeria",
            "Café",
            "Cafe",
            "Bäckerei",
            "Backwerk",
            "Kamps",
            "Ditsch",
            "Coffee Fellows",
            "Dean David",
        ],
    ),
    (
        "fuel",
        &[
            "Aral",
            "Shell",
            "Esso",
            "Jet",
            "TotalEnergies",
            "Agip",
            "Avia",
            "Star Tankstelle",
            "Tankstelle",
            "Ionity",
            "EnBW mobility",
            "Tesla Supercharger",
        ],
    ),
    (
        "public-transport",
        &[
            "Deutsche Bahn",
            "DB Vertrieb",
            "DB Fernverkehr",
            "BVG",
            "MVG",
            "MVV",
            "HVV",
            "VBB",
            "RMV",
            "VRS",
            "KVB",
            "Üstra",
            "Rheinbahn",
            "Deutschlandticket",
            "FlixBus",
            "FlixTrain",
        ],
    ),
    (
        "sharing",
        &[
            "Uber",
            "Bolt",
            "FreeNow",
            "Free Now",
            "Share Now",
            "Miles Mobility",
            "Tier Mobility",
            "Lime",
            "Voi",
            "Taxi",
        ],
    ),
    (
        "car",
        &[
            "ATU",
            "Werkstatt",
            "Autohaus",
            "TÜV",
            "Dekra",
            "Parkhaus",
            "Contipark",
            "Apcoa",
            "Kfz-Steuer",
        ],
    ),
    (
        "travel",
        &[
            "Lufthansa",
            "Eurowings",
            "Ryanair",
            "easyJet",
            "Condor",
            "Booking.com",
            "Airbnb",
            "Expedia",
            "Hotel",
            "TUI",
        ],
    ),
    (
        "internet-phone",
        &[
            "Telekom",
            "Vodafone",
            "O2",
            "Telefonica",
            "1&1",
            "Congstar",
            "Freenet",
            "Mobilcom",
            "Klarmobil",
            "Fraenk",
            "Aldi Talk",
            "PYUR",
            "M-net",
            "NetCologne",
            "EWE TEL",
        ],
    ),
    (
        "utilities",
        &[
            "Stadtwerke",
            "Vattenfall",
            "E.ON",
            "EnBW",
            "RWE",
            "Yello",
            "Tibber",
            "Ostrom",
            "LichtBlick",
            "Naturstrom",
            "Polarstern",
            "Octopus Energy",
            "Rundfunkbeitrag",
            "Beitragsservice",
        ],
    ),
    (
        "rent",
        &[
            "Miete",
            "Kaltmiete",
            "Warmmiete",
            "Vonovia",
            "LEG Wohnen",
            "Deutsche Wohnen",
            "Hausverwaltung",
        ],
    ),
    (
        "household",
        &[
            "IKEA",
            "Hornbach",
            "OBI",
            "Bauhaus",
            "Toom",
            "Hagebau",
            "Dehner",
            "Poco",
            "XXXLutz",
            "TEDi",
            "Woolworth",
            "Kodi",
            "Tchibo",
        ],
    ),
    (
        "insurance",
        &[
            "Versicherung",
            "Allianz",
            "HUK",
            "HUK-Coburg",
            "ERGO",
            "AXA",
            "Generali",
            "Debeka",
            "Signal Iduna",
            "R+V",
            "DEVK",
            "Gothaer",
            "Barmenia",
            "Württembergische",
            "HanseMerkur",
            "CosmosDirekt",
            "Cosmos Direkt",
            "Getsafe",
            "Haftpflicht",
        ],
    ),
    (
        "health",
        &[
            "Techniker Krankenkasse",
            "AOK",
            "Barmer",
            "DAK",
            "IKK",
            "Krankenkasse",
        ],
    ),
    (
        "pharmacy",
        &["Apotheke", "DocMorris", "Shop Apotheke", "Medpex"],
    ),
    (
        "doctor",
        &[
            "Arztpraxis",
            "Praxis Dr",
            "Zahnarzt",
            "Physiotherapie",
            "Klinikum",
            "Krankenhaus",
        ],
    ),
    (
        "personal-care",
        &[
            "dm",
            "dm-drogerie",
            "Rossmann",
            "Müller Handels",
            "Mueller Handels",
            "Budni",
            "Douglas",
            "Friseur",
            "Flaconi",
        ],
    ),
    (
        "clothing",
        &[
            "H&M",
            "Zara",
            "Zalando",
            "About You",
            "Primark",
            "C&A",
            "Uniqlo",
            "Peek & Cloppenburg",
            "Deichmann",
            "Snipes",
            "Foot Locker",
            "Esprit",
            "Bershka",
            "Vinted",
        ],
    ),
    (
        "electronics",
        &[
            "MediaMarkt",
            "Media Markt",
            "Saturn",
            "Cyberport",
            "Alternate",
            "Mindfactory",
            "Notebooksbilliger",
            "Conrad",
            "Apple Store",
            "Gravis",
        ],
    ),
    (
        "online-shopping",
        &[
            "Amazon",
            "AMZN",
            "eBay",
            "Otto GmbH",
            "Temu",
            "Shein",
            "AliExpress",
            "Etsy",
            "Galaxus",
            "Kleinanzeigen",
        ],
    ),
    (
        "sports",
        &[
            "Decathlon",
            "Intersport",
            "SportScheck",
            "Bergfreunde",
            "Globetrotter",
        ],
    ),
    (
        "culture",
        &[
            "Eventim",
            "CinemaxX",
            "Cinestar",
            "UCI Kinowelt",
            "Kino",
            "Theater",
            "Museum",
            "Ticketmaster",
        ],
    ),
    (
        "hobbies",
        &["Thalia", "Hugendubel", "Weltbild", "Lego", "Modulor"],
    ),
    (
        "pets",
        &[
            "Fressnapf",
            "Futterhaus",
            "Zooplus",
            "Tierarzt",
            "Tierklinik",
            "Hundesteuer",
        ],
    ),
    (
        "education",
        &[
            "Udemy",
            "Coursera",
            "Volkshochschule",
            "VHS",
            "Semesterbeitrag",
            "Studierendenwerk",
            "Studentenwerk",
            "Universität",
            "Hochschule",
            "Babbel",
            "Duolingo",
        ],
    ),
    (
        "family",
        &[
            "Kita",
            "Kindergarten",
            "Kindertagesstätte",
            "Mytoys",
            "Baby One",
            "Smyths",
        ],
    ),
    (
        "gifts-donations",
        &[
            "Spende",
            "Unicef",
            "Ärzte ohne Grenzen",
            "Greenpeace",
            "WWF",
            "Caritas",
            "Diakonie",
            "Wikimedia",
            "Betterplace",
            "GoFundMe",
        ],
    ),
    ("taxes", &["Finanzamt", "Bundeskasse", "Steuerverwaltung"]),
    (
        "fees",
        &[
            "Kontoführung",
            "Kontoführungsgebühr",
            "Entgelt",
            "Sollzinsen",
            "Dispozinsen",
            "Kartengebühr",
            "Jahresgebühr",
        ],
    ),
    (
        "cash-withdrawal",
        &[
            "Bargeldauszahlung",
            "Bargeld",
            "Geldautomat",
            "GAA",
            "Cash Withdrawal",
            "ATM",
        ],
    ),
    ("salary", &["Gehalt", "Lohn", "Bezüge", "Salary", "Payroll"]),
    (
        "benefits",
        &[
            "Kindergeld",
            "Familienkasse",
            "Elterngeld",
            "Bundesagentur für Arbeit",
            "Arbeitsagentur",
            "Jobcenter",
            "Wohngeld",
            "BAföG",
            "Deutsche Rentenversicherung",
            "Rente",
        ],
    ),
    (
        "investment-income",
        &[
            "Dividende",
            "Ausschüttung",
            "Zinsen",
            "Zinsgutschrift",
            "Habenzinsen",
            "Kupon",
        ],
    ),
    ("rental-income", &["Mieteinnahme", "Mieteinnahmen", "Miete"]),
    (
        "refunds",
        &[
            "Erstattung",
            "Rückerstattung",
            "Gutschrift",
            "Refund",
            "Rückzahlung",
        ],
    ),
    (
        "savings",
        &[
            "Trade Republic",
            "Scalable Capital",
            "Sparplan",
            "Wertpapierkauf",
            "Comdirect",
            "Consorsbank",
            "Flatex",
            "Smartbroker",
            "Bitpanda",
            "Coinbase",
            "Kraken",
        ],
    ),
];

fn tokens(s: &str) -> String {
    let words: Vec<&str> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    format!(" {} ", words.join(" ").to_lowercase())
}

#[derive(Debug, PartialEq)]
pub struct Hit {
    pub name: &'static str,
    pub category: &'static str,
}

pub fn lookup(counterparty: &str, purpose: &str, allowed: impl Fn(&str) -> bool) -> Option<Hit> {
    [tokens(counterparty), tokens(purpose)]
        .iter()
        .find_map(|text| {
            MERCHANTS
                .iter()
                .filter(|(category, _)| allowed(category))
                .find_map(|(category, names)| {
                    names
                        .iter()
                        .filter(|n| text.contains(&tokens(n)))
                        .max_by_key(|n| n.len())
                        .map(|name| Hit { name, category })
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn counterparty_wins_over_purpose_and_filter_applies() {
        assert_eq!(category("Lidl", "Erstattung Pfand"), Some("groceries"));
        assert!(lookup("Spotify AB", "", |c| c != "streaming").is_none());
        assert_eq!(
            lookup("Mieter Meier", "Miete Dezember", |c| c != "rent"),
            Some(Hit {
                name: "Miete",
                category: "rental-income"
            })
        );
        assert_eq!(
            lookup("SPOTIFY AB 4711", "", |_| true).unwrap().name,
            "Spotify"
        );
    }
}
