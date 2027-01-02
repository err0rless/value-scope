//! What the dividends of a stock say, in plain sentences. Fixed rules make them from what has been
//! paid and from the reports. What was paid is told as it was, and nobody promises that it goes
//! on like that.

use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{
    Country, Decimal, Figures, Fundamentals, Payout, Payouts, Symbol, is_english, tr, trf,
};

use crate::app::detail::findings::{self, in_words, whole_percent};
use crate::app::payouts::{self, History, Year};
use crate::format;

/// Everything that the sentences are made from.
pub struct Known<'a> {
    pub symbol: &'a Symbol,
    pub history: &'a History,
    /// The single payments, unless nobody has told them.
    pub payouts: Option<&'a Payouts>,
    pub f: Option<&'a Fundamentals>,
    pub today: NaiveDate,
}

/// What has become of it up to the last year that is over.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// So many times in a row it was more than the year before.
    Raised(usize),
    /// The same for not less, and for exactly the same.
    Kept(usize),
    Level(usize),
    /// What one year has brought against the one before it.
    More(i32, Decimal),
    Same(i32),
    Less(i32, Decimal),
    /// Less in the first of these years, and more again in the other one.
    Again([i32; 2]),
    /// There was nothing before that year, or only long before it.
    Begun(i32, bool),
}

impl<'a> Known<'a> {
    pub fn of(
        symbol: &'a Symbol,
        history: &'a History,
        payouts: Option<&'a Payouts>,
        f: Option<&'a Fundamentals>,
        today: NaiveDate,
    ) -> Self {
        // Without a single payment the years come from the reports, and so has everything else.
        let payouts = payouts.filter(|paid| !history.is_reported || !paid.paid.is_empty());
        Self {
            symbol,
            history,
            payouts,
            f,
            today,
        }
    }

    /// The payments of the last year, if anybody tells them.
    pub fn last_year(&self) -> Option<&'a [Payout]> {
        self.payouts?.year(self.today)
    }
}

impl Known<'_> {
    /// Where its payments come from decides what the days of them mean.
    fn is_korean(&self) -> bool {
        self.symbol.country() == Country::Kr
    }

    /// Whether what it pays was changed into dollars, and so moves with the rate. The reports
    /// only tell that in a note.
    pub fn is_converted(&self) -> bool {
        let notes = self.f.map_or(&[][..], |f| &f.notes);
        let mark = tr!("공시한 금액을 지금 환율", "converted at the current rate");
        let is_it = |note: &String| note.contains(mark);
        notes.iter().any(is_it)
    }

    /// The day of the last payment, if the next one should have come long ago.
    pub fn quiet_since(&self) -> Option<NaiveDate> {
        payouts::quiet_since(self.payouts?, self.today)
    }

    /// The last business year with a dividend, if there was none any more in the years after it.
    fn ended_in(&self) -> Option<i32> {
        let years = &self.history.years;
        let is_told = self.history.is_reported && self.payouts.is_none_or(|p| p.paid.is_empty());
        let is_over = years.last().is_some_and(|year| year.total.is_zero());
        let last = years.iter().rfind(|year| !year.total.is_zero())?;
        (is_told && is_over).then_some(last.year)
    }

    /// Whether nothing comes any more.
    pub fn has_stopped(&self) -> bool {
        self.quiet_since().is_some() || self.ended_in().is_some()
    }

    /// Whether there may have been more of a run than what is known of it. Who has begun to pay
    /// before everybody's eyes has no longer one.
    fn is_open_ended(&self, run: usize) -> bool {
        let begin = self.history.years.iter().find(|year| year.is_whole);
        let is_begun = begin.is_some_and(|year| year.total.is_zero());
        run == self.history.record.steps && !is_begun
    }

    /// The last year that brought something after one that didn't.
    fn begun(&self) -> Option<Way> {
        let years = &self.history.years;
        let starts = years.windows(2);
        let is_start = |pair: &[Year]| pair[0].total.is_zero() && !pair[1].total.is_zero();
        let at = starts.clone().rposition(is_start)?;
        let has_paid = years[..at].iter().any(|year| !year.total.is_zero());
        Some(Way::Begun(years[at + 1].year, has_paid))
    }

    fn way(&self) -> Option<Way> {
        let record = &self.history.record;
        let Some(last) = record.last.filter(|_| record.steps > 0) else {
            return self.begun();
        };
        let [by, ..] = record.growth;
        // As many years, from the last one on, in which nothing has changed at all.
        let whole = self.history.years.iter().rev().filter(|year| year.is_whole);
        let usual: Vec<Decimal> = whole.map(|year| year.usual).collect();
        let level = usual.windows(2).take_while(|pair| pair[0] == pair[1]);
        let level = level.count().min(record.kept);
        match (record.raised, record.kept) {
            (raised @ 2.., _) => Some(Way::Raised(raised)),
            (_, _) if level >= 2 => Some(Way::Level(level)),
            (_, kept @ 2..) => Some(Way::Kept(kept)),
            (1, _) => match record.cut {
                Some((year, _)) if year == last - 1 => Some(Way::Again([year, last])),
                _ => Some(Way::More(last, by?)),
            },
            (_, 1) => Some(Way::Same(last)),
            _ => match record.cut {
                Some((year, by)) if year == last => Some(Way::Less(year, by)),
                _ => self.begun(),
            },
        }
    }

    /// How much less the last payment was than the one a year before it, if that was less. Whole
    /// years don't show it before they are over.
    fn is_less_lately(&self) -> Option<Decimal> {
        const LEAST: Decimal = Decimal::from_parts(3, 0, 0, false, 2);
        let payouts = self.payouts?;
        let known = payouts.paid.partition_point(|p| p.day <= self.today);
        let usual = (0..known).rev().filter(|i| !payouts.is_single(*i));
        let mut usual = usual.map(|i| &payouts.paid[i]);
        let last = usual.next()?;
        let apart = |p: &&Payout| ((last.day - p.day).num_days() - 365).abs();
        let before = usual.filter(|p| apart(p) <= 35).min_by_key(apart)?;
        let less = (before.amount - last.amount).checked_div(before.amount)?;
        (less > LEAST).then_some(less)
    }

    /// What has become of it, as the start of a sentence that still needs its end.
    fn so_far(&self) -> Option<String> {
        let way = self.way()?;
        if is_english() {
            return Some(self.so_far_in_english(way));
        }
        let is_converted = self.is_converted();
        // They raise it, or it only has become more.
        let verb = |own: &'static str, other: &'static str| if is_converted { other } else { own };
        let front = if is_converted {
            "달러로 받은 배당이 "
        } else {
            ""
        };
        // The reports of a year come in the spring after it.
        let last = self.history.record.last;
        let until = match last.filter(|last| *last < self.today.year() - 1) {
            Some(year) => format!("{year}년까지 "),
            None => String::new(),
        };
        let words = match way {
            Way::Raised(run) if self.is_open_ended(run) => {
                format!("{until}{run}년 이상 해마다 {}", verb("늘렸", "늘었"))
            }
            Way::Raised(run) => format!("{until}{run}년 연속 {}", verb("늘렸", "늘었")),
            Way::Kept(run) => {
                let least = if self.is_open_ended(run) {
                    "이상"
                } else {
                    "동안"
                };
                let verb = verb("줄이지 않았", "줄지 않았");
                format!("{until}{run}년 {least} {verb}")
            }
            Way::Level(run) => {
                let least = if self.is_open_ended(run) {
                    "이상"
                } else {
                    "동안"
                };
                let verb = verb("같은 금액을 유지했", "그대로였");
                format!("{until}{run}년 {least} {verb}")
            }
            Way::More(year, by) => {
                format!("{year}년에 {} {}", rounded(by), verb("늘렸", "늘었"))
            }
            Way::Same(year) => {
                format!(
                    "{year}년에 {}",
                    verb("전해와 같은 금액을 줬", "전해와 같았")
                )
            }
            Way::Less(year, by) => {
                format!("{year}년에 {} {}", rounded(by), verb("줄였", "줄었"))
            }
            Way::Again([less, more]) => {
                let (down, up) = (verb("줄였다가", "줄었다가"), verb("늘렸", "늘었"));
                format!("{less}년에 {down} {more}년에 다시 {up}")
            }
            Way::Begun(year, is_again) => {
                let again = if is_again { "다시 " } else { "" };
                return Some(format!("{year}년에 배당을 {again}시작했"));
            }
        };
        Some(format!("{front}{words}"))
    }

    /// The same in English, which needs a full stop or something behind a comma.
    fn so_far_in_english(&self, way: Way) -> String {
        let last = self.history.record.last;
        let until = match last.filter(|last| *last < self.today.year() - 1) {
            Some(year) => format!(" through {year}"),
            None => String::new(),
        };
        let years = |run: usize| match (run, self.is_open_ended(run)) {
            (run, true) => format!("{run}+ years"),
            (1, false) => "1 year".into(),
            (run, false) => format!("{run} years"),
        };
        // They raise it, or it only has become more.
        if self.is_converted() {
            let words = match way {
                Way::Raised(run) if self.is_open_ended(run) => {
                    format!("rose every year for {}{until}", years(run))
                }
                Way::Raised(run) => format!("rose {run} years in a row{until}"),
                Way::Kept(run) => format!("didn't fall for {}{until}", years(run)),
                Way::Level(run) => format!("stayed the same for {}{until}", years(run)),
                Way::More(year, by) => format!("rose {} in {year}", rounded(by)),
                Way::Same(year) => format!("was the same in {year} as the year before"),
                Way::Less(year, by) => format!("fell {} in {year}", rounded(by)),
                Way::Again([less, more]) => format!("fell in {less} and rose again in {more}"),
                Way::Begun(year, is_again) => return begun_in_english(year, is_again),
            };
            return format!("In dollars, the dividend {words}");
        }
        match way {
            Way::Raised(run) if self.is_open_ended(run) => {
                format!("Raised every year for {}{until}", years(run))
            }
            Way::Raised(run) => format!("Raised {run} years in a row{until}"),
            Way::Kept(run) => format!("Not cut for {}{until}", years(run)),
            Way::Level(run) => format!("Kept at the same amount for {}{until}", years(run)),
            Way::More(year, by) => format!("Raised {} in {year}", rounded(by)),
            Way::Same(year) => format!("Kept at the same amount in {year} as the year before"),
            Way::Less(year, by) => format!("Cut {} in {year}", rounded(by)),
            Way::Again([less, more]) => format!("Cut in {less} and raised again in {more}"),
            Way::Begun(year, is_again) => begun_in_english(year, is_again),
        }
    }

    /// What part of the earnings of now it is, behind `so far,` or as a sentence of its own.
    fn of_earnings_in_english(&self, is_alone: bool) -> Option<String> {
        let latest = &self.f?.latest;
        let paid = latest.dividends.filter(|paid| *paid > Decimal::ZERO)?;
        let earned = latest.net_income?;
        let verb = if is_alone { "It pays" } else { "paying" };
        if earned <= Decimal::ZERO {
            return Some(format!("{verb} dividends despite a loss."));
        }
        let share = paid.checked_div(earned)?;
        let percent = in_words(&whole_percent(share));
        Some(match share {
            share if share <= Decimal::ONE => format!("{verb} out {percent} of net income."),
            share if share <= Decimal::TEN => {
                format!("{verb} out more than it earns: {percent} of net income.")
            }
            _ => format!("{verb} out far more than its net income."),
        })
    }

    /// What part of the earnings of now it is, as the end of a sentence.
    fn of_earnings(&self) -> Option<String> {
        if is_english() {
            return self.of_earnings_in_english(true);
        }
        let latest = &self.f?.latest;
        let paid = latest.dividends.filter(|paid| *paid > Decimal::ZERO)?;
        let earned = latest.net_income?;
        if earned <= Decimal::ZERO {
            return Some("적자인데도 배당을 줍니다.".into());
        }
        let share = paid.checked_div(earned)?;
        let percent = whole_percent(share);
        Some(match share {
            share if share <= Decimal::ONE => format!("순이익의 {percent}를 줍니다."),
            share if share <= Decimal::TEN => format!("순이익보다 많은 {percent}를 줍니다."),
            _ => "순이익보다 훨씬 많이 줍니다.".into(),
        })
    }

    /// What to know first, in one sentence.
    pub fn headline(&self) -> String {
        if !self.history.has_paid() {
            return match (self.payouts, self.history.is_reported) {
                (Some(payouts), _) => {
                    trf!(
                        "{}년 이후 배당한 기록이 없습니다.",
                        "No record of a dividend since {}.",
                        payouts.since.year()
                    )
                }
                (None, _) => {
                    let count = self.history.years.len();
                    match count {
                        1 if is_english() => "No dividends in the last fiscal year.".into(),
                        _ => trf!(
                            "최근 {count}개 사업연도 동안 배당이 없었습니다.",
                            "No dividends in the last {count} fiscal years."
                        ),
                    }
                }
            };
        }
        if let Some(day) = self.quiet_since() {
            let time = format::year_month(day);
            return match (self.today - day).num_days() {
                400.. => trf!(
                    "{time}을 끝으로 배당이 멈췄습니다.",
                    "Dividends stopped after {time}."
                ),
                _ => trf!(
                    "{time} 뒤로 배당이 나오지 않았습니다.",
                    "No dividend has come since {time}."
                ),
            };
        }
        if let Some(year) = self.ended_in() {
            return trf!(
                "{year} 사업연도를 끝으로 배당이 멈췄습니다.",
                "Dividends stopped after FY{year}."
            );
        }
        let now = self.of_earnings();
        let Some(so_far) = self.so_far() else {
            let young = tr!(
                "배당 기록이 짧아 늘고 있는지는 아직 알 수 없습니다.",
                "The dividend history is too short to tell whether it is growing."
            );
            return match now {
                Some(now) => format!("{young} {now}"),
                None => young.into(),
            };
        };
        let less = self.is_less_lately();
        let is_told = matches!(self.way(), Some(Way::Less(..)));
        let now = match is_english() && !matches!(self.way(), Some(Way::Begun(..))) {
            true => self.of_earnings_in_english(false),
            false => now,
        };
        match (less.filter(|_| !is_told), now) {
            (None, Some(now)) if now.starts_with("It ") => format!("{so_far}. {now}"),
            (Some(less), _) => {
                let less = rounded(less);
                trf!(
                    "{so_far}지만, 가장 최근 배당은 1년 전보다 {less} 적습니다.",
                    "{so_far}, but the latest dividend is {less} lower than a year earlier."
                )
            }
            (None, Some(now)) => trf!("{so_far}고 {now}", "{so_far}, {now}"),
            (None, None) => trf!("{so_far}습니다.", "{so_far}."),
        }
    }

    /// When something comes next.
    pub fn next(&self) -> Option<String> {
        let what = match self.is_korean() {
            true => tr!("배당 기준일", "record date"),
            false => tr!("배당락일", "ex-date"),
        };
        payouts::next(self.payouts?, self.today, what)
    }

    /// Who gets a payment.
    pub fn who(&self) -> &'static str {
        match self.is_korean() {
            true => tr!(
                "기준일의 2거래일 전까지 산 주주가 받습니다.",
                "Paid to those who bought at least 2 trading days before the record date."
            ),
            false => tr!(
                "배당락일 전날까지 산 주주가 받습니다.",
                "Paid to those who bought before the ex-date."
            ),
        }
    }

    /// The last year that had less than the one before it, and how far back nobody knows of one.
    pub fn last_cut(&self) -> Option<String> {
        let record = &self.history.record;
        if let Some((year, by)) = record.cut {
            return Some(match by <= -Decimal::ONE {
                true => trf!("{year}년에 중단", "Stopped in {year}"),
                false => trf!("{year}년 {}", "{year}, {}", format::growth(by)),
            });
        }
        let first = self
            .history
            .years
            .iter()
            .find(|year| !year.total.is_zero())?;
        (record.steps > 0).then(|| trf!("{}년 이후 없음", "None since {}", first.year))
    }
}

fn begun_in_english(year: i32, is_again: bool) -> String {
    let verb = if is_again { "resumed" } else { "began" };
    format!("Dividends {verb} in {year}")
}

/// How much of a hundred, as people say it: `30%`, `5.2%`.
fn rounded(rate: Decimal) -> String {
    const TENTH: Decimal = Decimal::from_parts(1, 0, 0, false, 1);
    let rate = rate.abs();
    match rate < TENTH {
        true => format::percent(rate),
        false => whole_percent(rate),
    }
}

/// What a dividend was measured against what there was to pay it from.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Share(Decimal),
    /// There was nothing to pay it from.
    Nothing,
    Unknown,
}

/// How much of the net income and of the free cash flow was paid out in a year.
#[derive(Clone, Debug, PartialEq)]
pub struct Afford {
    pub time: String,
    pub of_income: Part,
    pub of_cash: Part,
}

/// The same for the last four quarters and for each business year, newest first.
pub fn afforded(f: &Fundamentals) -> Vec<Afford> {
    let of = |figures: &Figures, time: String| {
        let part = |sum: Option<Decimal>| match (figures.dividends, sum) {
            (Some(paid), Some(sum)) if sum > Decimal::ZERO => {
                paid.checked_div(sum).map_or(Part::Unknown, Part::Share)
            }
            (Some(paid), Some(_)) if !paid.is_zero() => Part::Nothing,
            _ => Part::Unknown,
        };
        Afford {
            time,
            of_income: part(figures.net_income),
            of_cash: part(figures.free_cash_flow),
        }
    };
    let latest = &f.latest;
    let is_over = f
        .years
        .last()
        .is_some_and(|last| (last.revenue, last.net_income) == (latest.revenue, latest.net_income));
    let now = (!is_over).then(|| {
        let time = findings::end_of(latest).map_or(
            tr!("최근 4분기", "Last 4 quarters").into(),
            |(year, _)| year.to_string(),
        );
        of(latest, time)
    });
    let years = f.years.iter().rev().filter_map(|figures| {
        let (year, _) = findings::end_of(figures)?;
        Some(of(figures, year.to_string()))
    });
    let all = now.into_iter().chain(years);
    let is_known = |row: &Afford| {
        let parts = [&row.of_income, &row.of_cash];
        parts.into_iter().any(|part| *part != Part::Unknown)
    };
    all.filter(is_known).collect()
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::{Language, sample, speak_here};

    use super::*;
    use crate::app::payouts::tests::{day, quarterly};

    /// Right after New Year, when the last year is over and nothing has come in this one.
    const TODAY: &str = "2027-01-02";
    const CONVERTED: &str = "TWD로 공시한 금액을 지금 환율로 바꾼 값입니다.";

    /// A company that pays so much of what it earns. All in billions.
    fn company(paid: i64, earned: i64) -> Fundamentals {
        let mut f = sample::fundamentals(&Symbol::new("KO")).unwrap();
        f.years.clear();
        f.notes.clear();
        let billions = |sum: i64| Some(Decimal::from(sum * 1_000_000_000));
        f.latest.dividends = billions(paid);
        f.latest.net_income = billions(earned);
        f
    }

    /// The same with what a share got in each business year.
    fn reporting(symbol: &str, from: i32, each: &[Decimal]) -> Fundamentals {
        let mut f = company(0, 100);
        f.symbol = Symbol::new(symbol);
        let years = (from..).zip(each).map(|(year, each)| Figures {
            period: format!("{year}.12"),
            dividend_per_share: Some(*each),
            ..Figures::default()
        });
        f.years = years.collect();
        f
    }

    fn of<R>(
        payouts: Option<&Payouts>,
        f: Option<&Fundamentals>,
        today: &str,
        say: impl FnOnce(&Known) -> R,
    ) -> R {
        let symbol = payouts.map(|p| &p.symbol).or(f.map(|f| &f.symbol)).unwrap();
        let today = day(today);
        let history = History::of(symbol, payouts, f, today).unwrap();
        say(&Known {
            symbol,
            history: &history,
            payouts,
            f,
            today,
        })
    }

    /// What is said of a company that has paid so much each quarter, up to the last year.
    fn said(each: &[Decimal]) -> String {
        let from = 2027 - each.len() as i32;
        let payouts = quarterly("KO", from, each);
        of(Some(&payouts), None, TODAY, |known| known.headline())
    }

    #[test]
    fn a_run_is_told_as_far_as_it_is_known() {
        let rising = [dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.4)];
        // Nobody knows what was before that.
        assert_eq!(said(&rising), "4년 이상 해마다 늘렸습니다.");
        assert_eq!(
            said(&[&[dec!(1)], &rising[..]].concat()),
            "4년 연속 늘렸습니다."
        );
        let steps = [dec!(1), dec!(1.1), dec!(1.1), dec!(1.2), dec!(1.2)];
        assert_eq!(said(&steps), "4년 이상 줄이지 않았습니다.");
        let fallen = [&[dec!(1.3)], &steps[..]].concat();
        assert_eq!(said(&fallen), "4년 동안 줄이지 않았습니다.");
        assert_eq!(said(&[dec!(1); 5]), "4년 이상 같은 금액을 유지했습니다.");
        let level = [dec!(1.2), dec!(1), dec!(1), dec!(1)];
        assert_eq!(said(&level), "2년 동안 같은 금액을 유지했습니다.");
    }

    /// Who has begun before everybody's eyes can't have a longer one.
    #[test]
    fn a_run_from_the_first_payment_on_is_no_longer_than_that() {
        let mut payouts = quarterly("META", 2023, &[dec!(1), dec!(1.1), dec!(1.2), dec!(1.3)]);
        payouts.since = day("1997-01-02");
        let said = of(Some(&payouts), None, TODAY, |known| known.headline());
        assert_eq!(said, "3년 연속 늘렸습니다.");
    }

    #[test]
    fn a_single_step_is_told_with_its_year() {
        assert_eq!(said(&[dec!(1), dec!(1.25)]), "2026년에 25% 늘렸습니다.");
        assert_eq!(said(&[dec!(1), dec!(1.052)]), "2026년에 5.2% 늘렸습니다.");
        assert_eq!(
            said(&[dec!(1), dec!(1)]),
            "2026년에 전해와 같은 금액을 줬습니다."
        );
        let cut = [dec!(1), dec!(1.2), dec!(0.6)];
        assert_eq!(said(&cut), "2026년에 50% 줄였습니다.");
        let again = [dec!(1.2), dec!(1.2), dec!(0.6), dec!(0.9)];
        assert_eq!(said(&again), "2025년에 줄였다가 2026년에 다시 늘렸습니다.");
    }

    #[test]
    fn a_beginning_is_no_rise() {
        let mut payouts = quarterly("META", 2026, &[dec!(1)]);
        payouts.since = day("1997-01-02");
        let said = |payouts: &Payouts| of(Some(payouts), None, TODAY, |known| known.headline());
        assert_eq!(said(&payouts), "2026년에 배당을 시작했습니다.");
        let before = quarterly("META", 2015, &[dec!(1); 3]).paid;
        payouts.paid.splice(0..0, before);
        assert_eq!(said(&payouts), "2026년에 배당을 다시 시작했습니다.");
        // Too little is known to tell anything.
        payouts.paid.drain(..12);
        payouts.since = day("2025-12-20");
        let young = "배당 기록이 짧아 늘고 있는지는 아직 알 수 없습니다.";
        assert_eq!(said(&payouts), young);
    }

    #[test]
    fn who_pays_no_more_is_told_first() {
        let payouts = quarterly(
            "INTC",
            2020,
            &[dec!(0.3), dec!(0.34), dec!(0.36), dec!(0.12)],
        );
        let f = company(0, 100);
        let at = |today: &str| {
            of(Some(&payouts), Some(&f), today, |known| {
                assert!(known.has_stopped() && known.next().is_none());
                known.headline()
            })
        };
        assert_eq!(
            at("2024-07-01"),
            "2023년 12월 뒤로 배당이 나오지 않았습니다."
        );
        assert_eq!(at(TODAY), "2023년 12월을 끝으로 배당이 멈췄습니다.");
        // That is no year with less.
        let cut = of(Some(&payouts), None, TODAY, |known| known.last_cut());
        assert_eq!(cut.unwrap(), "2024년에 중단");
    }

    #[test]
    fn who_has_never_paid_has_one_line() {
        let mut payouts = quarterly("AMZN", 2020, &[]);
        payouts.since = day("1997-05-15");
        let said = of(Some(&payouts), None, TODAY, |known| known.headline());
        assert_eq!(said, "1997년 이후 배당한 기록이 없습니다.");
        let f = reporting("AMZN", 2021, &[dec!(0); 5]);
        let said = of(None, Some(&f), TODAY, |known| known.headline());
        assert_eq!(said, "최근 5개 사업연도 동안 배당이 없었습니다.");
    }

    #[test]
    fn reports_tell_the_same_by_business_years() {
        let f = reporting(
            "000660",
            2021,
            &[dec!(1000), dec!(1100), dec!(1200), dec!(1300)],
        );
        // The report of the last year comes in spring.
        let said = of(None, Some(&f), TODAY, |known| known.headline());
        assert_eq!(said, "2024년까지 3년 이상 해마다 늘렸습니다.");
        let f = reporting("000660", 2021, &[dec!(1000), dec!(1100), dec!(0), dec!(0)]);
        let said = of(None, Some(&f), TODAY, |known| {
            assert!(known.has_stopped());
            known.headline()
        });
        assert_eq!(said, "2022 사업연도를 끝으로 배당이 멈췄습니다.");
    }

    /// What moves with the rate of a currency is nobody's decision.
    #[test]
    fn dollars_of_a_foreign_company_only_become_more_or_less() {
        let mut f = company(50, 100);
        f.notes = vec![CONVERTED.into()];
        let said = |each: &[Decimal]| {
            let payouts = quarterly("TSM", 2027 - each.len() as i32, each);
            of(Some(&payouts), Some(&f), TODAY, |known| {
                assert!(known.is_converted());
                known.headline()
            })
        };
        let rising = [dec!(1), dec!(1.1), dec!(1.2)];
        assert_eq!(
            said(&rising),
            "달러로 받은 배당이 2년 이상 해마다 늘었고 순이익의 50%를 줍니다."
        );
        let falling = [dec!(1), dec!(1.2), dec!(0.9)];
        assert_eq!(
            said(&falling),
            "달러로 받은 배당이 2026년에 25% 줄었고 순이익의 50%를 줍니다."
        );
        for each in [
            &[dec!(1), dec!(1)][..],
            &[dec!(1), dec!(1), dec!(1)],
            &[dec!(1), dec!(1.1), dec!(1.1)],
            &[dec!(1.2), dec!(1), dec!(1.1)],
            &[dec!(1), dec!(1.1)],
        ] {
            let words = said(each);
            let own = ["늘렸", "줄였", "유지했", "않았고 회사"];
            assert!(own.iter().all(|own| !words.contains(own)), "{words}");
        }
    }

    /// A year hides what its last payment says.
    #[test]
    fn a_last_payment_with_less_is_told_as_well() {
        let each = [dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.6)];
        let mut payouts = quarterly("WBA", 2022, &each);
        payouts.paid.last_mut().unwrap().amount = dec!(0.65);
        let f = company(50, 100);
        let said = of(Some(&payouts), Some(&f), TODAY, |known| known.headline());
        assert_eq!(
            said,
            "4년 이상 해마다 늘렸지만, 가장 최근 배당은 1년 전보다 50% 적습니다."
        );
        // Where the year itself had less it would say the same twice.
        for payment in &mut payouts.paid[16..] {
            payment.amount = dec!(0.65);
        }
        let said = of(Some(&payouts), Some(&f), TODAY, |known| known.headline());
        assert_eq!(said, "2026년에 50% 줄였고 순이익의 50%를 줍니다.");
    }

    #[test]
    fn it_is_measured_against_what_was_earned() {
        let payouts = quarterly("KO", 2025, &[dec!(1), dec!(1.25)]);
        for ([paid, earned], end) in [
            ([68, 100], "순이익의 68%를 줍니다."),
            ([100, 100], "순이익의 100%를 줍니다."),
            ([150, 100], "순이익보다 많은 150%를 줍니다."),
            ([5_000, 100], "순이익보다 훨씬 많이 줍니다."),
            ([68, -100], "적자인데도 배당을 줍니다."),
        ] {
            let f = company(paid, earned);
            let said = of(Some(&payouts), Some(&f), TODAY, |known| known.headline());
            assert_eq!(said, format!("2026년에 25% 늘렸고 {end}"));
        }
        // Neither nothing nor what nobody knows is a share.
        let mut f = company(0, 100);
        for dividends in [f.latest.dividends, None] {
            f.latest.dividends = dividends;
            let said = of(Some(&payouts), Some(&f), TODAY, |known| known.headline());
            assert_eq!(said, "2026년에 25% 늘렸습니다.");
        }
    }

    #[test]
    fn everything_can_be_told_in_english() {
        speak_here(Language::English);
        let rising = [dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.4)];
        for (each, wanted) in [
            (&rising[..], "Raised every year for 4+ years."),
            (
                &[dec!(1), dec!(1), dec!(1.1), dec!(1.2)],
                "Raised 2 years in a row.",
            ),
            (
                &[dec!(1), dec!(1.1), dec!(1.1), dec!(1.2), dec!(1.2)],
                "Not cut for 4+ years.",
            ),
            (&[dec!(1); 5], "Kept at the same amount for 4+ years."),
            (
                &[dec!(1.2), dec!(1), dec!(1), dec!(1)],
                "Kept at the same amount for 2 years.",
            ),
            (&[dec!(1), dec!(1.25)], "Raised 25% in 2026."),
            (
                &[dec!(1), dec!(1)],
                "Kept at the same amount in 2026 as the year before.",
            ),
            (&[dec!(1), dec!(1.2), dec!(0.6)], "Cut 50% in 2026."),
            (
                &[dec!(1.2), dec!(1.2), dec!(0.6), dec!(0.9)],
                "Cut in 2025 and raised again in 2026.",
            ),
        ] {
            assert_eq!(said(each), wanted);
        }
        let payouts = quarterly("KO", 2022, &rising);
        for ([paid, earned], end) in [
            ([28, 100], "paying out 28% of net income."),
            ([1, 1000], "paying out less than 1% of net income."),
            (
                [150, 100],
                "paying out more than it earns: 150% of net income.",
            ),
            ([5_000, 100], "paying out far more than its net income."),
            ([68, -100], "paying dividends despite a loss."),
        ] {
            let f = company(paid, earned);
            let said = of(Some(&payouts), Some(&f), TODAY, |known| known.headline());
            assert_eq!(said, format!("Raised every year for 4+ years, {end}"));
        }
        // A last payment with less, a beginning, an end, and nothing at all.
        let f = company(50, 100);
        let each = [dec!(1), dec!(1.1), dec!(1.2), dec!(1.3), dec!(1.6)];
        let mut less = quarterly("WBA", 2022, &each);
        less.paid.last_mut().unwrap().amount = dec!(0.65);
        let words = of(Some(&less), Some(&f), TODAY, |known| known.headline());
        let wanted = "Raised every year for 4+ years, \
                      but the latest dividend is 50% lower than a year earlier.";
        assert_eq!(words, wanted);
        let mut begun = quarterly("META", 2026, &[dec!(1)]);
        begun.since = day("1997-01-02");
        let words = of(Some(&begun), Some(&f), TODAY, |known| known.headline());
        assert_eq!(
            words,
            "Dividends began in 2026. It pays out 50% of net income."
        );
        let ended = quarterly(
            "INTC",
            2020,
            &[dec!(0.3), dec!(0.34), dec!(0.36), dec!(0.12)],
        );
        let words = |today| of(Some(&ended), None, today, |known| known.headline());
        assert_eq!(words("2024-07-01"), "No dividend has come since Dec 2023.");
        assert_eq!(words(TODAY), "Dividends stopped after Dec 2023.");
        let cut = of(Some(&ended), None, TODAY, |known| known.last_cut());
        assert_eq!(cut.unwrap(), "Stopped in 2024");
        for (count, wanted) in [
            (5, "No dividends in the last 5 fiscal years."),
            (1, "No dividends in the last fiscal year."),
        ] {
            let f = reporting("AMZN", 2026 - count, &vec![dec!(0); count as usize]);
            assert_eq!(of(None, Some(&f), TODAY, |known| known.headline()), wanted);
        }
        let f = reporting(
            "000660",
            2021,
            &[dec!(1000), dec!(1100), dec!(1200), dec!(1300)],
        );
        let words = of(None, Some(&f), TODAY, |known| known.headline());
        assert_eq!(words, "Raised every year for 3+ years through 2024.");
        // What moves with the rate of a currency is nobody's decision.
        let mut f = company(50, 100);
        f.notes = vec![
            "Amounts reported in TWD are converted at the current rate (1 TWD = $0.031).".into(),
        ];
        let words = of(Some(&payouts), Some(&f), TODAY, |known| known.headline());
        let wanted = "In dollars, the dividend rose every year for 4+ years, \
                      paying out 50% of net income.";
        assert_eq!(words, wanted);
    }

    #[test]
    fn the_last_cut_is_told_with_its_year() {
        let cut = |each: &[Decimal]| {
            let payouts = quarterly("KO", 2027 - each.len() as i32, each);
            of(Some(&payouts), None, TODAY, |known| known.last_cut())
        };
        let once = [dec!(1.2), dec!(0.9), dec!(1), dec!(1.1)];
        assert_eq!(cut(&once).unwrap(), "2024년 −25.0%");
        assert_eq!(cut(&once[1..]).unwrap(), "2024년 이후 없음");
        // One year alone can't tell.
        assert_eq!(cut(&once[..1]), None);
    }

    #[test]
    fn every_year_has_its_share_of_what_was_earned() {
        let mut f = reporting("KO", 2024, &[dec!(1), dec!(1)]);
        let year = |f: &mut Figures, [paid, earned, cash]: [Option<i64>; 3]| {
            f.dividends = paid.map(Decimal::from);
            f.net_income = earned.map(Decimal::from);
            f.free_cash_flow = cash.map(Decimal::from);
        };
        year(&mut f.years[0], [Some(30), Some(-5), Some(60)]);
        year(&mut f.years[1], [Some(40), Some(50), Some(-10)]);
        year(&mut f.latest, [Some(0), Some(50), None]);
        f.latest.period = "최근 4분기".into();
        let row = |time: &str, of_income: Part, of_cash: Part| Afford {
            time: time.into(),
            of_income,
            of_cash,
        };
        let rows = [
            row("최근 4분기", Part::Share(dec!(0)), Part::Unknown),
            row("2025", Part::Share(dec!(0.8)), Part::Nothing),
            row("2024", Part::Nothing, Part::Share(dec!(0.5))),
        ];
        assert_eq!(afforded(&f), rows);
        // Right after a business year has ended both are the same, and without anything there
        // is no line.
        f.latest = Figures {
            period: "최근 4분기".into(),
            ..f.years[1].clone()
        };
        year(&mut f.years[0], [None, Some(50), Some(60)]);
        let years: Vec<String> = afforded(&f).into_iter().map(|row| row.time).collect();
        assert_eq!(years, ["2025"]);
    }
}
