//! What companies and funds pay for each share, and what has come of it.

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use serde::{Deserialize, Serialize};

use crate::maths::{above_zero, growth, share};
use crate::{Country, Currency, Origin, Symbol};

/// What a company or a fund has paid for each share.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Payout {
    /// In America, who buys on this day doesn't get it any more. In Korea, who owns the share on
    /// this day gets it, so it has to be bought two trading days before.
    pub day: NaiveDate,
    /// When the money comes, if that is told.
    pub paid_on: Option<NaiveDate>,
    /// As after the splits since then.
    pub amount: Decimal,
}

/// Every payment that is known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Payouts {
    pub symbol: Symbol,
    /// The first day that is known. What was paid before isn't.
    pub since: NaiveDate,
    /// Oldest first.
    pub paid: Vec<Payout>,
    pub source: String,
    pub origin: Origin,
}

impl Payouts {
    /// Those up to a day.
    fn until(&self, day: NaiveDate) -> &[Payout] {
        &self.paid[..self.paid.partition_point(|p| p.day <= day)]
    }

    /// What it paid within the year up to a day. `None` if less than a year is known. The days
    /// of payment move from year to year, so no payment counts together with the same one of
    /// the year before, and none is missing because it comes some days later.
    pub fn year(&self, day: NaiveDate) -> Option<&[Payout]> {
        const LATE: i64 = 20;
        if self.since + Duration::days(365) > day {
            return None;
        }
        let known = self.until(day);
        let end = match known.last() {
            // What its last day brings is only decided weeks later. Until then the year ends with
            // the last one that was decided, or there would seem to be less.
            Some(last) if self.is_korean() && !self.is_overdue(day) => last.day,
            _ => day,
        };
        let start = known.partition_point(|p| p.day <= end - Duration::days(365 + LATE));
        let year = &known[start..];
        let Some(last) = year.last() else {
            return Some(year);
        };
        // Of many payments, the one of eleven months ago isn't the same one again.
        let same = if year.len() <= 7 { 330 } else { 360 };
        let again = year.partition_point(|p| (last.day - p.day).num_days() >= same);
        Some(&year[again..])
    }

    /// Whether the last payment before a day is so long ago that another one should have come.
    fn is_overdue(&self, day: NaiveDate) -> bool {
        let known = self.until(day);
        let Some(last) = known.last() else {
            return false;
        };
        let days = known[known.len().saturating_sub(5)..].windows(2);
        let gaps = days.map(|pair| (pair[1].day - pair[0].day).num_days());
        // Korean companies may decide months after the day that counts. Who pays once a year
        // doesn't do so on the same day.
        let most = if self.is_korean() { 500 } else { 430 };
        let usual = gaps.max().map_or(most, |gap| (gap * 3 / 2 + 15).min(most));
        (day - last.day).num_days() > usual
    }

    /// The day of the last payment, if the next one should have come long ago and none has been
    /// announced.
    pub fn quiet_since(&self, today: NaiveDate) -> Option<NaiveDate> {
        let last = self.paid.last()?.day;
        (last <= today && self.is_overdue(today)).then_some(last)
    }

    /// What was paid in the year up to a day, as a share of a price. Zero if that is nothing.
    pub fn yield_at(&self, day: NaiveDate, price: Decimal) -> Option<Decimal> {
        let paid = self.year(day)?.iter().map(|p| p.amount).sum();
        share(Some(paid), Some(price)).map(|v| v.round_dp(4))
    }

    /// Payments that are far above those around them and didn't come again a year before or
    /// later. They say nothing about what comes every year.
    pub fn is_single(&self, i: usize) -> bool {
        const AROUND: usize = 4;
        let Some(payment) = self.paid.get(i) else {
            return false;
        };
        let around = self.paid[i.saturating_sub(AROUND)..].iter();
        let around = around.take(AROUND + AROUND.min(i) + 1);
        let mut others: Vec<Decimal> = around
            .filter(|p| !std::ptr::eq(*p, payment))
            .map(|p| p.amount)
            .collect();
        if others.len() < AROUND {
            return false;
        }
        others.sort();
        let is_far = payment.amount > others[others.len() / 2] * Decimal::new(18, 1);
        let is_again = |p: &Payout| {
            let apart = (p.day - payment.day).num_days().abs();
            (330..=400).contains(&apart) && p.amount > payment.amount * Decimal::new(6, 1)
        };
        is_far && !self.paid.iter().any(is_again)
    }

    /// What came in each calendar year, oldest first, with those in between that had nothing.
    pub fn years(&self, today: NaiveDate) -> Vec<PaidYear> {
        let known = self.paid.iter().filter(|p| p.day <= today);
        let Some(first) = known.clone().next().map(|p| p.day.year()) else {
            return Vec::new();
        };
        let mut years: Vec<PaidYear> = (first..=today.year())
            .map(|year| PaidYear {
                year,
                total: Decimal::ZERO,
                usual: Decimal::ZERO,
                count: 0,
                is_whole: year < today.year() && self.since.year() < year
                    || self.since.year() == year && self.since.ordinal() <= 10,
            })
            .collect();
        let mut counts = vec![0_usize; years.len()];
        for (i, payment) in known.enumerate() {
            let at = (payment.day.year() - first) as usize;
            years[at].count += 1;
            years[at].total += payment.amount;
            if !self.is_single(i) {
                counts[at] += 1;
                years[at].usual += payment.amount;
            }
        }
        if let Some(now) = years.last_mut() {
            now.is_whole &= now.year < today.year();
        }
        // The day of a payment may slip from December to January. Then one year has one too
        // many, and another one lacks it.
        for at in 0..years.len() {
            let (count, near) = (counts[at], at.saturating_sub(3)..(at + 4).min(counts.len()));
            let near: Vec<usize> = near
                .filter(|other| *other != at && years[*other].is_whole && counts[*other] > 0)
                .map(|other| counts[other])
                .collect();
            let often = |count: &usize| near.iter().filter(|n| *n == count).count();
            let Some(usual) = near.iter().copied().max_by_key(often) else {
                continue;
            };
            // Otherwise somebody has stopped to pay, or begun to do so more often.
            let missing = (2 * usual).saturating_sub(count);
            let is_beside =
                |other: Option<usize>| other.and_then(|at| counts.get(at)) == Some(&missing);
            let is_slip = count > 0
                && count.abs_diff(usual) == 1
                && (is_beside(at.checked_sub(1)) || is_beside(Some(at + 1)));
            if usual >= 4 && is_slip && years[at].is_whole {
                let whole = years[at].usual * Decimal::from(usual) / Decimal::from(count);
                years[at].usual = whole.round_dp(6);
            }
        }
        // Who began to pay in the middle of a year paid less for no other reason.
        if let [begin, next, ..] = years.as_mut_slice()
            && counts[0] < counts[1]
            && next.is_whole
        {
            begin.is_whole = false;
        }
        // Korean companies decide in spring what December brings.
        if let [.., before, last, now] = years.as_mut_slice()
            && self.is_korean()
            && last.count < before.count
            && today < NaiveDate::from_ymd_opt(now.year, 4, 15).unwrap_or(today)
        {
            last.is_whole = false;
        }
        years
    }

    fn is_korean(&self) -> bool {
        self.symbol.country() == Country::Kr
    }

    /// How the last year that is over compares with those before it.
    pub fn record(&self, today: NaiveDate) -> Record {
        let whole = self.years(today).into_iter().filter(|y| y.is_whole);
        Record::of(whole.map(|y| (y.year, y.usual)))
    }

    /// What is still to come, if it has been announced. Only Korean companies tell that here.
    pub fn announced(&self, today: NaiveDate) -> Option<&Payout> {
        let is_ahead = |p: &&Payout| p.day >= today || p.paid_on.is_some_and(|day| day >= today);
        self.paid.iter().find(is_ahead)
    }

    /// The payment of last year that the next one would be a year after. Nobody has said that it
    /// comes again.
    pub fn last_time(&self, today: NaiveDate) -> Option<&Payout> {
        /// Payments of the same quarter are never further apart.
        const NEAR: i64 = 20;
        let known = self.until(today);
        let newest = known.last()?.day;
        let passed = match self.is_korean() {
            // The day may be over before anybody decides what it brings.
            true => newest + Duration::days(NEAR),
            false => (newest + Duration::days(NEAR)).max(today),
        };
        let passed = passed - Duration::days(365);
        let next = known.iter().find(|p| p.day > passed)?;
        // Who pays once a year and is late hasn't stopped yet.
        ((newest - next.day).num_days() < 365 && newest + Duration::days(400) > today)
            .then_some(next)
    }
}

/// What a share got in a calendar year.
#[derive(Clone, Debug, PartialEq)]
pub struct PaidYear {
    pub year: i32,
    pub total: Decimal,
    /// Without [`Payouts::is_single`], and as if there had been as many payments as in the
    /// years around it. Only this can be compared.
    pub usual: Decimal,
    pub count: usize,
    /// Whether the year is over and known from its start.
    pub is_whole: bool,
}

/// How reliable the payments have been, by [`PaidYear::usual`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    /// The last year that is over.
    pub last: Option<i32>,
    /// So many years in a row, up to the last one, it was more than the year before.
    pub raised: usize,
    /// The same for not less.
    pub kept: usize,
    /// How many years can be compared with the one before. A run as long as that may be longer.
    pub steps: usize,
    /// The last year that had less than the one before, and by how much: -0.3 is 30 % less.
    pub cut: Option<(i32, Decimal)>,
    /// A year, over the last 1, 3, 5 and 10 years.
    pub growth: [Option<Decimal>; 4],
}

impl Record {
    /// Rounding after a split is no change.
    pub const SAME: Decimal = Decimal::from_parts(3, 0, 0, false, 3);

    /// Of years that are over, oldest first, with what usually comes in each of them.
    pub fn of(years: impl IntoIterator<Item = (i32, Decimal)>) -> Self {
        let years: Vec<(i32, Decimal)> = years.into_iter().collect();
        let change = |pair: &[(i32, Decimal)]| growth(Some(pair[0].1), Some(pair[1].1));
        let steps: Vec<(i32, Option<Decimal>)> = years
            .windows(2)
            .map(|pair| (pair[1].0, change(pair)))
            .collect();
        let run = |is_it: fn(Decimal) -> bool| {
            let steps = steps.iter().rev();
            steps.take_while(|(_, by)| by.is_some_and(is_it)).count()
        };
        let cut = steps.iter().rev().find_map(|(year, by)| {
            let by = by.filter(|by| *by < -Self::SAME)?;
            Some((*year, by))
        });
        let growth = [1, 3, 5, 10].map(|span| {
            let (last, now) = years.last()?;
            let (_, before) = years.iter().find(|(year, _)| *year == last - span)?;
            let whole = share(above_zero(Some(*now)), Some(*before))?;
            let rate = whole.to_f64()?.powf(1.0 / f64::from(span)) - 1.0;
            Some(Decimal::from_f64(rate)?.round_dp(4))
        });
        Self {
            last: years.last().map(|(year, _)| *year),
            raised: run(|by| by > Self::SAME),
            kept: run(|by| by >= -Self::SAME),
            steps: steps.len(),
            cut,
            growth,
        }
    }
}

/// What a share gets within a year, for everything that somebody owns.
#[derive(Clone, Debug, PartialEq)]
pub struct Yearly {
    /// Of the last twelve months that are known. Zero if nothing was paid.
    pub per_share: Decimal,
    /// The last day of these.
    pub until: NaiveDate,
    pub source: String,
    pub origin: Origin,
}

/// A dividend that has come into the account.
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    /// `None` if the broker doesn't know it any more.
    pub symbol: Option<Symbol>,
    pub day: NaiveDate,
    pub currency: Currency,
    /// Before taxes.
    pub amount: Decimal,
    pub tax: Decimal,
    /// What has arrived.
    pub net: Decimal,
    /// Won for a dollar on that day.
    pub usd_krw: Option<Decimal>,
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    /// The days of the real ones move by some days a year.
    fn fund(days: &[&str]) -> Payouts {
        let paid = days.iter().map(|day| Payout {
            day: day.parse().unwrap(),
            paid_on: None,
            amount: dec!(0.25),
        });
        Payouts {
            symbol: Symbol::new("SCHD"),
            since: NaiveDate::from_ymd_opt(2023, 1, 2).unwrap(),
            paid: paid.collect(),
            source: String::new(),
            origin: Origin::Live,
        }
    }

    #[test]
    fn a_year_of_payments_has_each_of_them_once() {
        let quarters = fund(&[
            "2023-03-22",
            "2023-06-21",
            "2023-09-20",
            "2023-12-06",
            "2024-03-20",
            "2024-06-26",
            "2024-09-25",
            "2024-12-11",
            "2025-03-26",
            "2025-06-25",
            "2025-09-24",
            "2025-12-10",
        ]);
        let months = fund(&[
            "2023-02-01",
            "2023-03-01",
            "2023-04-03",
            "2023-05-01",
            "2023-06-01",
            "2023-07-03",
            "2023-08-01",
            "2023-09-01",
            "2023-10-02",
            "2023-11-01",
            "2023-12-01",
            "2023-12-15",
            "2024-02-01",
            "2024-03-01",
            "2024-04-01",
            "2024-05-01",
            "2024-06-03",
            "2024-07-01",
            "2024-08-01",
            "2024-09-03",
            "2024-10-01",
            "2024-11-01",
            "2024-12-02",
            "2024-12-18",
        ]);
        let first = NaiveDate::from_ymd_opt(2024, 1, 15).unwrap();
        for i in 0..370 {
            let day = first + Duration::days(i);
            assert_eq!(quarters.year(day).unwrap().len(), 4, "{day}");
            assert_eq!(months.year(day).unwrap().len(), 12, "{day}");
        }
        assert_eq!(quarters.yield_at(first, dec!(25)), Some(dec!(0.04)));
        // Less than a year is no year, and who has stopped pays nothing.
        assert_eq!(
            quarters.yield_at(first - Duration::days(30), dec!(25)),
            None
        );
        let late = first + Duration::days(1200);
        assert_eq!(quarters.yield_at(late, dec!(25)), Some(dec!(0)));
    }

    #[test]
    fn a_payment_that_comes_a_week_earlier_counts_once() {
        let once = fund(&["2023-05-18", "2024-05-16", "2025-05-08"]);
        let quarters = fund(&[
            "2024-03-14",
            "2024-06-13",
            "2024-09-12",
            "2024-12-12",
            "2025-03-07",
            "2025-06-12",
            "2025-09-11",
            "2025-12-11",
        ]);
        for day in day("2025-01-01").iter_days().take(400) {
            assert_eq!(once.year(day).unwrap().len(), 1, "{day}");
            assert_eq!(quarters.year(day).unwrap().len(), 4, "{day}");
        }
    }

    /// In Korea the day is over long before anybody decides what it brings.
    #[test]
    fn a_korean_year_is_whole_before_the_next_payment_is_decided() {
        let years = || 2022..2026;
        let decided = |year: i32, of: &str, on: &str| (day(&format!("{year}-{of}")), day(on));
        let once: Vec<_> = years()
            .map(|year| decided(year, "12-31", &format!("{}-02-20", year + 1)))
            .collect();
        let quarters = [
            ("03-31", 0, "04-30"),
            ("06-30", 0, "07-31"),
            ("09-30", 0, "10-30"),
            ("12-31", 1, "01-29"),
        ];
        let quarters: Vec<_> = years()
            .flat_map(|year| {
                quarters.map(|(of, later, on)| decided(year, of, &format!("{}-{on}", year + later)))
            })
            .collect();
        for (all, count) in [(once, 1), (quarters, 4)] {
            let known = |today: NaiveDate| {
                let known = all.iter().filter(|(_, told)| *told <= today);
                let known: Vec<String> = known.map(|(day, _)| day.to_string()).collect();
                let known: Vec<&str> = known.iter().map(String::as_str).collect();
                Payouts {
                    symbol: Symbol::new("005930"),
                    ..fund(&known)
                }
            };
            for today in day("2024-03-01").iter_days().take(790) {
                let paid = known(today).year(today).unwrap().len();
                assert_eq!(paid, count, "{today}");
            }
            // Who pays no more has paid nothing in the end.
            let late = day("2025-12-31") + Duration::days(501);
            assert_eq!(known(late).year(late).unwrap().len(), 0);
        }
    }

    #[test]
    fn who_is_only_late_has_not_stopped() {
        let quarters = quarterly(2023, &[dec!(0.5); 4]);
        let since = |payouts: &Payouts, today: &str| payouts.quiet_since(day(today));
        assert_eq!(since(&quarters, "2027-04-15"), None);
        assert_eq!(since(&quarters, "2027-06-15"), Some(day("2026-12-01")));
        // Nor has who has announced another one.
        assert_eq!(since(&quarters, "2025-06-15"), None);
        // Once a year is never on the same day.
        let mut once = fund(&["2023-05-12", "2024-05-12", "2025-05-12", "2026-05-12"]);
        assert_eq!(since(&once, "2027-06-20"), None);
        assert_eq!(since(&once, "2027-08-20"), Some(day("2026-05-12")));
        once.paid.clear();
        assert_eq!(since(&once, "2027-08-20"), None);
    }

    /// Four times a year, so much each time.
    fn quarterly(from: i32, each: &[Decimal]) -> Payouts {
        let mut paid = Vec::new();
        for (i, amount) in each.iter().enumerate() {
            for (month, day) in [(3, 14), (6, 13), (9, 15), (12, 1)] {
                paid.push(Payout {
                    day: NaiveDate::from_ymd_opt(from + i as i32, month, day).unwrap(),
                    paid_on: None,
                    amount: *amount,
                });
            }
        }
        Payouts {
            since: NaiveDate::from_ymd_opt(from, 1, 2).unwrap(),
            paid,
            ..fund(&[])
        }
    }

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn a_record_tells_raises_and_cuts() {
        let today = day("2027-01-02");
        let raised = quarterly(
            2021,
            &[dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.4), dec!(2)],
        );
        let record = raised.record(today);
        assert_eq!(
            (record.last, record.raised, record.steps),
            (Some(2026), 5, 5)
        );
        assert_eq!(record.cut, None);
        assert_eq!(record.growth[2], Some(dec!(0.1487)));
        assert_eq!(record.growth[3], None);
        let cut = quarterly(
            2021,
            &[dec!(1), dec!(1), dec!(0.5), dec!(0.5), dec!(0.6), dec!(0.7)],
        );
        let record = cut.record(today);
        assert_eq!((record.raised, record.kept), (2, 3));
        assert_eq!(record.cut, Some((2023, dec!(-0.5))));
        // Who stops has cut it, too.
        let mut stopped = raised.clone();
        stopped.paid.retain(|p| p.day.year() < 2026);
        assert_eq!(stopped.record(today).cut, Some((2026, dec!(-1))));
        assert_eq!(fund(&[]).record(today), Record::default());
    }

    #[test]
    fn a_year_under_way_is_not_compared() {
        let today = day("2026-07-01");
        let mut all = quarterly(2023, &[dec!(1), dec!(1.1), dec!(1.2), dec!(1.3)]);
        all.paid.retain(|p| p.day <= today);
        let record = all.record(today);
        assert_eq!(
            (record.last, record.raised, record.cut),
            (Some(2025), 2, None)
        );
        assert_eq!(all.years(today).last().unwrap().count, 2);
    }

    #[test]
    fn single_payments_and_days_that_slip_change_nothing() {
        let today = day("2027-01-02");
        let mut all = quarterly(2022, &[dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.4)]);
        all.paid.insert(
            8,
            Payout {
                day: day("2024-01-10"),
                paid_on: None,
                amount: dec!(15),
            },
        );
        assert!(all.is_single(8) && (0..8).all(|i| !all.is_single(i)));
        let year = &all.years(today)[2];
        assert_eq!(
            (year.total, year.usual, year.count),
            (dec!(19.8), dec!(4.8), 5)
        );
        assert_eq!(all.record(today).raised, 4);
        // The last one of 2025 comes in January.
        let last = all.paid.iter_mut().find(|p| p.day == day("2025-12-01"));
        last.unwrap().day = day("2026-01-02");
        let years = all.years(today);
        assert_eq!((years[3].count, years[3].usual), (3, dec!(5.2)));
        assert_eq!((years[4].count, years[4].usual), (5, dec!(5.52)));
        assert_eq!(all.record(today).raised, 4);
    }

    #[test]
    fn who_stops_within_a_year_has_paid_less() {
        let mut all = quarterly(2022, &[dec!(1), dec!(1), dec!(1)]);
        all.paid.pop();
        let record = all.record(day("2025-06-01"));
        assert_eq!(record.cut, Some((2024, dec!(-0.25))));
        // Every month, and once a day later than usual.
        let mut months = quarterly(2022, &[]);
        for month in 0..60 {
            let of = NaiveDate::from_ymd_opt(2022 + month / 12, month as u32 % 12 + 1, 3);
            months.paid.push(Payout {
                day: of.unwrap(),
                paid_on: None,
                amount: Decimal::ONE + Decimal::new(month.into(), 2),
            });
        }
        months.paid[35].day = day("2025-01-01");
        let years = months.years(day("2027-01-02"));
        assert_eq!(years[4].usual, years[4].total);
        assert_eq!(months.record(day("2027-01-02")).raised, 4);
    }

    #[test]
    fn every_sample_pays_something() {
        for stock in crate::sample::stocks() {
            let found = crate::sample::payouts(&stock.symbol).unwrap();
            assert!(found.paid.len() >= 12, "{}", stock.symbol);
            assert!(crate::sample::yearly(&stock.symbol).unwrap().per_share > Decimal::ZERO);
        }
    }

    #[test]
    fn a_raise_that_stays_is_not_a_single_payment() {
        let all = quarterly(2023, &[dec!(0.1), dec!(0.1), dec!(0.3), dec!(0.3)]);
        assert!((0..all.paid.len()).all(|i| !all.is_single(i)));
        // A small one in between and a large one at the end, every year.
        let halves = fund(&[
            "2022-08-10",
            "2023-04-10",
            "2023-08-10",
            "2024-04-10",
            "2024-08-09",
            "2025-04-10",
        ]);
        let mut halves = halves;
        for payment in &mut halves.paid {
            if payment.day.month() == 4 {
                payment.amount = dec!(1);
            }
        }
        assert!((0..halves.paid.len()).all(|i| !halves.is_single(i)));
    }

    #[test]
    fn the_next_payment_is_looked_up_a_year_before() {
        let all = quarterly(2025, &[dec!(1), dec!(1.1)]);
        let next = |today: &str| all.last_time(day(today)).map(|p| p.day.to_string());
        assert_eq!(next("2027-01-02").unwrap(), "2026-03-14");
        assert_eq!(next("2026-03-14").unwrap(), "2025-06-13");
        // It is some days late.
        assert_eq!(next("2026-03-10").unwrap(), "2025-03-14");
        assert_eq!(next("2028-06-01"), None);
        assert_eq!(all.announced(day("2027-01-02")), None);
        let mut korean = all.clone();
        korean.symbol = Symbol::new("005930");
        korean.paid.last_mut().unwrap().paid_on = Some(day("2027-01-20"));
        let coming = korean.announced(day("2027-01-02")).unwrap();
        assert_eq!(coming.day, day("2026-12-01"));
        // What the end of the year brings is only decided after it.
        korean.paid.pop();
        let winter = day("2027-01-02");
        assert_eq!(korean.record(winter).last, Some(2025));
        assert_eq!(korean.last_time(winter).unwrap().day, day("2025-12-01"));
        assert_eq!(korean.record(day("2027-05-01")).last, Some(2026));
    }
}
