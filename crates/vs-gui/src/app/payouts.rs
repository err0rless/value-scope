//! What a share got, year by year: from the payments themselves, or from the reports of a
//! company where those don't go back far enough. The pages of a stock and of a fund show it
//! in the same picture, and the same words about the next payment.

use eframe::egui::{Id, Rect, Sense, Ui, WidgetInfo, WidgetType, vec2};
use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{
    Country, Currency, Decimal, Fundamentals, Origin, Payout, Payouts, Record, Symbol, is_english,
    tr, trf,
};

use crate::chart::bars::{self, About, Figure, Unit};
use crate::format;

/// How often something comes within a year.
pub(super) fn rhythm(count: usize) -> String {
    match count {
        0 => tr!("없음", "None").into(),
        1 => tr!("한 해 한 번", "Yearly").into(),
        2 => tr!("반년마다", "Twice a year").into(),
        4 => tr!("분기마다", "Quarterly").into(),
        12 => tr!("매월", "Monthly").into(),
        50..=53 => tr!("매주", "Weekly").into(),
        count => trf!("한 해 {count}번", "{count} times a year"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Year {
    pub year: i32,
    pub total: Decimal,
    /// Without what came only once, and as many payments as in the years around it. Only that
    /// can be compared.
    pub usual: Decimal,
    /// What was far above everything around it, and didn't come again.
    pub once: Decimal,
    /// Whether it is over, and known from its start.
    pub is_whole: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct History {
    /// Oldest first.
    pub years: Vec<Year>,
    pub record: Record,
    /// Whether they are the business years of the reports, and no calendar years.
    pub is_reported: bool,
}

impl History {
    /// American payments are known one by one for decades. Korean announcements only go back for
    /// some years, so the reports have more to tell. `None` if nobody knows anything.
    pub fn of(
        symbol: &Symbol,
        payouts: Option<&Payouts>,
        f: Option<&Fundamentals>,
        today: NaiveDate,
    ) -> Option<Self> {
        let paid = payouts.map(|payouts| Self::of_payments(payouts, today));
        let reported = f.and_then(Self::of_reports);
        let [first, second] = match symbol.country() {
            Country::Us => [paid, reported],
            Country::Kr => [reported, paid],
        };
        // Who doesn't know of a payment may only not know the stock well.
        let all = || [&first, &second].into_iter().flatten();
        let best = all().find(|history| history.has_paid());
        best.or(all().next()).cloned()
    }

    pub fn of_payments(payouts: &Payouts, today: NaiveDate) -> Self {
        /// With fewer columns nobody would see that it has only begun.
        const LEAST: i32 = 10;
        let since = payouts.since;
        // Of the first year only a part may be known.
        let first = since.year() + i32::from(since.ordinal() > 10);
        let once = |year: i32| {
            let all = payouts.paid.iter().enumerate();
            let of_year = all.filter(|(_, p)| p.day.year() == year && p.day <= today);
            let once = of_year.filter(|(i, _)| payouts.is_single(*i));
            once.map(|(_, p)| p.amount).sum()
        };
        // Nothing yet in the year under way is no fall.
        let is_told = |year: i32, count: usize| match year == today.year() {
            true => count > 0,
            false => year >= first,
        };
        let years = payouts.years(today);
        let years = years.into_iter().filter(|y| is_told(y.year, y.count));
        let mut years: Vec<Year> = years
            .map(|y| Year {
                year: y.year,
                total: y.total,
                usual: y.usual,
                once: once(y.year),
                is_whole: y.is_whole,
            })
            .collect();
        let mut is_odd = false;
        for (i, payment) in payouts.paid.iter().enumerate() {
            let Some(part) = usual_part(payouts, i, today) else {
                continue;
            };
            let year = payment.day.year();
            if let Some(year) = years.iter_mut().find(|y| y.year == year) {
                (year.usual, year.once) = (year.usual + part, year.once - part);
                is_odd = true;
            }
        }
        for year in &mut years {
            // Of a single payment in a year nobody can tell yet whether as much comes again.
            if year.usual.is_zero() && !year.total.is_zero() {
                (year.usual, year.once) = (year.total, Decimal::ZERO);
                is_odd = true;
            }
        }
        let record = match is_odd {
            true => record_of(&years),
            false => payouts.record(today),
        };
        if let Some([begin, end]) = ends_of(&years) {
            let empty = (end + 1 - LEAST).max(first)..begin;
            let empty = empty.map(|year| Year {
                year,
                total: Decimal::ZERO,
                usual: Decimal::ZERO,
                once: Decimal::ZERO,
                is_whole: true,
            });
            years.splice(0..0, empty);
        }
        Self {
            years,
            record,
            is_reported: false,
        }
    }

    /// The last years in a row of which the company tells what a share got.
    fn of_reports(f: &Fundamentals) -> Option<Self> {
        let mut years: Vec<Year> = Vec::new();
        for figures in f.years.iter().rev() {
            let year = figures.period.split('.').next()?.parse().ok()?;
            let Some(total) = figures.dividend_per_share else {
                if years.is_empty() {
                    continue;
                }
                break;
            };
            if years.last().is_some_and(|next| next.year != year + 1) {
                break;
            }
            years.push(Year {
                year,
                total,
                usual: total,
                once: Decimal::ZERO,
                is_whole: true,
            });
        }
        years.reverse();
        (!years.is_empty()).then(|| Self {
            record: record_of(&years),
            years,
            is_reported: true,
        })
    }

    /// Whether a share has ever got anything, as far as anybody knows.
    pub fn has_paid(&self) -> bool {
        self.years.iter().any(|year| !year.total.is_zero())
    }

    /// How much more it was than the year before, if both can be compared.
    fn step(&self, i: usize) -> Option<Decimal> {
        let [before, now] = [self.years.get(i.checked_sub(1)?)?, self.years.get(i)?];
        let is_fair = before.is_whole && now.is_whole && before.usual > Decimal::ZERO;
        let more = now.usual.checked_sub(before.usual)?;
        more.checked_div(before.usual).filter(|_| is_fair)
    }

    /// In how many of the years that can be compared it was more than the year before.
    pub fn rises(&self) -> [usize; 2] {
        /// Rounding after a split is no change.
        const SAME: Decimal = Decimal::from_parts(3, 0, 0, false, 3);
        let steps = (1..self.years.len()).filter_map(|i| self.step(i));
        let steps: Vec<Decimal> = steps.collect();
        let rises = steps.iter().filter(|by| **by > SAME).count();
        [rises, steps.len()]
    }

    /// What there is to say about a year next to what it has brought.
    fn about(&self, i: usize, currency: Currency) -> About {
        let Some(year) = self.years.get(i) else {
            return About::Words(String::new());
        };
        if !year.once.is_zero() {
            let once = format::per_share(currency, year.once);
            return About::Words(trf!(
                "평소보다 크게 많은 배당 {once} 포함",
                "Includes an unusually large dividend of {once}"
            ));
        }
        if !year.is_whole && i + 1 == self.years.len() {
            return About::Words(tr!("지금까지", "So far").into());
        }
        let step = self.step(i);
        step.map_or(About::Words(String::new()), About::By)
    }

    /// A column for each year. `head` is how wide the lines above them are.
    pub fn chart(
        &self,
        ui: &mut Ui,
        id: Id,
        name: &str,
        currency: Currency,
        [height, head]: [f32; 2],
    ) -> Rect {
        let size = vec2(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let values = self.years.iter();
        let values: Vec<_> = values
            .map(|year| (year.year.to_string(), Some(year.total)))
            .collect();
        let once: Vec<Decimal> = self.years.iter().map(|year| year.once).collect();
        let figure = Figure {
            once: &once,
            about: &|i| self.about(i, currency),
            head,
            ..Figure::new(name, Unit::PerShare(currency), &values)
        };
        response.widget_info(|| {
            let all = format!("{name}, {}", figure.said());
            WidgetInfo::labeled(WidgetType::Other, true, all)
        });
        bars::figure(ui, id, rect, &figure);
        rect
    }

    /// How much more it has become in a year, over several spans that end with the last year that
    /// is over. Spans that go back farther than what is known are left out.
    pub fn growth(&self) -> Vec<(String, Option<Decimal>)> {
        let Some(last) = self.record.last else {
            return Vec::new();
        };
        let spans = [1, 3, 5, 10].into_iter().zip(self.record.growth);
        let spans = spans.filter(|(span, _)| *span <= self.record.steps);
        spans
            .map(|(span, rate)| match span {
                1 => (trf!("{last}년", "{last}"), rate),
                span => (trf!("{span}년 연평균", "{span}-yr average"), rate),
            })
            .collect()
    }
}

// --- The next one -------------------------------------------------------------

/// The day of the last payment, if the next one should have come long ago.
pub(super) fn quiet_since(payouts: &Payouts, today: NaiveDate) -> Option<NaiveDate> {
    let paid = &payouts.paid;
    let known = paid.partition_point(|p| p.day <= today);
    let last = paid[..known].last()?.day;
    if known < paid.len() {
        // Another one has been announced.
        return None;
    }
    let days = paid[known.saturating_sub(5)..].windows(2);
    let gaps = days.map(|pair| (pair[1].day - pair[0].day).num_days());
    // Korean companies may decide months after the day that counts. Who pays once a year doesn't
    // do so on the same day.
    let is_korean = payouts.symbol.country() == Country::Kr;
    let most = if is_korean { 500 } else { 430 };
    let usual = gaps.max().map_or(most, |gap| (gap * 3 / 2 + 15).min(most));
    ((today - last).num_days() > usual).then_some(last)
}

/// When something comes next: what has been decided, or else only when it came a year before.
/// `what` is the name of the day that decides who gets it.
pub(super) fn next(payouts: &Payouts, today: NaiveDate, what: &str) -> Option<String> {
    if quiet_since(payouts, today).is_some() {
        return None;
    }
    let day = |day: NaiveDate| match day.year() == today.year() {
        true => format::month_day(day),
        false => format::full_day(day),
    };
    if let Some(next) = payouts.announced(today) {
        let amount = format::per_share(payouts.symbol.country().currency(), next.amount);
        let amount = match is_english() {
            false => format!("{amount}{}", format::particle(&amount, "을", "를")),
            true => amount,
        };
        let owner = trf!("{}에 주식을 가진 주주", "Holders on {}", day(next.day));
        let words = match next.paid_on {
            Some(paid) => trf!(
                "{owner}에게 {amount} {}에 줍니다.",
                "{owner} get {amount} per share on {}.",
                day(paid)
            ),
            None => trf!(
                "{owner}에게 {amount} 줍니다. 지급일은 아직 알 수 없습니다.",
                "{owner} get {amount} per share. The pay date isn't known yet."
            ),
        };
        return Some(match next.day >= today {
            true => words,
            false => trf!(
                "{words} 지금 사면 이 배당은 받지 못합니다.",
                "{words} Whoever buys now doesn't get it."
            ),
        });
    }
    let before = payouts.last_time(today)?.day;
    let (date, year) = (format::month_day(before), before.year());
    let was = trf!("{date}이 {what}이었습니다.", "the {what} was {date}.");
    Some(match today.year() - year {
        1 => trf!(
            "지난해에는 {was} 올해 날짜는 아직 확인되지 않았습니다.",
            "Last year {was} The date for this year isn't confirmed yet."
        ),
        0 => trf!(
            "올해는 {was} 내년 날짜는 아직 확인되지 않았습니다.",
            "This year {was} The date for next year isn't confirmed yet."
        ),
        _ => trf!(
            "{year}년에는 {was} 그다음 해 몫은 아직 발표되지 않았습니다.",
            "In {year} {was} Nothing has been announced for the year after."
        ),
    })
}

// --- Years --------------------------------------------------------------------

/// What came only once may be the sum of that and of what always comes, if nothing else came in
/// its place. Returns the part that always comes.
fn usual_part(payouts: &Payouts, i: usize, today: NaiveDate) -> Option<Decimal> {
    let paid = &payouts.paid;
    let year = paid.get(i)?.day.year();
    if year >= today.year() || !payouts.is_single(i) {
        return None;
    }
    let usual = |of: i32| {
        let all = paid.iter().enumerate().filter(|(_, p)| p.day.year() == of);
        all.filter(|(i, _)| !payouts.is_single(*i)).count()
    };
    let count = usual(year) + 1;
    if count == 1 && i + 1 == paid.len() {
        // It is all that the year has brought, and may have become the usual one.
        return None;
    }
    let has_gap = usual(year - 1) == count || usual(year + 1) == count;
    let before = (0..i).rev().find(|i| !payouts.is_single(*i));
    let near = before.or((i + 1..paid.len()).find(|i| !payouts.is_single(*i)))?;
    has_gap.then_some(paid[near].amount)
}

fn ends_of(years: &[Year]) -> Option<[i32; 2]> {
    Some([years.first()?.year, years.last()?.year])
}

/// The same that [`Payouts::record`] tells of payments, for years of which only the sums are
/// known.
fn record_of(years: &[Year]) -> Record {
    const MONTHS: u32 = 12;
    let whole: Vec<&Year> = years.iter().filter(|year| year.is_whole).collect();
    let (Some(first), Some(last)) = (whole.first(), whole.last()) else {
        return Record::default();
    };
    let day = |year: i32, month: u32| NaiveDate::from_ymd_opt(year, month, 1);
    let paid = whole.iter().flat_map(|year| {
        let amount = year.usual / Decimal::from(MONTHS);
        (1..=MONTHS).filter_map(move |month| {
            Some(Payout {
                day: day(year.year, month)?,
                paid_on: None,
                amount,
            })
        })
    });
    let payouts = Payouts {
        symbol: Symbol::new("A"),
        since: day(first.year, 1).unwrap_or_default(),
        paid: paid.collect(),
        source: String::new(),
        origin: Origin::Live,
    };
    payouts.record(day(last.year + 1, 7).unwrap_or_default())
}

#[cfg(test)]
pub(super) mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::sample;

    use super::*;

    pub fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    /// Four times a year, so much each time.
    pub fn quarterly(symbol: &str, from: i32, each: &[Decimal]) -> Payouts {
        let paid = each.iter().zip(from..).flat_map(|(amount, year)| {
            [(3, 14), (6, 13), (9, 15), (12, 1)].map(|(month, day)| Payout {
                day: NaiveDate::from_ymd_opt(year, month, day).unwrap(),
                paid_on: None,
                amount: *amount,
            })
        });
        Payouts {
            symbol: Symbol::new(symbol),
            since: NaiveDate::from_ymd_opt(from, 1, 2).unwrap(),
            paid: paid.collect(),
            source: String::new(),
            origin: Origin::Live,
        }
    }

    fn totals(history: &History) -> Vec<(i32, Decimal)> {
        history.years.iter().map(|y| (y.year, y.total)).collect()
    }

    #[test]
    fn a_year_that_has_just_begun_is_no_fall() {
        let paid = quarterly("KO", 2017, &[dec!(0.1); 10]);
        let history = History::of_payments(&paid, day("2027-01-02"));
        assert_eq!(history.years.last().unwrap().year, 2026);
        // As soon as something has come it is there, but nobody compares it.
        let mut paid = paid;
        paid.paid.push(Payout {
            day: day("2027-03-14"),
            paid_on: None,
            amount: dec!(0.11),
        });
        let history = History::of_payments(&paid, day("2027-04-01"));
        let now = history.years.last().unwrap();
        assert_eq!(
            (now.year, now.total, now.is_whole),
            (2027, dec!(0.11), false)
        );
        let last = history.years.len() - 1;
        assert!(
            matches!(history.about(last, Currency::Usd), About::Words(words) if words == "지금까지")
        );
        assert!(
            matches!(history.about(last - 1, Currency::Usd), About::By(rate) if rate.is_zero())
        );
    }

    #[test]
    fn who_has_only_begun_has_empty_years_before() {
        let mut paid = quarterly("META", 2024, &[dec!(0.5), dec!(0.525), dec!(0.55)]);
        paid.since = day("1997-01-02");
        let history = History::of_payments(&paid, day("2027-01-02"));
        assert_eq!(history.years.len(), 10);
        assert_eq!(history.years[6].total, dec!(0));
        assert_eq!(history.years[7].total, dec!(2));
        assert_eq!(history.step(7), None);
        // Of what was before that nobody knows anything.
        paid.since = day("2024-01-02");
        let history = History::of_payments(&paid, day("2027-01-02"));
        assert_eq!(history.years.len(), 3);
        // Half a year of knowledge is no year.
        paid.since = day("2024-05-02");
        paid.paid.remove(0);
        let history = History::of_payments(&paid, day("2027-01-02"));
        assert_eq!(history.years[0].year, 2025);
        paid.paid.clear();
        assert!(!History::of_payments(&paid, day("2027-01-02")).has_paid());
    }

    #[test]
    fn what_came_only_once_is_told_apart() {
        let mut paid = quarterly(
            "COST",
            2021,
            &[dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.4)],
        );
        let once = Payout {
            day: day("2023-12-27"),
            paid_on: None,
            amount: dec!(15),
        };
        paid.paid.insert(12, once);
        let history = History::of_payments(&paid, day("2026-01-02"));
        let year = &history.years[2];
        assert_eq!(
            (year.total, year.usual, year.once),
            (dec!(19.8), dec!(4.8), dec!(15))
        );
        let About::Words(words) = history.about(2, Currency::Usd) else {
            panic!("a change that is none");
        };
        assert_eq!(words, "평소보다 크게 많은 배당 $15.00 포함");
        // The year after it has not fallen.
        assert!(matches!(history.about(3, Currency::Usd), About::By(rate) if rate > dec!(0.08)));
        assert_eq!(history.record.raised, 4);
    }

    #[test]
    fn what_came_once_may_have_the_usual_payment_in_it() {
        let each = [dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.4)];
        let mut paid = quarterly("MSFT", 2021, &each);
        paid.paid[9].amount = dec!(4.8);
        let history = History::of_payments(&paid, day("2026-01-02"));
        let year = &history.years[2];
        assert_eq!(
            (year.total, year.usual, year.once),
            (dec!(8.4), dec!(4.8), dec!(3.6))
        );
        assert_eq!((history.record.raised, history.record.cut), (4, None));
        // In the year under way the others may still come.
        let history = History::of_payments(&paid, day("2023-10-02"));
        assert_eq!(history.years.last().unwrap().once, dec!(4.8));
    }

    #[test]
    fn a_last_payment_of_a_whole_year_is_no_exception() {
        let mut paid = quarterly("SAP", 2019, &[]);
        for (year, amount) in (2019..).zip([1, 1, 1, 1, 1, 1, 1, 3]) {
            paid.paid.push(Payout {
                day: NaiveDate::from_ymd_opt(year, 5, 12).unwrap(),
                paid_on: None,
                amount: amount.into(),
            });
        }
        let history = History::of_payments(&paid, day("2027-01-02"));
        let last = history.years.last().unwrap();
        assert_eq!((last.usual, last.once), (dec!(3), dec!(0)));
        assert_eq!((history.record.raised, history.record.cut), (1, None));
    }

    #[test]
    fn korean_years_come_from_the_reports() {
        let today = sample::now().date_naive();
        let samsung = Symbol::new("005930");
        let f = sample::fundamentals(&samsung).unwrap();
        let payouts = sample::payouts(&samsung).unwrap();
        let history = History::of(&samsung, Some(&payouts), Some(&f), today).unwrap();
        assert!(history.is_reported);
        let told = f.years.iter().filter_map(|y| y.dividend_per_share);
        assert_eq!(history.years.len(), told.count());
        let sums = history.years.iter().map(|y| Some(y.total));
        assert!(sums.eq(f.years.iter().map(|y| y.dividend_per_share)));
        // Without them the announcements are all there is.
        let history = History::of(&samsung, Some(&payouts), None, today).unwrap();
        assert!(!history.is_reported);
        assert_eq!(History::of(&samsung, None, None, today), None);
        // American payments go back farther than the reports, unless nobody has them.
        let nvidia = Symbol::new("NVDA");
        let f = sample::fundamentals(&nvidia).unwrap();
        let payouts = sample::payouts(&nvidia).unwrap();
        let of = |payouts| History::of(&nvidia, payouts, Some(&f), today).unwrap();
        assert!(of(Some(&payouts)).years.len() > 15);
        assert!(of(None).is_reported);
    }

    #[test]
    fn reports_tell_the_years_in_a_row() {
        let mut f = sample::fundamentals(&Symbol::new("NVDA")).unwrap();
        for (year, each) in f.years.iter_mut().zip([1, 2, 2, 3, 4]) {
            year.dividend_per_share = Some(each.into());
        }
        let history = History::of_reports(&f).unwrap();
        let record = &history.record;
        assert_eq!((record.steps, record.raised, record.kept), (4, 2, 4));
        // A gap ends it, and the last report may still lack it.
        f.years[1].dividend_per_share = None;
        assert_eq!(History::of_reports(&f).unwrap().years.len(), 3);
        f.years[4].dividend_per_share = None;
        let history = History::of_reports(&f).unwrap();
        assert_eq!(totals(&history).len(), 2);
        for year in &mut f.years {
            year.dividend_per_share = None;
        }
        assert_eq!(History::of_reports(&f), None);
    }

    #[test]
    fn it_is_counted_how_often_it_was_more() {
        let each = [dec!(1), dec!(1.2), dec!(1.1), dec!(1.1), dec!(1.3)];
        let paid = quarterly("QQQ", 2022, &each);
        let history = History::of_payments(&paid, day("2027-01-02"));
        assert_eq!(history.rises(), [2, 4]);
        assert_eq!(History::default().rises(), [0, 0]);
    }

    /// Nobody in America tells it before, so only the last year does.
    #[test]
    fn the_next_day_is_only_that_of_a_year_before() {
        let ko = quarterly("KO", 2023, &[dec!(0.5); 4]);
        let told = |today: &str| next(&ko, day(today), "배당락일");
        assert_eq!(
            told("2027-01-02").unwrap(),
            "지난해에는 3월 14일이 배당락일이었습니다. 올해 날짜는 아직 확인되지 않았습니다."
        );
        // Of this year everything has come already.
        assert_eq!(
            told("2026-12-10").unwrap(),
            "올해는 3월 14일이 배당락일이었습니다. 내년 날짜는 아직 확인되지 않았습니다."
        );
        // Nothing is expected from who has stopped.
        assert_eq!(told("2027-08-01"), None);
    }

    #[test]
    fn what_a_korean_company_has_decided_is_told_as_it_is() {
        let mut samsung = quarterly("005930", 2025, &[dec!(361); 2]);
        let last = samsung.paid.last_mut().unwrap();
        (last.day, last.paid_on) = (day("2026-12-31"), Some(day("2027-04-17")));
        let told =
            |payouts: &Payouts, today: &str| next(payouts, day(today), "배당 기준일").unwrap();
        assert_eq!(
            told(&samsung, "2026-12-20"),
            "12월 31일에 주식을 가진 주주에게 361원을 2027년 4월 17일에 줍니다."
        );
        // Who buys it after that day gets nothing of it any more.
        assert_eq!(
            told(&samsung, "2027-01-02"),
            "2026년 12월 31일에 주식을 가진 주주에게 361원을 4월 17일에 줍니다. 지금 사면 이 배당은 \
             받지 못합니다."
        );
        samsung.paid.last_mut().unwrap().paid_on = None;
        assert_eq!(
            told(&samsung, "2026-12-31"),
            "12월 31일에 주식을 가진 주주에게 361원을 줍니다. 지급일은 아직 알 수 없습니다."
        );
    }

    #[test]
    fn the_next_day_is_told_in_english() {
        vs_core::speak_here(vs_core::Language::English);
        let ko = quarterly("KO", 2023, &[dec!(0.5); 4]);
        assert_eq!(
            next(&ko, day("2027-01-02"), "ex-date").unwrap(),
            "Last year the ex-date was Mar 14. The date for this year isn't confirmed yet."
        );
        let mut samsung = quarterly("005930", 2025, &[dec!(361); 2]);
        let last = samsung.paid.last_mut().unwrap();
        (last.day, last.paid_on) = (day("2026-12-31"), Some(day("2027-04-17")));
        assert_eq!(
            next(&samsung, day("2027-01-02"), "record date").unwrap(),
            "Holders on Dec 31, 2026 get ₩361 per share on Apr 17. Whoever buys now doesn't get it."
        );
    }

    #[test]
    fn who_is_only_late_has_not_stopped() {
        let ko = quarterly("KO", 2023, &[dec!(0.5); 4]);
        let since = |payouts: &Payouts, today: &str| quiet_since(payouts, day(today));
        assert_eq!(since(&ko, "2027-04-15"), None);
        assert_eq!(since(&ko, "2027-06-15"), Some(day("2026-12-01")));
        // Once a year is never on the same day.
        let mut sap = quarterly("SAP", 2019, &[]);
        for year in 2019..2027 {
            sap.paid.push(Payout {
                day: NaiveDate::from_ymd_opt(year, 5, 12).unwrap(),
                paid_on: None,
                amount: dec!(1),
            });
        }
        assert_eq!(since(&sap, "2027-06-20"), None);
        assert_eq!(since(&sap, "2027-08-20"), Some(day("2026-05-12")));
        sap.paid.clear();
        assert_eq!(since(&sap, "2027-08-20"), None);
    }

    #[test]
    fn growth_goes_back_as_far_as_the_record() {
        let paid = quarterly(
            "KO",
            2021,
            &[dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.4)],
        );
        let history = History::of_payments(&paid, day("2026-01-02"));
        let names: Vec<String> = history.growth().into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["2025년", "3년 연평균"]);
        assert!(History::default().growth().is_empty());
    }
}
