//! How high the market has valued a company on earlier days. That takes some thousand divisions,
//! so it is done once for as long as nothing changes.

use vs_core::chrono::NaiveDate;
use vs_core::{Basis, Candle, Decimal, Fundamentals, Multiples, Past, Symbol, Time};

use super::kind::{Kind, MULTIPLES};
use crate::chart::past;
use crate::format;

/// One of the multiples over time.
pub struct Course {
    pub past: Past,
    /// By day, for drawing only, and in the unit of the kind. NaN without a value.
    pub values: Vec<(NaiveDate, f64)>,
    /// What the picture shows of them.
    pub ends: [f64; 2],
}

/// What the multiples were computed from. The price of now isn't a part of it: it only moves
/// the last one of them, which is known already.
#[derive(PartialEq)]
struct Key {
    symbol: Symbol,
    count: usize,
    first: Option<Time>,
    last: Option<Time>,
    shares: Option<Decimal>,
    history: Vec<Basis>,
}

impl Key {
    fn of(f: &Fundamentals, candles: &[Candle]) -> Self {
        // The market cap is rounded, so the last digits change with every price.
        let shares = f.market_cap.and_then(|cap| cap.checked_div(f.price));
        Self {
            symbol: f.symbol.clone(),
            count: candles.len(),
            first: candles.first().map(|c| c.at),
            last: candles.last().map(|c| c.at),
            shares: shares.and_then(|shares| shares.round_sf(6)),
            history: f.history.clone(),
        }
    }
}

/// What is known of each of [`MULTIPLES`], now and before.
#[derive(Default)]
pub struct Courses {
    key: Option<Key>,
    days: Vec<Multiples>,
    now: [Option<Decimal>; MULTIPLES.len()],
    all: [Option<Course>; MULTIPLES.len()],
}

fn part(kind: Kind) -> fn(&Multiples) -> Option<Decimal> {
    match kind {
        Kind::Pbr => |day| day.pbr,
        Kind::EvEbitda => |day| day.ev_ebitda,
        Kind::Dividend => |day| day.dividend_yield,
        _ => |day| day.per,
    }
}

impl Courses {
    /// Computes them again if something has changed.
    pub fn update(&mut self, f: &Fundamentals, candles: &[Candle]) {
        let key = Key::of(f, candles);
        let is_other = self.key.as_ref() != Some(&key);
        if is_other {
            self.days = f.multiples(candles);
            self.key = Some(key);
        }
        let now = [f.per, f.pbr, f.ev_ebitda, f.dividend_yield];
        if is_other || self.now != now {
            self.now = now;
            self.all = std::array::from_fn(|i| course(&self.days, MULTIPLES[i], now[i]));
        }
    }

    /// `None` if there are too few days to compare with.
    pub fn of(&self, kind: Kind) -> Option<&Course> {
        let index = MULTIPLES.iter().position(|other| *other == kind)?;
        self.all[index].as_ref()
    }
}

fn course(days: &[Multiples], kind: Kind, now: Option<Decimal>) -> Option<Course> {
    let (part, unit) = (part(kind), kind.unit());
    // Without a value of now one of the past doesn't change what is the lowest and the highest.
    let past = Past::of(days, part, now.or_else(|| days.iter().find_map(part))?)?;
    let value = |day: &Multiples| {
        (
            day.date,
            part(day).map_or(f64::NAN, |v| unit * format::float(v)),
        )
    };
    let mut values: Vec<_> = days.iter().map(value).collect();
    // It ends with what the page says everywhere else, whatever the last candle is.
    if let (Some(last), Some(now)) = (values.last_mut(), now) {
        last.1 = unit * format::float(now);
    }
    Some(Course {
        ends: past::ends(&values),
        past,
        values,
    })
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::{Interval, sample};

    use super::*;

    fn apple() -> (Fundamentals, Vec<Candle>) {
        let symbol = Symbol::new("AAPL");
        let f = sample::fundamentals(&symbol).unwrap();
        (f, sample::candles(&symbol, Interval::Day))
    }

    #[test]
    fn a_new_price_only_moves_the_last_day() {
        let (mut f, candles) = apple();
        let mut courses = Courses::default();
        courses.update(&f, &candles);
        let before = courses.of(Kind::Per).unwrap().values.clone();
        assert_eq!(before.last().unwrap().1, format::float(f.per.unwrap()));
        // Nobody would look at them again, so this tells whether they were computed again.
        courses.days[0].per = Some(dec!(77));
        f.price *= dec!(1.1);
        f.market_cap = f.market_cap.map(|cap| (cap * dec!(1.1)).round());
        f.per = f.per.map(|per| per * dec!(1.1));
        courses.update(&f, &candles);
        let after = &courses.of(Kind::Per).unwrap().values;
        assert_eq!(after[0].1, 77.0, "the past was computed for nothing");
        assert_eq!(after[1..after.len() - 1], before[1..before.len() - 1]);
        assert_eq!(after.last().unwrap().1, format::float(f.per.unwrap()));
        // Other candles are another past.
        courses.update(&f, &candles[200..]);
        assert!(courses.of(Kind::Per).unwrap().values[0].1 != 77.0);
    }

    #[test]
    fn a_loss_has_a_past_but_no_present() {
        let (mut f, candles) = apple();
        f.per = None;
        f.latest.net_income = Some(dec!(-5));
        let last = f.history.len() - 1;
        f.history[last].net_income = Some(dec!(-5));
        let mut courses = Courses::default();
        courses.update(&f, &candles);
        let course = courses.of(Kind::Per).unwrap();
        assert!(course.values.last().unwrap().1.is_nan());
        let known = course.values.iter().map(|(_, value)| *value);
        let lowest = known.filter(|v| !v.is_nan()).fold(f64::MAX, f64::min);
        assert_eq!(lowest, format::float(course.past.low));
        // The others go on.
        assert!(
            !courses
                .of(Kind::Pbr)
                .unwrap()
                .values
                .last()
                .unwrap()
                .1
                .is_nan()
        );
    }

    #[test]
    fn a_short_past_is_none() {
        let (f, candles) = apple();
        let mut courses = Courses::default();
        courses.update(&f, &candles[candles.len() - 60..]);
        assert!(MULTIPLES.iter().all(|kind| courses.of(*kind).is_none()));
        courses.update(&f, &[]);
        assert!(courses.of(Kind::Per).is_none());
    }
}
