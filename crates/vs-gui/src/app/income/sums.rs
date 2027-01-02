//! What has come into the account, added up by month, by year and by stock, and what would come
//! in a year. Nothing is added up with what nobody knows.

use std::collections::HashMap;

use vs_core::chrono::{Datelike, Months, NaiveDate};
use vs_core::{Currency, Decimal, Holding, Money, Portfolio, Received, Store, Symbol, tr};

use crate::app::is_cut_off;

/// The same sum in won and in dollars, as far as somebody knows the rate.
pub type Both = [Option<Decimal>; 2];

const NONE: Both = [Some(Decimal::ZERO); 2];

fn add(a: Both, b: Both) -> Both {
    let add = |i: usize| Some(a[i]?.saturating_add(b[i]?));
    [add(0), add(1)]
}

/// Won for a dollar on any day.
struct Rates<'a> {
    history: &'a [(NaiveDate, f32)],
    now: Option<Decimal>,
}

impl Rates<'_> {
    /// Of that day or some days before it, as nobody trades at the weekend. Otherwise that of now
    /// is the best that there is.
    fn on(&self, day: NaiveDate) -> Option<Decimal> {
        const WEEK: i64 = 7;
        let before = self.history.partition_point(|(other, _)| *other <= day);
        let near = before.checked_sub(1).map(|i| self.history[i]);
        let near = near.filter(|(other, _)| (day - *other).num_days() <= WEEK);
        let rate = near.and_then(|(_, rate)| Decimal::from_f32_retain(rate));
        rate.or(self.now).filter(|rate| *rate > Decimal::ZERO)
    }

    /// What has arrived. The broker tells the rate of the day for dollars.
    fn both(&self, r: &Received) -> Both {
        let told = r.usd_krw.filter(|rate| *rate > Decimal::ZERO);
        let rate = told.or_else(|| self.on(r.day));
        match r.currency {
            Currency::Krw => [Some(r.net), rate.and_then(|rate| r.net.checked_div(rate))],
            Currency::Usd => [rate.and_then(|rate| r.net.checked_mul(rate)), Some(r.net)],
        }
    }
}

/// What came in a month or a year.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// `2026` or `2026.03`.
    pub name: String,
    pub sums: Both,
    /// Whose dividends they were, the largest first.
    pub stocks: Vec<Option<Symbol>>,
    pub is_over: bool,
}

/// What has come from one stock.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// `None` if the broker doesn't know it any more.
    pub symbol: Option<Symbol>,
    pub currency: Currency,
    /// In that currency, and in both with the rates of the days.
    pub own: Decimal,
    pub both: Both,
}

/// A line in the list of everything that has come, newest first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    /// The first day of a month, above what came in it, and the sum of that.
    Month(NaiveDate, Both),
    /// Which one of the payments.
    Payment(usize),
}

/// What everything was made from.
#[derive(Clone, PartialEq)]
struct Key {
    received: Vec<Received>,
    today: NaiveDate,
    rate: Option<Decimal>,
    rates: usize,
}

/// All that has come, added up.
pub struct Book {
    key: Key,
    /// In the last twelve months.
    pub year: Both,
    /// Since New Year, and in the same part of the year before.
    pub now: Both,
    pub before: Both,
    /// Oldest first.
    pub months: Vec<Span>,
    pub years: Vec<Span>,
    /// In the order in which they came last.
    pub stocks: Vec<Source>,
    /// What each payment was worth on its day, newest first like the payments.
    pub each: Vec<Both>,
    pub lines: Vec<Line>,
}

impl Book {
    /// The same one as long as nothing has changed.
    pub fn keep<'a>(
        kept: &'a mut Option<Self>,
        store: &Store,
        portfolio: &Portfolio,
        received: &[Received],
        today: NaiveDate,
    ) -> &'a Self {
        let rates = store.indicators.iter().find(|i| i.id == "USDKRW");
        let history = rates.map_or(&[][..], |i| &i.history);
        let rate = portfolio.usd_krw;
        let is_same = |book: &Self| {
            let key = &book.key;
            let rates = (key.rate, key.rates) == (rate, history.len());
            rates && key.today == today && key.received == received
        };
        if !kept.as_ref().is_some_and(is_same) {
            let key = Key {
                received: received.to_vec(),
                today,
                rate,
                rates: history.len(),
            };
            let rates = Rates { history, now: rate };
            *kept = Some(Self::of(key, &rates));
        }
        kept.as_ref().expect("it was just made")
    }

    fn of(key: Key, rates: &Rates) -> Self {
        let today = key.today;
        let received = &key.received;
        let each: Vec<Both> = received.iter().map(|r| rates.both(r)).collect();
        let sum = |is_in: &dyn Fn(NaiveDate) -> bool| {
            let all = received.iter().zip(&each).filter(|(r, _)| is_in(r.day));
            all.fold(NONE, |sum, (_, both)| add(sum, *both))
        };
        let a_year_ago = today - Months::new(12);
        let (year, last) = (today.year(), today.year() - 1);
        let mut stocks: Vec<Source> = Vec::new();
        for (r, both) in received.iter().zip(&each) {
            let known = stocks
                .iter_mut()
                .find(|s| s.symbol == r.symbol && s.currency == r.currency);
            match known {
                Some(known) => {
                    known.own = known.own.saturating_add(r.net);
                    known.both = add(known.both, *both);
                }
                None => stocks.push(Source {
                    symbol: r.symbol.clone(),
                    currency: r.currency,
                    own: r.net,
                    both: *both,
                }),
            }
        }
        Self {
            year: sum(&|day| day > a_year_ago && day <= today),
            now: sum(&|day| day.year() == year && day <= today),
            before: sum(&|day| day.year() == last && day <= a_year_ago),
            months: months(received, &each, today),
            years: years(received, &each, today),
            lines: lines(received, &each),
            stocks,
            each,
            key,
        }
    }
}

/// How many months there are since the first one of all.
fn month_of(day: NaiveDate) -> i32 {
    day.year() * 12 + day.month0() as i32
}

/// Everything that came between two months, both included.
fn span(received: &[Received], each: &[Both], name: String, [from, to]: [i32; 2]) -> Span {
    let all = received.iter().zip(each);
    let all = all.filter(|(r, _)| (from..=to).contains(&month_of(r.day)));
    let mut sums = NONE;
    let mut stocks: HashMap<&Option<Symbol>, Decimal> = HashMap::new();
    for (r, both) in all {
        sums = add(sums, *both);
        let size = both[0].or(both[1]).unwrap_or_default();
        *stocks.entry(&r.symbol).or_default() += size;
    }
    let mut stocks: Vec<_> = stocks.into_iter().collect();
    stocks.sort_by(|(a, x), (b, y)| y.cmp(x).then(a.cmp(b)));
    Span {
        name,
        sums,
        stocks: stocks
            .into_iter()
            .map(|(symbol, _)| symbol.clone())
            .collect(),
        is_over: true,
    }
}

/// The last months, as many as it takes to see what comes again. Nothing yet in the month under
/// way is no fall.
fn months(received: &[Received], each: &[Both], today: NaiveDate) -> Vec<Span> {
    const MOST: i32 = 24;
    const LEAST: i32 = 12;
    let now = month_of(today);
    let Some(first) = received.iter().map(|r| month_of(r.day)).min() else {
        return Vec::new();
    };
    let first = first.clamp(now - MOST + 1, now - LEAST + 1);
    let mut months: Vec<Span> = (first..=now)
        .map(|month| {
            let name = format!("{}.{:02}", month / 12, month % 12 + 1);
            span(received, each, name, [month; 2])
        })
        .collect();
    end(&mut months);
    months
}

fn lines(received: &[Received], each: &[Both]) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut month = None;
    for (i, (r, both)) in received.iter().zip(each).enumerate() {
        let first = r.day.with_day(1).unwrap_or(r.day);
        match month.filter(|at| matches!(lines[*at], Line::Month(day, _) if day == first)) {
            Some(at) => {
                if let Line::Month(_, sum) = &mut lines[at] {
                    *sum = add(*sum, *both);
                }
            }
            None => {
                month = Some(lines.len());
                lines.push(Line::Month(first, *both));
            }
        }
        lines.push(Line::Payment(i));
    }
    lines
}

fn years(received: &[Received], each: &[Both], today: NaiveDate) -> Vec<Span> {
    let Some(first) = received.iter().map(|r| r.day.year()).min() else {
        return Vec::new();
    };
    let mut years: Vec<Span> = (first..=today.year())
        .map(|year| {
            span(
                received,
                each,
                year.to_string(),
                [year * 12, year * 12 + 11],
            )
        })
        .collect();
    end(&mut years);
    years
}

/// The last one isn't over, and only stands there if it has brought something already.
fn end(spans: &mut Vec<Span>) {
    if spans.len() > 1 && spans.last().is_some_and(|last| last.stocks.is_empty()) {
        spans.pop();
    } else if let Some(last) = spans.last_mut() {
        last.is_over = false;
    }
}

/// What a share gets in a year.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Each<'a> {
    Known(Decimal),
    /// Nobody can tell, and why.
    Unknown(&'a str),
    Waiting,
}

impl<'a> Each<'a> {
    pub fn of(store: &'a Store, symbol: &Symbol) -> Self {
        match store.yearly.get(symbol) {
            Some(Ok(yearly)) => Self::Known(yearly.per_share),
            Some(Err(why)) => Self::Unknown(why),
            // Only the broker tells what kind of stock it is, and nobody asks before that.
            None if is_cut_off(store) => Self::Unknown(tr!(
                "토스증권에 연결하지 못했습니다.",
                "Could not connect to Toss Securities."
            )),
            None => Self::Waiting,
        }
    }
}

/// What the user has of it, without what is only left of something that was sold.
pub fn held(portfolio: &Portfolio) -> impl Iterator<Item = &Holding> {
    let all = portfolio.holdings.iter();
    all.filter(|h| h.quantity > Decimal::ZERO)
}

/// What everything that the user owns would bring in a year, if it pays as much as in the last one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Expected {
    /// Before taxes.
    pub sum: Money,
    /// What those are worth and have cost of which that is known.
    pub value: Money,
    pub cost: Money,
    pub known: usize,
    /// Nobody can tell it for these.
    pub unknown: Vec<Symbol>,
    /// These are still on their way.
    pub waiting: usize,
}

impl Expected {
    pub fn of(store: &Store, portfolio: &Portfolio) -> Self {
        let mut all = Self::default();
        for h in held(portfolio) {
            let each = match Each::of(store, &h.symbol) {
                Each::Waiting => {
                    all.waiting += 1;
                    continue;
                }
                Each::Unknown(_) => None,
                Each::Known(each) => each.checked_mul(h.quantity),
            };
            let cost = h.average_price.checked_mul(h.quantity);
            let Some((each, cost)) = each.zip(cost) else {
                all.unknown.push(h.symbol.clone());
                continue;
            };
            all.known += 1;
            for (sum, part) in [
                (&mut all.sum, each),
                (&mut all.value, h.value),
                (&mut all.cost, cost),
            ] {
                let sum = match h.currency {
                    Currency::Krw => &mut sum.krw,
                    Currency::Usd => &mut sum.usd,
                };
                *sum = sum.saturating_add(part);
            }
        }
        all
    }
}

/// A part of something, even if nobody knows the rate as long as all of it is in one currency.
pub fn share(portfolio: &Portfolio, part: Money, whole: Money) -> Option<Decimal> {
    let none = Decimal::ZERO;
    let [part, whole] = match (whole.krw > none, whole.usd > none) {
        (false, true) if part.krw.is_zero() => [part.usd, whole.usd],
        _ => {
            let krw = |money: Money| match money.usd.is_zero() {
                true => Some(money.krw),
                false => {
                    let won = money.usd.checked_mul(portfolio.usd_krw?)?;
                    won.checked_add(money.krw)
                }
            };
            [krw(part)?, krw(whole)?]
        }
    };
    part.checked_div(Some(whole).filter(|whole| *whole > none)?)
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::{Link, Origin, Source as From, Yearly, sample};

    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn received(symbol: Option<&str>, on: &str, net: Decimal) -> Received {
        let symbol = symbol.map(Symbol::new);
        let currency = symbol
            .as_ref()
            .map_or(Currency::Usd, |s| s.country().currency());
        Received {
            symbol,
            day: day(on),
            currency,
            amount: net,
            tax: dec!(0),
            net,
            usd_krw: (currency == Currency::Usd).then_some(dec!(1_400)),
        }
    }

    fn book(all: Vec<Received>, today: &str) -> Book {
        let history = [(day("2026-05-20"), 1_300.0), (day("2026-05-22"), 1_350.0)];
        let rates = Rates {
            history: &history,
            now: Some(dec!(1_450)),
        };
        let key = Key {
            received: all,
            today: day(today),
            rate: None,
            rates: 0,
        };
        Book::of(key, &rates)
    }

    #[test]
    fn every_payment_counts_with_the_rate_of_its_day() {
        let book = book(
            vec![
                received(Some("KO"), "2026-12-15", dec!(10)),
                // At the weekend it is the rate of the last day before.
                received(Some("005930"), "2026-05-23", dec!(2_700)),
                // So far back nobody knows one, but that of now.
                received(Some("005930"), "2025-05-20", dec!(1_450)),
            ],
            "2027-01-02",
        );
        assert_eq!(book.each[0], [Some(dec!(14_000)), Some(dec!(10))]);
        assert_eq!(book.each[1], [Some(dec!(2_700)), Some(dec!(2))]);
        assert_eq!(book.each[2], [Some(dec!(1_450)), Some(dec!(1))]);
        assert_eq!(book.year, [Some(dec!(16_700)), Some(dec!(12))]);
        let stocks: Vec<_> = book.stocks.iter().map(|s| (s.own, s.both[1])).collect();
        assert_eq!(
            stocks,
            [(dec!(10), Some(dec!(10))), (dec!(4_150), Some(dec!(3)))]
        );
    }

    #[test]
    fn this_year_is_measured_against_the_same_part_of_the_last_one() {
        let all = || {
            [
                ("2027-06-10", 7),
                ("2027-03-10", 6),
                ("2026-12-10", 5),
                ("2026-06-16", 4),
                ("2026-06-15", 3),
                ("2026-03-10", 2),
                ("2025-12-10", 1),
            ]
        };
        let book = book(
            all()
                .map(|(day, net)| received(Some("KO"), day, net.into()))
                .into(),
            "2027-06-15",
        );
        let dollars = |both: Both| both[1].unwrap();
        assert_eq!(dollars(book.now), dec!(13));
        assert_eq!(dollars(book.before), dec!(5));
        assert_eq!(dollars(book.year), dec!(22));
        let years = book.years.iter();
        let years: Vec<_> = years
            .map(|s| (&*s.name, dollars(s.sums), s.is_over))
            .collect();
        let [one, two, three] = [dec!(1), dec!(14), dec!(13)];
        assert_eq!(
            years,
            [
                ("2025", one, true),
                ("2026", two, true),
                ("2027", three, false)
            ]
        );
        let months = &book.months;
        assert_eq!((months.len(), &*months[0].name), (19, "2025.12"));
        assert_eq!(dollars(months[6].sums), dec!(7));
        assert!(months[1].stocks.is_empty() && !months.last().unwrap().is_over);
    }

    #[test]
    fn nothing_yet_in_a_month_is_no_fall() {
        let book = book(
            vec![received(Some("KO"), "2026-12-15", dec!(1))],
            "2027-01-02",
        );
        assert_eq!(book.months.last().unwrap().name, "2026.12");
        assert_eq!(book.months.len(), 11);
        assert_eq!(book.years.len(), 1);
        assert!(self::book(Vec::new(), "2027-01-02").months.is_empty());
    }

    #[test]
    fn who_paid_the_most_comes_first() {
        let book = book(
            vec![
                received(Some("KO"), "2026-12-15", dec!(1)),
                received(None, "2026-12-11", dec!(2)),
                received(Some("AAPL"), "2026-12-10", dec!(3)),
                received(Some("KO"), "2026-12-01", dec!(3)),
            ],
            "2027-01-02",
        );
        let last = book.months.last().unwrap();
        let names = [Some(Symbol::new("KO")), Some(Symbol::new("AAPL")), None];
        assert_eq!(last.stocks, names);
        assert_eq!(book.stocks.len(), 3);
    }

    #[test]
    fn every_month_stands_above_what_came_in_it() {
        let book = book(
            vec![
                received(Some("KO"), "2026-12-15", dec!(1)),
                received(Some("AAPL"), "2026-12-02", dec!(2)),
                received(Some("KO"), "2025-12-15", dec!(4)),
            ],
            "2027-01-02",
        );
        let month = |text: &str, sum: Decimal| {
            let both = [Some(sum * dec!(1_400)), Some(sum)];
            Line::Month(day(text), both)
        };
        let lines = [
            month("2026-12-01", dec!(3)),
            Line::Payment(0),
            Line::Payment(1),
            month("2025-12-01", dec!(4)),
            Line::Payment(2),
        ];
        assert_eq!(book.lines, lines);
    }

    #[test]
    fn without_a_rate_nobody_knows_the_sum_in_the_other_currency() {
        let rates = Rates {
            history: &[],
            now: None,
        };
        let mut all = vec![received(Some("KO"), "2026-12-15", dec!(1))];
        all[0].usd_krw = None;
        let key = Key {
            received: all,
            today: day("2027-01-02"),
            rate: None,
            rates: 0,
        };
        assert_eq!(Book::of(key, &rates).year, [None, Some(dec!(1))]);
    }

    #[test]
    fn what_nobody_knows_is_counted_and_never_added() {
        let portfolio = sample::portfolio(&HashMap::new());
        let of = |symbol: &str| {
            let holdings = portfolio.holdings.iter();
            holdings
                .clone()
                .find(|h| h.symbol.as_str() == symbol)
                .unwrap()
        };
        let yearly = |per_share: Decimal| {
            Ok(Yearly {
                per_share,
                until: day("2026-12-31"),
                source: String::new(),
                origin: Origin::Live,
            })
        };
        let mut store = Store {
            yearly: HashMap::from([
                (Symbol::new("KO"), yearly(dec!(2))),
                (Symbol::new("AAPL"), yearly(dec!(0))),
                (Symbol::new("005930"), yearly(dec!(1_000))),
                (Symbol::new("MSFT"), Err("모름".to_owned())),
            ]),
            ..Store::default()
        };
        let all = Expected::of(&store, &portfolio);
        assert_eq!(all.sum.usd, dec!(2) * of("KO").quantity);
        assert_eq!(all.sum.krw, dec!(1_000) * of("005930").quantity);
        assert_eq!(all.value.usd, of("KO").value + of("AAPL").value);
        assert_eq!((all.known, all.waiting), (3, portfolio.holdings.len() - 4));
        assert_eq!(all.unknown, [Symbol::new("MSFT")]);
        // Nothing comes any more without the broker.
        store.links.insert(From::Toss, Link::Failed("끊김".into()));
        let all_known = Expected::of(&store, &portfolio);
        assert_eq!((all_known.waiting, all_known.known), (0, 3));
        // Dollars alone need no rate.
        let mut lost = portfolio.clone();
        lost.usd_krw = None;
        assert_eq!(share(&lost, all.sum, all.value), None);
        let dollars = |usd: Decimal| Money { krw: dec!(0), usd };
        assert_eq!(
            share(&lost, dollars(dec!(1)), dollars(dec!(50))),
            Some(dec!(0.02))
        );
        assert_eq!(share(&portfolio, dollars(dec!(1)), dollars(dec!(0))), None);
    }
}
