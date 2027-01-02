//! Stocks and their prices.

use std::collections::HashMap;

use chrono::{DateTime, FixedOffset, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

pub type Time = DateTime<FixedOffset>;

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
