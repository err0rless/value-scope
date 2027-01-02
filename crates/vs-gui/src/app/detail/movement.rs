//! How the price of a stock has moved, from its daily candles.

use vs_core::chrono::{Datelike, Days, Months, NaiveDate};
use vs_core::maths::growth;
use vs_core::{Candle, Decimal};

use crate::format;

/// How far back a change goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    Days(u64),
    Months(u32),
    NewYear,
}

/// `days` are daily candles, oldest first.
pub struct Movement<'a> {
    days: &'a [Candle],
    last: &'a Candle,
    today: NaiveDate,
}

fn date(candle: &Candle) -> NaiveDate {
    candle.at.date_naive()
}

impl<'a> Movement<'a> {
    pub fn of(days: &'a [Candle], today: NaiveDate) -> Option<Self> {
        let last = days.last()?;
        Some(Self { days, last, today })
    }

    /// The change since the last close up to that day. `None` if the days don't go back so far.
    pub fn since(&self, since: Since) -> Option<Decimal> {
        /// The oldest day of some years may be a holiday.
        const LATE: Days = Days::new(7);
        let last = date(self.last);
        let start = match since {
            Since::Days(days) => last.checked_sub_days(Days::new(days))?,
            Since::Months(months) => last.checked_sub_months(Months::new(months))?,
            // It begins some days before anything is traded.
            Since::NewYear => NaiveDate::from_ymd_opt(self.today.year() - 1, 12, 31)?,
        };
        let after = self.days.partition_point(|day| date(day) <= start);
        let first = match after.checked_sub(1) {
            Some(at) => &self.days[at],
            None => self.days.first().filter(|day| date(day) <= start + LATE)?,
        };
        self.from(Some(first.close))
    }

    /// Those of the last year. `None` if there is much less than that.
    fn year(&self) -> Option<&'a [Candle]> {
        const FEWEST: usize = 200;
        let start = date(self.last).checked_sub_months(Months::new(12))?;
        let year = &self.days[self.days.partition_point(|day| date(day) <= start)..];
        (year.len() >= FEWEST).then_some(year)
    }

    pub fn highest(&self) -> Option<Decimal> {
        self.year()?.iter().map(|day| day.high).max()
    }

    pub fn lowest(&self) -> Option<Decimal> {
        self.year()?.iter().map(|day| day.low).min()
    }

    /// How far the price is above or below another one.
    pub fn from(&self, price: Option<Decimal>) -> Option<Decimal> {
        growth(price, Some(self.last.close))
    }

    /// The average of the last closes.
    pub fn average(&self, count: usize) -> Option<Decimal> {
        let first = self.days.len().checked_sub(count)?;
        let sum: Decimal = self.days[first..].iter().map(|day| day.close).sum();
        sum.checked_div(Decimal::from(count))
    }

    /// How much it moves up and down in a year: the spread of its daily changes.
    pub fn volatility(&self) -> Option<Decimal> {
        /// So many trading days has a year.
        const YEAR: f64 = 252.0;
        let closes: Vec<f64> = self
            .year()?
            .iter()
            .map(|day| format::float(day.close))
            .filter(|close| *close > 0.0)
            .collect();
        let changes: Vec<f64> = closes.windows(2).map(|w| (w[1] / w[0]).ln()).collect();
        let count = changes.len() as f64;
        let mean = changes.iter().sum::<f64>() / count;
        let spread = changes.iter().map(|c| (c - mean).powi(2)).sum::<f64>() / (count - 1.0);
        Decimal::from_f64_retain((spread * YEAR).sqrt())
    }

    /// The deepest fall from an earlier close within the last year. Zero or less.
    pub fn deepest(&self) -> Option<Decimal> {
        let mut top = Decimal::ZERO;
        let falls = self.year()?.iter().filter_map(|day| {
            top = top.max(day.close);
            growth(Some(top), Some(day.close))
        });
        falls.min()
    }

    /// What is bought and sold on a day, over the last twenty that are over.
    pub fn turnover(&self) -> Option<Decimal> {
        const COUNT: usize = 20;
        let before = &self.days[..self.days.len() - 1];
        let last = &before[before.len().checked_sub(COUNT)?..];
        let sums = last.iter().map(|day| day.close.checked_mul(day.volume));
        sums.sum::<Option<Decimal>>()?
            .checked_div(Decimal::from(COUNT))
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::sample;

    use super::*;

    fn movement(days: &[Candle]) -> Movement<'_> {
        Movement::of(days, date(days.last().unwrap())).unwrap()
    }

    /// One close for each day up to today.
    fn days(closes: &[Decimal]) -> Vec<Candle> {
        let now = sample::now();
        let all = closes.iter().rev().enumerate().map(|(ago, close)| Candle {
            at: now - Days::new(ago as u64),
            open: *close,
            high: *close + dec!(1),
            low: *close - dec!(1),
            close: *close,
            volume: dec!(10),
        });
        let mut all: Vec<_> = all.collect();
        all.reverse();
        all
    }

    #[test]
    fn a_change_needs_days_that_go_back_far_enough() {
        let mut closes = vec![dec!(100); 30];
        closes[22] = dec!(80);
        closes[29] = dec!(120);
        let days = days(&closes);
        let movement = movement(&days);
        assert_eq!(movement.since(Since::Days(7)), Some(dec!(0.5)));
        assert_eq!(movement.since(Since::Months(1)), Some(dec!(0.2)));
        assert_eq!(movement.since(Since::Months(3)), None);
        // Nor does a month tell how a year was.
        assert_eq!(movement.highest(), None);
        assert_eq!(movement.volatility(), None);
        // Nineteen days with 1,000 and one with 800.
        assert_eq!(movement.turnover(), Some(dec!(990)));
        assert!(Movement::of(&[], date(&days[0])).is_none());
    }

    #[test]
    fn a_new_year_doesnt_wait_for_its_first_trading_day() {
        let mut closes = vec![dec!(100); 400];
        closes[399] = dec!(150);
        let days = days(&closes);
        let last = date(&days[399]);
        let this_year = |today| Movement::of(&days, today).unwrap().since(Since::NewYear);
        assert_eq!(this_year(last), Some(dec!(0.5)));
        let next = NaiveDate::from_ymd_opt(last.year() + 1, 1, 1).unwrap();
        assert_eq!(this_year(next), Some(dec!(0)));
    }

    #[test]
    fn a_year_tells_its_ends_and_its_deepest_fall() {
        let mut closes = vec![dec!(100); 364];
        (closes[100], closes[200]) = (dec!(200), dec!(50));
        let days = days(&closes);
        let movement = movement(&days);
        assert_eq!(movement.highest(), Some(dec!(201)));
        assert_eq!(movement.lowest(), Some(dec!(49)));
        assert_eq!(movement.deepest(), Some(dec!(-0.75)));
        assert_eq!(movement.from(Some(dec!(200))), Some(dec!(-0.5)));
        assert_eq!(movement.average(50), Some(dec!(100)));
        assert_eq!(movement.average(200), Some(dec!(99.75)));
        assert!(movement.volatility().unwrap() > dec!(1));
    }

    #[test]
    fn a_price_that_stands_still_has_no_spread() {
        let days = days(&vec![dec!(100); 364]);
        let movement = movement(&days);
        assert_eq!(movement.volatility(), Some(Decimal::ZERO));
        assert_eq!(movement.deepest(), Some(Decimal::ZERO));
    }
}
