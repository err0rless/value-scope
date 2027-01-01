//! The numbers under which the SEC keeps companies.
//!
//! The full list is on `www.sec.gov`, which wants a contact address. This one joins
//! Wikidata, an open list of the S&P 500 and answers of `data.sec.gov`. Tickers move from
//! one company to another, so whoever uses a number checks the ticker with the SEC.

/// Lines of ticker and number. Classes are written like `BRK-B`.
const LIST: &str = include_str!("ciks.tsv");

pub fn known(ticker: &str) -> Option<u32> {
    let mut lines = LIST.lines().filter_map(|line| line.split_once('\t'));
    lines.find(|(name, _)| *name == ticker)?.1.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_a_ticker_and_a_number() {
        assert!(LIST.lines().count() > 2000);
        for line in LIST.lines() {
            let (ticker, number) = line.split_once('\t').unwrap();
            assert!(
                !ticker.is_empty() && number.parse::<u32>().is_ok(),
                "{line}"
            );
        }
        assert_eq!(known("AAPL"), Some(320193));
        assert_eq!(known("BRK-B"), Some(1067983));
        assert_eq!(known("NOPE"), None);
    }
}
