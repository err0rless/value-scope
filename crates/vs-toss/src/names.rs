//! What a stock is called in the language that is spoken. The broker writes English names mostly
//! in capitals, `APPLE INC`, which nobody likes to read.

use vs_core::{Stock, Symbol, is_english};

/// Written in capitals by everybody.
const SHORT: &[&str] = &[
    "ADR", "ADS", "AI", "AG", "AIG", "AMC", "AMD", "AMEX", "ASE", "ASML", "AT&T", "BBVA", "BHP",
    "BNK", "BOE", "BP", "CBOE", "CJ", "CME", "CNH", "CSI", "CVS", "DB", "DGB", "DHL", "DL", "EAFE",
    "EQT", "ESG", "ETF", "ETN", "EU", "EV", "FTSE", "GE", "GS", "HCA", "HD", "HDC", "HMM", "HP",
    "HSBC", "IBK", "IBM", "ICE", "II", "III", "ING", "IPO", "IQVIA", "IT", "IV", "JB", "JPX",
    "JYP", "KB", "KCC", "KKR", "KLA", "KODEX", "KOSDAQ", "KOSPI", "KT", "KT&G", "LA", "LF", "LG",
    "LLC", "LP", "LS", "LX", "MGM", "MLP", "MSCI", "NASDAQ", "NAVER", "NH", "NHN", "NIO", "NOV",
    "NV", "NVIDIA", "NYSE", "OCI", "OLED", "PBR", "PG&E", "PLC", "PNC", "POSCO", "PPL", "PTC",
    "REIT", "RTX", "SA", "SAP", "SE", "SEC", "SK", "SKC", "SM", "SPDR", "SPAC", "STX", "TIGER",
    "TJX", "TKO", "UBS", "UK", "UPS", "US", "USA", "USD", "VF", "VI", "VII", "WTI", "YG",
];

/// Without a vowel, but not written in capitals.
const PLAIN: &[&str] = &[
    "BNCSHRS", "BK", "CL", "CMNTY", "CRP", "DR", "FD", "FDS", "GRP", "GRWTH", "HLDG", "HLDGS",
    "HLTH", "JR", "LTD", "MFG", "MGMT", "MKT", "MKTS", "MR", "MRS", "MT", "MTG", "NTL", "PPTYS",
    "PRTNRS", "PTY", "SR", "ST", "STR", "SVC", "SVCS", "TR", "TRST",
];

const SMALL: &[&str] = &[
    "AND", "AT", "BY", "DE", "FOR", "IN", "OF", "ON", "THE", "TO",
];

/// A name that isn't all in capitals stays as it is.
pub fn tidy(name: &str, symbol: &Symbol) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    if name.chars().any(char::is_lowercase) {
        return words.join(" ");
    }
    let word = |(i, word): (usize, &&str)| match i > 0 && SMALL.contains(word) {
        true => word.to_lowercase(),
        false => parts(word, symbol),
    };
    let words: Vec<String> = words.iter().enumerate().map(word).collect();
    words.join(" ")
}

/// The parts of `COCA-COLA` and `(THE)` begin anew, and those of `AMAZON.COM` and `MACY'S` don't.
fn parts(word: &str, symbol: &Symbol) -> String {
    let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
    if is_short(bare, symbol) {
        return word.into();
    }
    let parts = word.split_inclusive(['-', '/', '(']);
    parts
        .map(|part| {
            let bare = part.trim_matches(|c: char| !c.is_alphanumeric());
            match is_short(bare, symbol) {
                true => part.into(),
                false => capitalized(part),
            }
        })
        .collect()
}

fn is_short(word: &str, symbol: &Symbol) -> bool {
    let has = |letters: &str| word.contains(|c| letters.contains(c));
    let is_initials = word.len() <= 4 && !has("AEIOUY") && !PLAIN.contains(&word);
    let is_symbol = word.len() <= 3 && word == symbol.as_str();
    is_initials || is_symbol || has("&0123456789") || has_dots(word) || SHORT.contains(&word)
}

/// `U.S` and `N.V`.
fn has_dots(word: &str) -> bool {
    word.contains('.') && word.split('.').all(|part| part.chars().count() <= 1)
}

fn capitalized(part: &str) -> String {
    let mut is_first = true;
    let letters = part.chars().flat_map(|c| {
        let is_start = is_first && c.is_alphabetic();
        is_first &= !c.is_alphabetic();
        let small = (!is_start).then(|| c.to_lowercase());
        let large = is_start.then_some(c);
        large.into_iter().chain(small.into_iter().flatten())
    });
    let text: String = letters.collect();
    if text == "Jpmorgan" {
        return "JPMorgan".into();
    }
    // `McDonald's`.
    match text.strip_prefix("Mc") {
        Some(rest) if rest.len() > 3 => format!("Mc{}", capitalized(&rest.to_uppercase())),
        _ => text,
    }
}

/// The name to show. Until there is an English one it is the Korean one.
pub fn spoken(korean: &str, english: Option<&str>, symbol: &Symbol) -> String {
    match english.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) if is_english() => tidy(name, symbol),
        _ => korean.into(),
    }
}

/// The same for a whole stock.
pub fn called(stock: &Stock, english: Option<&str>) -> Stock {
    Stock {
        name: spoken(&stock.name, english, &stock.symbol),
        ..stock.clone()
    }
}

#[cfg(test)]
mod tests {
    use vs_core::{Language, speak_here};

    use super::*;

    #[test]
    fn capitals_become_names() {
        for (symbol, name, seen) in [
            ("AAPL", "APPLE INC", "Apple Inc"),
            ("NVDA", "NVIDIA CORP", "NVIDIA Corp"),
            ("KO", "COCA-COLA CO (THE)", "Coca-Cola Co (The)"),
            ("AMZN", "AMAZON.COM INC", "Amazon.com Inc"),
            ("T", "AT&T INC", "AT&T Inc"),
            ("MCD", "MCDONALD'S CORP", "McDonald's Corp"),
            ("JPM", "JPMORGAN CHASE & CO", "JPMorgan Chase & Co"),
            ("BAC", "BANK OF AMERICA CORP", "Bank of America Corp"),
            ("MMM", "3M CO", "3M Co"),
            ("TSM", "TSMC LTD ADR", "TSMC Ltd ADR"),
            ("ARM", "ARM HOLDINGS PLC", "ARM Holdings PLC"),
            ("000660", "SK HYNIX", "SK Hynix"),
            ("USB", "U.S. BANCORP", "U.S. Bancorp"),
            ("KVUE", "KENVUE  INC.", "Kenvue Inc."),
            ("005930", "SamsungElec", "SamsungElec"),
            ("SPY", "SPDR S&P 500 ETF TRUST", "SPDR S&P 500 ETF Trust"),
        ] {
            assert_eq!(tidy(name, &Symbol::new(symbol)), seen);
        }
    }

    #[test]
    fn a_name_is_in_the_language_that_is_spoken() {
        let apple = Symbol::new("AAPL");
        assert_eq!(spoken("애플", Some("APPLE INC"), &apple), "애플");
        speak_here(Language::English);
        assert_eq!(spoken("애플", Some("APPLE INC"), &apple), "Apple Inc");
        for none in [None, Some(""), Some(" ")] {
            assert_eq!(spoken("애플", none, &apple), "애플");
        }
    }
}
