//! All stocks of both countries, to search in. Loaded once a day.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use vs_core::{Country, Stock, Symbol};

use crate::names;
use crate::wire::{Kind, Listing};

/// More than anyone reads.
const MOST: usize = 50;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub symbol: Symbol,
    pub name: String,
    pub market: String,
    pub is_etf: bool,
    /// The list doesn't have it, so it is asked for afterwards. `None` until then, and empty
    /// if there is none.
    pub english: Option<String>,
    /// `None` in lists of earlier versions.
    #[serde(default)]
    pub kind: Option<Kind>,
}

impl Entry {
    pub fn of(stock: &Stock, english: Option<String>) -> Self {
        Self {
            symbol: stock.symbol.clone(),
            name: stock.name.clone(),
            market: stock.market.clone(),
            is_etf: stock.is_etf,
            english,
            kind: None,
        }
    }

    /// The name to show.
    pub fn called(&self) -> String {
        names::spoken(&self.name, self.english.as_deref(), &self.symbol)
    }

    fn stock(&self) -> Stock {
        Stock {
            symbol: self.symbol.clone(),
            name: self.called(),
            market: self.market.clone(),
            currency: self.symbol.country().currency(),
            shares_outstanding: None,
            is_etf: self.is_etf,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Directory {
    /// When it was loaded.
    pub day: Option<NaiveDate>,
    pub entries: Vec<Entry>,
}

impl Directory {
    /// Takes a new list, but keeps the English names, which hardly ever change.
    pub fn renew(&mut self, day: NaiveDate, mut entries: Vec<Entry>) {
        let old = std::mem::take(&mut self.entries).into_iter();
        let mut old: HashMap<Symbol, Option<String>> = old.map(|e| (e.symbol, e.english)).collect();
        for entry in &mut entries {
            entry.english = old.remove(&entry.symbol).flatten();
        }
        entries.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        entries.dedup_by(|a, b| a.symbol == b.symbol);
        *self = Self {
            day: Some(day),
            entries,
        };
    }

    /// Whether it has to be loaded again.
    pub fn is_old(&self, today: NaiveDate) -> bool {
        self.day != Some(today) || self.entries.iter().any(|e| e.kind.is_none())
    }

    /// The stocks of companies.
    pub fn companies(&self) -> Vec<Entry> {
        let is_company = |e: &&Entry| matches!(e.kind, Some(Kind::Common | Kind::Depositary));
        self.entries.iter().filter(is_company).cloned().collect()
    }

    /// Whose English names have to be asked for, American ones first.
    pub fn nameless(&self, count: usize) -> Vec<Symbol> {
        let missing = |country| {
            let all = self.entries.iter();
            all.filter(move |e| e.english.is_none() && e.symbol.country() == country)
        };
        let all = missing(Country::Us).chain(missing(Country::Kr));
        all.take(count).map(|e| e.symbol.clone()).collect()
    }

    /// Of these, also if the broker doesn't know them any more.
    pub fn learn(&mut self, asked: &[Symbol], listings: &[Listing]) {
        let mut names: HashMap<&Symbol, String> =
            asked.iter().map(|s| (s, String::new())).collect();
        for listing in listings {
            let english = listing.english.clone().unwrap_or_default();
            names.insert(&listing.stock.symbol, english);
        }
        for entry in &mut self.entries {
            if let Some(name) = names.remove(&entry.symbol) {
                entry.english = Some(name);
            }
        }
    }

    /// The best ones first: the code itself, then what starts like the text, then the rest.
    pub fn find(&self, text: &str) -> Vec<Stock> {
        let wanted = plain(text);
        if wanted.is_empty() {
            return Vec::new();
        }
        let scored = self.entries.iter().filter_map(|e| {
            let score = score(e, &wanted)?;
            let is_korean = e.symbol.country() == Country::Kr;
            Some(((score, e.is_etf, is_korean, e.called().len()), e))
        });
        let mut found: Vec<_> = scored.collect();
        found.sort_by(|(a, x), (b, y)| a.cmp(b).then_with(|| x.symbol.cmp(&y.symbol)));
        found.iter().take(MOST).map(|(_, e)| e.stock()).collect()
    }
}

/// Without spaces, as nobody remembers where a name has them.
fn plain(text: &str) -> String {
    let letters = text.chars().filter(|c| !c.is_whitespace());
    letters.flat_map(char::to_lowercase).collect()
}

fn score(entry: &Entry, wanted: &str) -> Option<u8> {
    let symbol = entry.symbol.as_str().to_lowercase();
    let english = entry.english.as_deref().unwrap_or_default();
    let names = [plain(&entry.name), plain(english)];
    if symbol == wanted {
        Some(0)
    } else if names.iter().any(|n| n == wanted) {
        Some(1)
    } else if symbol.starts_with(wanted) {
        Some(2)
    } else if names.iter().any(|n| n.starts_with(wanted)) {
        Some(3)
    } else if names.iter().any(|n| n.contains(wanted)) {
        Some(4)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use vs_core::{Language, speak_here};

    use super::*;

    fn entry(symbol: &str, name: &str, is_etf: bool, english: Option<&str>) -> Entry {
        Entry {
            symbol: Symbol::new(symbol),
            name: name.into(),
            market: "NASDAQ".into(),
            is_etf,
            english: english.map(Into::into),
            kind: None,
        }
    }

    fn directory() -> Directory {
        let mut directory = Directory::default();
        let day = "2026-07-02".parse().unwrap();
        directory.renew(
            day,
            vec![
                entry("005930", "삼성전자", false, None),
                entry("005935", "삼성전자우", false, None),
                entry("102110", "TIGER 200", true, None),
                entry("A", "애질런트", false, None),
                entry("AAPL", "애플", false, None),
                entry("AAPU", "애플 2배", true, None),
                entry("TSLA", "테슬라", false, None),
            ],
        );
        directory
    }

    fn found(directory: &Directory, text: &str) -> Vec<String> {
        let found = directory.find(text).into_iter();
        found.map(|s| s.symbol.0).collect()
    }

    #[test]
    fn the_best_match_comes_first() {
        let directory = directory();
        assert_eq!(found(&directory, "a"), ["A", "AAPL", "AAPU"]);
        assert_eq!(found(&directory, "애플"), ["AAPL", "AAPU"]);
        assert_eq!(found(&directory, "삼성 전자"), ["005930", "005935"]);
        assert_eq!(found(&directory, "00593"), ["005930", "005935"]);
        assert_eq!(found(&directory, "전자우"), ["005935"]);
        assert!(found(&directory, "  ").is_empty() && found(&directory, "없음").is_empty());
    }

    #[test]
    fn english_names_come_later_and_stay() {
        let mut directory = directory();
        let first = directory.nameless(3);
        assert_eq!(first, ["A", "AAPL", "AAPU"].map(Symbol::new));
        let listing = Listing {
            stock: directory.entries[3].stock(),
            english: Some("APPLE INC".into()),
            is_halted: false,
            is_delisted: false,
        };
        assert_eq!(listing.stock.symbol.as_str(), "A");
        let mut apple = listing.clone();
        apple.stock.symbol = Symbol::new("AAPL");
        directory.learn(&first, &[apple]);
        assert_eq!(found(&directory, "apple"), ["AAPL"]);
        // The other two have none, and nobody asks for them again.
        assert_eq!(directory.nameless(9).len(), 4);
        let day = "2026-07-03".parse().unwrap();
        directory.renew(day, vec![entry("AAPL", "애플", false, None)]);
        assert_eq!(found(&directory, "appleinc"), ["AAPL"]);
    }

    #[test]
    fn names_and_the_search_follow_the_language() {
        let mut directory = directory();
        let listing = |symbol: &str, english: &str| Listing {
            stock: entry(symbol, "", false, None).stock(),
            english: Some(english.into()),
            is_halted: false,
            is_delisted: false,
        };
        let all = [listing("AAPL", "APPLE INC"), listing("TSLA", "")];
        directory.learn(&["AAPL", "TSLA"].map(Symbol::new), &all);
        let name = |text: &str| directory.find(text)[0].name.clone();
        assert_eq!([name("애플"), name("apple")], ["애플", "애플"]);
        speak_here(Language::English);
        assert_eq!([name("애플"), name("apple")], ["Apple Inc", "Apple Inc"]);
        // There is none, or nobody has asked for it yet.
        assert_eq!([name("tsla"), name("005930")], ["테슬라", "삼성전자"]);
    }
}
