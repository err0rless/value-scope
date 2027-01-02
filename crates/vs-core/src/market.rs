//! Stocks, their prices, and the days on which they are traded.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

pub type Time = DateTime<FixedOffset>;

/// Korean time, which everything in the app is in.
pub fn seoul() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).expect("a valid offset")
}

/// By the clock of the computer.
pub fn now() -> Time {
    Utc::now().with_timezone(&seoul())
}

/// The time on a clock in New York.
pub fn new_york(at: Time) -> NaiveDateTime {
    let utc = at.naive_utc();
    let sunday = |month: u32, nth: u32, hour: u32| {
        let first = NaiveDate::from_ymd_opt(utc.year(), month, 1)?;
        let days = (7 - first.weekday().num_days_from_sunday()) % 7 + 7 * (nth - 1);
        (first + Duration::days(days.into())).and_hms_opt(hour, 0, 0)
    };
    // From the second Sunday of March to the first one of November, always at 2:00.
    let is_summer = match (sunday(3, 2, 7), sunday(11, 1, 6)) {
        (Some(start), Some(end)) => start <= utc && utc < end,
        _ => false,
    };
    utc - Duration::hours(if is_summer { 4 } else { 5 })
}

/// The trading day a moment belongs to. An American one lasts from 20:00 to 20:00 in New
/// York and carries the date on which it ends, so it runs past midnight in Korea.
pub fn trading_date(country: Country, at: Time) -> NaiveDate {
    match country {
        Country::Kr => at.with_timezone(&seoul()).date_naive(),
        Country::Us => (new_york(at) + Duration::hours(4)).date(),
    }
}

/// A Korean code of six characters such as `005930`, or an American ticker such as `AAPL`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Symbol(pub String);

impl Symbol {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into().trim().to_uppercase())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Korean codes start with a digit, American tickers never do.
    pub fn country(&self) -> Country {
        match self.0.bytes().next() {
            Some(b'0'..=b'9') => Country::Kr,
            _ => Country::Us,
        }
    }
}

impl std::fmt::Display for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Puts a list into the order that the user has given to its stocks. That may be older than the
/// list: what it doesn't know stays at the end as it was, and what isn't there any more doesn't
/// matter.
pub fn put_in_order<T>(list: &mut [T], order: &[Symbol], symbol: impl Fn(&T) -> &Symbol) {
    // Of one that is there twice the first place counts.
    let places = order.iter().enumerate().rev();
    let places: HashMap<&Symbol, usize> = places.map(|(i, symbol)| (symbol, i)).collect();
    list.sort_by_key(|item| places.get(symbol(item)).copied().unwrap_or(usize::MAX));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Country {
    Kr,
    Us,
}

impl Country {
    pub fn currency(self) -> Currency {
        match self {
            Self::Kr => Currency::Krw,
            Self::Us => Currency::Usd,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Currency {
    Krw,
    Usd,
}

/// Whether numbers are real. The screen must mark everything that is a sample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    #[default]
    Sample,
    Live,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stock {
    pub symbol: Symbol,
    pub name: String,
    /// `KOSPI`, `NASDAQ` and so on.
    pub market: String,
    pub currency: Currency,
    pub shares_outstanding: Option<Decimal>,
    pub is_etf: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    pub symbol: Symbol,
    pub price: Decimal,
    /// The close of the day before. Changes are relative to it.
    pub base: Option<Decimal>,
    pub volume: Option<Decimal>,
    /// Money traded today, in the currency of the stock.
    pub turnover: Option<Decimal>,
    pub at: Option<Time>,
    pub origin: Origin,
}

impl Quote {
    pub fn change(&self) -> Option<Decimal> {
        self.base.map(|base| self.price - base)
    }

    /// 0.012 means +1.2 %.
    pub fn change_rate(&self) -> Option<Decimal> {
        let base = self.base.filter(|base| !base.is_zero())?;
        Some((self.price - base) / base)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Interval {
    Minute,
    Day,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candle {
    pub at: Time,
    pub open: Decimal,
    pub high: Decimal,
    pub low: Decimal,
    pub close: Decimal,
    pub volume: Decimal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub price: Decimal,
    pub volume: Decimal,
}

/// Both sides start with the best price.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrderBook {
    pub symbol: Symbol,
    pub asks: Vec<Level>,
    pub bids: Vec<Level>,
    pub at: Option<Time>,
    pub origin: Origin,
}

/// A part of the trading day. Korea has no day market.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Session {
    /// American stocks during the day in Korea.
    Day,
    Pre,
    Regular,
    After,
    Closed,
}

/// Whether a market trades now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarketHours {
    pub country: Country,
    pub session: Session,
    /// When this session ends, or when the next one starts if the market is closed.
    pub until: Option<Time>,
}

/// Whom the shares went to on a day. Korean stocks only. Negative means they sold more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flow {
    pub date: NaiveDate,
    pub individual: Option<Decimal>,
    pub foreigner: Option<Decimal>,
    pub institution: Option<Decimal>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Time {
        let time = DateTime::parse_from_rfc3339(text).unwrap();
        time.with_timezone(&seoul())
    }

    #[test]
    fn new_york_changes_its_clock_twice_a_year() {
        for (utc, local) in [
            ("2026-03-08T06:59:59Z", "2026-03-08T01:59:59"),
            ("2026-03-08T07:00:00Z", "2026-03-08T03:00:00"),
            ("2026-11-01T05:59:59Z", "2026-11-01T01:59:59"),
            ("2026-11-01T06:00:00Z", "2026-11-01T01:00:00"),
            ("2027-01-01T05:00:00Z", "2027-01-01T00:00:00"),
            // A March that starts on a Sunday, and a November as well.
            ("2020-03-08T07:00:00Z", "2020-03-08T03:00:00"),
            ("2020-11-01T06:00:00Z", "2020-11-01T01:00:00"),
        ] {
            assert_eq!(new_york(at(utc)), local.parse().unwrap(), "{utc}");
        }
    }

    #[test]
    fn an_american_trading_day_runs_past_midnight_in_korea() {
        let day = |text| trading_date(Country::Us, at(text)).to_string();
        // In summer it starts at 9:00 in Korea and in winter at 10:00.
        for (moment, expected) in [
            ("2026-07-02T08:59:00+09:00", "2026-07-01"),
            ("2026-07-02T09:00:00+09:00", "2026-07-02"),
            ("2026-07-02T23:59:00+09:00", "2026-07-02"),
            ("2026-07-03T04:59:00+09:00", "2026-07-02"),
            ("2026-12-10T09:59:00+09:00", "2026-12-09"),
            ("2026-12-10T10:00:00+09:00", "2026-12-10"),
            ("2026-12-11T05:59:00+09:00", "2026-12-10"),
        ] {
            assert_eq!(day(moment), expected, "{moment}");
        }
        let korean = trading_date(Country::Kr, at("2026-07-03T00:01:00+09:00"));
        assert_eq!(korean.to_string(), "2026-07-03");
    }

    #[test]
    fn an_order_never_adds_or_loses_a_stock() {
        let check = |list: &str, order: &str, expected: &str| {
            let all = |text: &str| text.split(' ').map(Symbol::new).collect::<Vec<_>>();
            let mut list = all(list);
            put_in_order(&mut list, &all(order), |symbol| symbol);
            assert_eq!(list, all(expected), "{order}");
        };
        check("A B C", "C A B", "C A B");
        // What came in the meantime follows as it was, and what has gone doesn't come back.
        check("A B C D", "C A", "C A B D");
        check("A B", "C B D A", "B A");
        check("A B C", "", "A B C");
        check("A B C", "B B A B C", "B A C");
    }
}
