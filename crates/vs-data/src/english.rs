//! How titles in English are read, and what to search for to get them. Everything else about news
//! is the same in both languages and in `news.rs` and `subject.rs`.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use vs_core::{Sector, Theme};

/// Where a word stands in a title. One that is written small matches whatever the letters are, and
/// others only as they are: `Fed` isn't `fed`. One of several things is the same word.
pub fn place(title: &str, word: &str) -> Option<usize> {
    let is_any = !word.contains(char::is_uppercase);
    // Keeps the places of the letters.
    let lower = is_any.then(|| title.to_ascii_lowercase());
    let text = lower.as_deref().unwrap_or(title);
    let is_letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let found = text.match_indices(word).find(|(at, _)| {
        let after = &text[at + word.len()..];
        let after = after.strip_prefix('s').unwrap_or(after);
        !is_letter(text[..*at].chars().next_back())
            && (!is_letter(after.chars().next())
                || !is_letter(text[at + word.len()..].chars().next()))
    });
    found.map(|(at, _)| at)
}

pub fn has(title: &str, words: &[&str]) -> bool {
    words.iter().any(|word| place(title, word).is_some())
}

/// Without what looks like a word that matters and isn't one: the exchange of a stock in
/// `(NASDAQ:AAPL)`, and a chip that is blue.
pub fn cleaned(title: &str) -> String {
    let words = title.split(' ').filter(|word| {
        let word = word.trim_start_matches('(');
        let exchange = word.split_once(':').filter(|(_, code)| !code.is_empty());
        !exchange.is_some_and(|(name, _)| {
            let name = name.to_ascii_uppercase();
            name.starts_with("NASDAQ") || name.starts_with("NYSE")
        })
    });
    let words = words.collect::<Vec<_>>().join(" ");
    ["blue", "Blue"].iter().fold(words, |text, blue| {
        let text = text.replace(&format!("{blue}-chip"), blue);
        let text = text.replace(&format!("{blue}-Chip"), blue);
        text.replace(&format!("{blue} chip"), blue)
    })
}

/// Pages of prices, posts of users, and what law firms and machines write about every stock.
const NOISE: &[&str] = &[
    "stock quote",
    "stock price and data",
    "stock price, news",
    "stock price prediction",
    "seasonals chart",
    " for nasdaq:",
    " for nyse:",
    " for oanda:",
    "shares sold by",
    "shares bought by",
    "shares acquired by",
    "shares purchased by",
    "class action",
    "investor alert",
    "shareholder alert",
    "investors with losses",
    "law firm",
    "law offices",
    "editorial:",
    "opinion:",
    "[opinion]",
    "[editorial]",
    "[photo]",
    "horoscope",
    "obituary",
    "stocks to buy",
    "make you a millionaire",
    "best cd rates",
    "refinance",
];

pub fn is_noise(title: &str) -> bool {
    let title = title.to_ascii_lowercase();
    NOISE.iter().any(|noise| title.contains(noise))
}

/// Google names some publishers in Korean, even those of articles in English.
pub fn publisher(name: &str) -> Option<&'static str> {
    Some(match name {
        "연합뉴스" => "Yonhap News",
        "조선일보" => "The Chosun Ilbo",
        "중앙일보" => "JoongAng Ilbo",
        "동아일보" => "The Dong-A Ilbo",
        "한국경제" => "Hankyung",
        "매일경제" => "Maeil Business",
        "서울경제" => "Seoul Economic Daily",
        "헤럴드경제" => "Herald Business",
        "아시아경제" => "Asia Business Daily",
        "재경일보" => "Jaekyung Ilbo",
        "머니투데이" => "Money Today",
        "이데일리" => "Edaily",
        "뉴시스" => "Newsis",
        "뉴스1" => "News1",
        "한겨레" => "The Hankyoreh",
        "경향신문" => "Kyunghyang Shinmun",
        "스포츠조선" => "Sports Chosun",
        "朝日新聞" => "The Asahi Shimbun",
        _ => return None,
    })
}

/// What a company is called without its legal form, its class of shares and its receipt:
/// `Alphabet Inc. Class A` is `Alphabet`.
pub fn company(name: &str) -> String {
    const ENDS: &[&str] = &[
        "inc",
        "incorporated",
        "corp",
        "corporation",
        "co",
        "company",
        "companies",
        "ltd",
        "limited",
        "llc",
        "lp",
        "plc",
        "nv",
        "sa",
        "ag",
        "se",
        "adr",
        "ads",
        "class",
        "common",
        "ordinary",
        "shares",
        "stock",
        "pref",
        "preferred",
        "pfd",
        "a",
        "b",
        "c",
        "and",
        "&",
        "",
    ];
    let name = name.split_once('(').map_or(name, |(name, _)| name).trim();
    let mut words: Vec<&str> = name.split_whitespace().collect();
    if words.len() > 1 && words[0] == "The" {
        words.remove(0);
    }
    while words.len() > 1 {
        let last = words[words.len() - 1].replace(['.', ','], "");
        let last = last.to_ascii_lowercase();
        // `1P` and `2PB` are preferred shares in Korea.
        let digits = last.trim_start_matches(|c: char| c.is_ascii_digit());
        let is_preferred = digits.len() < last.len() && matches!(digits, "p" | "pb");
        if !is_preferred && !ENDS.contains(&last.as_str()) {
            break;
        }
        words.pop();
    }
    let name = words.join(" ");
    let name = name.trim_end_matches([',', ' ']);
    name.strip_suffix(".com").unwrap_or(name).to_owned()
}

/// What titles call a company with a longer name.
fn short(name: &str) -> Option<&str> {
    const KNOWN: &[(&str, &str)] = &[
        ("Advanced Micro Devices", "AMD"),
        ("Alphabet", "Google"),
        ("Bank of America", "BofA"),
        ("Berkshire Hathaway", "Berkshire"),
        ("Exxon Mobil", "Exxon"),
        ("International Business Machines", "IBM"),
        ("JPMorgan Chase", "JPMorgan"),
        ("Samsung Electronics", "Samsung"),
        ("Taiwan Semiconductor", "TSMC"),
        ("Taiwan Semiconductor Manufacturing", "TSMC"),
        ("Walt Disney", "Disney"),
    ];
    const KINDS: &[&str] = &[
        "Group",
        "Holding",
        "Holdings",
        "Pharmaceuticals",
        "Platforms",
        "Technologies",
        "Technology",
        "Therapeutics",
    ];
    /// Alone these are everything and nothing.
    const VAGUE: &[&str] = &[
        "American",
        "Applied",
        "First",
        "General",
        "Global",
        "Liberty",
        "National",
        "United",
        "Universal",
    ];
    let known = KNOWN
        .iter()
        .find(|(long, _)| long.eq_ignore_ascii_case(name));
    if let Some((_, short)) = known {
        return Some(short);
    }
    let (bare, last) = name.rsplit_once(' ')?;
    let is_clear = bare.contains(' ') || (bare.len() > 3 && !VAGUE.contains(&bare));
    (KINDS.contains(&last) && is_clear).then_some(bare)
}

/// Others of the group of Samsung, which [`short`] doesn't mean.
const OTHER_SAMSUNG: &[&str] = &[
    "Biologics",
    "C&T",
    "Card",
    "Display",
    "E&A",
    "Electro",
    "Engineering",
    "Epis",
    "Fire",
    "Heavy",
    "Life",
    "Lions",
    "SDI",
    "SDS",
    "Securities",
];

/// Where a title names a company. `target` and `Price Target` aren't `Target`.
pub fn name_place(title: &str, name: &str) -> Option<usize> {
    let of = |name: &str| {
        let (lower, wanted) = (title.to_ascii_lowercase(), name.to_ascii_lowercase());
        let is_small = name.starts_with(char::is_lowercase);
        let found = lower.match_indices(&wanted).find(|(at, _)| {
            let (before, here) = title.split_at(*at);
            let after = &here[name.len()..];
            let word = after.trim_start().split([' ', '-', ',', '’', '\'']).next();
            let is_other = match name {
                "Target" => {
                    let words = ["Price", "Analyst", "Upside", "Downside", "Value"];
                    words.iter().any(|word| before.trim_end().ends_with(word))
                }
                "Samsung" => word.is_some_and(|word| OTHER_SAMSUNG.contains(&word)),
                _ => false,
            };
            !before
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
                && !after.chars().next().is_some_and(char::is_alphanumeric)
                && (is_small || !here.starts_with(char::is_lowercase))
                && !is_other
        });
        found.map(|(at, _)| at)
    };
    if name.chars().count() < 2 {
        return None;
    }
    let all = [Some(name), short(name)].into_iter().flatten();
    all.filter_map(of).min()
}

/// What to ask a search for to get articles about a company that matter to who owns it.
pub fn query(name: &str) -> String {
    let name = name.replace('"', "");
    // `Samsung` alone is about phones and dryers.
    let short = short(&name).filter(|short| *short != "Samsung");
    let names = match short {
        Some(short) => format!("(\"{name}\" OR \"{short}\")"),
        None => format!("\"{name}\""),
    };
    format!("{names} (stock OR shares OR earnings OR profit) when:2d")
}

pub fn query_of_theme(theme: Theme) -> String {
    let words = match theme {
        Theme::America => {
            "(\"Wall Street\" OR \"S&P 500\" OR \"Dow Jones\") \
             (stocks OR shares) (close OR rise OR fall OR rally OR slide)"
        }
        Theme::Korea => "(KOSPI OR KOSDAQ OR \"Seoul shares\")",
        Theme::Rates => {
            "(\"Federal Reserve\" OR \"interest rates\" OR \"Treasury yields\" OR \"Bank of Korea\")"
        }
        Theme::Growth => {
            "(inflation OR \"consumer prices\" OR recession OR GDP OR \"jobs report\" OR \
             \"jobless claims\") (Fed OR economy OR markets)"
        }
        Theme::Currency => {
            "(\"Korean won\" OR \"dollar index\" OR \"US dollar\" OR yen) \
             (currency OR forex OR \"exchange rate\")"
        }
        Theme::Trade => {
            "(tariffs OR \"trade war\" OR \"trade surplus\" OR \"South Korea exports\")"
        }
        Theme::Materials => "(\"oil prices\" OR \"crude oil\" OR OPEC OR \"gold prices\")",
    };
    format!("{words} when:1d")
}

pub fn query_of_sector(sector: Sector) -> String {
    let names = match sector {
        Sector::Chips => "semiconductor OR HBM OR chipmaker",
        Sector::Software => "AI OR \"data center\" OR \"cloud computing\"",
        Sector::Cars => "automaker OR EV OR robotaxi",
        Sector::Batteries => "\"battery maker\" OR lithium OR \"EV battery\"",
        Sector::Energy => "\"nuclear power\" OR refiner OR solar OR LNG",
        Sector::Health => "pharma OR biotech OR FDA",
        Sector::Finance => "\"bank stocks\" OR brokerage OR insurer",
        Sector::Defense => {
            "\"defense industry\" OR \"defense contractor\" OR shipbuilding OR aerospace"
        }
        Sector::Crypto => "bitcoin OR ethereum OR stablecoin",
        Sector::Consumer => "retailer OR cosmetics OR \"K-beauty\"",
        Sector::Property => "homebuilder OR \"real estate\" OR REIT",
    };
    format!(
        "({names}) (shares OR earnings OR orders OR exports OR tariffs OR surge OR plunge) when:1d"
    )
}

/// The words that say what a title is about, as numbers. Pairs of letters would say nothing:
/// most titles in English share a half of them.
pub fn words(title: &str) -> HashSet<u64> {
    const EMPTY: &[&str] = &[
        "after", "amid", "and", "are", "been", "but", "could", "for", "from", "has", "have",
        "here", "how", "into", "its", "new", "news", "not", "over", "say", "share", "stock",
        "than", "that", "the", "their", "this", "was", "what", "when", "will", "with", "why",
        "you", "your",
    ];
    let title = title.to_lowercase().replace(['\'', '’'], " ");
    let words = title.split(|c: char| !c.is_alphanumeric());
    let words = words.map(|word| word.strip_suffix('s').unwrap_or(word));
    let words = words.filter(|word| {
        let is_number = word.starts_with(|c: char| c.is_ascii_digit());
        word.len() > 2 && !is_number && !EMPTY.contains(word)
    });
    let number = |word: &str| {
        let mut hasher = DefaultHasher::new();
        word.hash(&mut hasher);
        hasher.finish()
    };
    words.map(number).collect()
}

/// `$6.8 billion` and `35%`. What is small or a year says nothing.
pub fn amounts(title: &str) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut rest = title;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        rest = &rest[start..];
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','));
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        let number = number.trim_end_matches(['.', ',']).replace(',', "");
        let unit: String = after
            .trim_start_matches([' ', '-'])
            .chars()
            .take_while(|c| c.is_alphabetic() || *c == '%')
            .collect();
        let unit = match unit.to_ascii_lowercase().as_str() {
            "%" | "percent" | "pct" if number.len() > 1 => "%",
            "trillion" | "tn" | "tr" | "t" => "T",
            "billion" | "bn" | "b" => "B",
            "million" | "mn" | "m" => "M",
            _ => "",
        };
        if !unit.is_empty() {
            found.insert(format!("{number}{unit}"));
        }
        rest = after;
    }
    found
}

/// The exchanges whose day a title sums up: those of America or of Korea.
pub fn summed_up(title: &str) -> Option<&'static str> {
    const WAYS: &[&str] = &[
        "climb", "close", "dip", "drop", "edge", "end", "fall", "fell", "finish", "gain", "higher",
        "jump", "lower", "mixed", "open", "plunge", "rallie", "rally", "rebound", "retreat",
        "rise", "rose", "settle", "sink", "slide", "slip", "surge", "tumble",
    ];
    const AMERICA: &[&str] = &[
        "dow ",
        "dow,",
        "nasdaq ",
        "nasdaq,",
        "s&p 500",
        "stock market ",
        "stocks ",
        "u.s. stocks ",
        "us stocks ",
        "wall street ",
        "wall street’s ",
        "wall street's ",
    ];
    const KOREA: &[&str] = &[
        "kospi ",
        "korean shares ",
        "korean stocks ",
        "seoul shares ",
        "seoul stocks ",
        "south korean shares ",
        "south korean stocks ",
        "south korea's kospi ",
        "south korea’s kospi ",
    ];
    let lower = title.to_lowercase();
    let starts = |with: &[&str]| with.iter().any(|name| lower.starts_with(name));
    let name = match () {
        () if starts(KOREA) => "KOSPI",
        () if starts(AMERICA) => "Wall Street",
        () => return None,
    };
    has(title, WAYS).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_other_words_dont_count() {
        assert!(has("Chips lead exports", &["chip"]));
        assert!(!has("Microchipped cats", &["chip"]));
        assert!(has("In the Fed’s mind", &["Fed"]));
        assert!(!has("Investors are fed up", &["Fed"]));
        assert!(!has(
            &cleaned("Apple (NASDAQ:AAPL) opens a shop"),
            &["Nasdaq"]
        ));
        assert!(!has(&cleaned("Blue-chip funds"), &["chip"]));
    }

    #[test]
    fn companies_are_called_as_in_titles() {
        for (name, bare) in [
            ("Alphabet Inc. Class A", "Alphabet"),
            ("Alphabet A", "Alphabet"),
            ("Amazon.com, Inc.", "Amazon"),
            ("The Coca-Cola Company", "Coca-Cola"),
            ("Eli Lilly and Company", "Eli Lilly"),
            ("JPMorgan Chase & Co.", "JPMorgan Chase"),
            ("ASML Holding N.V. (ADR)", "ASML Holding"),
            ("Samsung Electronics Co., Ltd.", "Samsung Electronics"),
            ("Hyundai Motor 2PB", "Hyundai Motor"),
            ("Visa Inc. Class A Common Stock", "Visa"),
        ] {
            assert_eq!(company(name), bare);
        }
        let names = |title, name| name_place(title, name).is_some();
        assert!(names("Nvidia's supply chain", "NVIDIA"));
        assert!(names(
            "TSMC beats forecasts",
            "Taiwan Semiconductor Manufacturing"
        ));
        assert!(names("Micron soars 138%", "Micron Technology"));
        assert!(names(
            "Samsung, SK hynix set a record",
            "Samsung Electronics"
        ));
        assert!(!names("Samsung SDI cuts output", "Samsung Electronics"));
        assert!(!names("NKE: Barclays Raises Price Target", "Target"));
        assert!(!names("Why does the Fed target 2%?", "Target"));
        assert!(names("Why Has Target Stock Gone Up?", "Target"));
    }

    #[test]
    fn amounts_have_the_same_form() {
        let all = amounts("Nvidia to invest $6.8 billion, up 35% in 2026");
        assert_eq!(all, HashSet::from(["6.8B".into(), "35%".into()]));
        assert_eq!(amounts("$6.8bn"), HashSet::from(["6.8B".into()]));
    }

    #[test]
    fn a_day_is_summed_up_by_who_starts_with_it() {
        let america = Some("Wall Street");
        assert_eq!(summed_up("Stocks Settle Lower as Oil Surges"), america);
        assert_eq!(summed_up("S&P 500, Nasdaq close at records"), america);
        assert_eq!(summed_up("KOSPI falls for a third day"), Some("KOSPI"));
        assert_eq!(summed_up("Wall Street sees 84% upside in ServiceNow"), None);
        assert_eq!(summed_up("Nvidia rises as Wall Street cheers"), None);
    }
}
