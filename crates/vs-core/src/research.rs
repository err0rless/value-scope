//! News, filings and the figures of a company.

use chrono::{Duration, NaiveDate};
use rust_decimal::Decimal;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use serde::{Deserialize, Serialize};

use crate::{Candle, Currency, Origin, Symbol, Time};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Topic {
    /// Interest rates, prices, currencies, policy: what moves everything.
    Economy,
    Holding,
    Watched,
    /// About a stock that [`Notable`] lists.
    Notable,
}

/// How much an article is about. Each one is about exactly one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Scope {
    /// All stocks: rates, prices, currencies, trade, the day of an exchange.
    Market,
    /// A field of business.
    Sector,
    /// One company or a few.
    Company,
}

/// What news about the whole market are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Theme {
    America,
    Korea,
    Rates,
    Growth,
    Currency,
    Trade,
    Materials,
}

impl Theme {
    /// In the order of the screen.
    pub const ALL: [Self; 7] = [
        Self::America,
        Self::Korea,
        Self::Rates,
        Self::Growth,
        Self::Currency,
        Self::Trade,
        Self::Materials,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::America => "미국 증시",
            Self::Korea => "국내 증시",
            Self::Rates => "금리",
            Self::Growth => "물가·경기",
            Self::Currency => "환율",
            Self::Trade => "무역",
            Self::Materials => "원자재",
        }
    }
}

/// A field of business.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Sector {
    Chips,
    Software,
    Cars,
    Batteries,
    Energy,
    Health,
    Finance,
    Defense,
    Crypto,
    Consumer,
    Property,
}

impl Sector {
    /// In the order of the screen.
    pub const ALL: [Self; 11] = [
        Self::Chips,
        Self::Software,
        Self::Cars,
        Self::Batteries,
        Self::Energy,
        Self::Health,
        Self::Finance,
        Self::Defense,
        Self::Crypto,
        Self::Consumer,
        Self::Property,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Chips => "반도체",
            Self::Software => "AI·소프트웨어",
            Self::Cars => "자동차",
            Self::Batteries => "2차전지",
            Self::Energy => "에너지",
            Self::Health => "제약·바이오",
            Self::Finance => "금융",
            Self::Defense => "방산·조선",
            Self::Crypto => "가상자산",
            Self::Consumer => "소비·유통",
            Self::Property => "건설·부동산",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct News {
    /// The address. Two articles with the same one are the same article.
    pub id: String,
    pub title: String,
    pub publisher: String,
    pub url: String,
    pub summary: Option<String>,
    pub at: Option<Time>,
    pub topics: Vec<Topic>,
    pub scope: Scope,
    /// The most important one, for [`Scope::Market`] alone. Not every article has one.
    pub theme: Option<Theme>,
    /// The fields that the title names, whatever the scope is. At least one with
    /// [`Scope::Sector`].
    pub sectors: Vec<Sector>,
    pub symbols: Vec<Symbol>,
    /// 0 to 100, by fixed rules (words, number of publishers, age).
    pub importance: u8,
    /// Why it counts as important, such as `기준금리` or `3개 매체 보도`.
    pub reasons: Vec<String>,
    pub origin: Origin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FilingKind {
    /// Annual and quarterly reports.
    Periodic,
    /// Earnings announced before the report.
    Earnings,
    /// Large contracts, mergers, lawsuits.
    Material,
    /// New shares, convertible bonds, splits, buybacks.
    Capital,
    Dividend,
    /// Large holders and insiders.
    Ownership,
    /// Announcements of the exchange or the broker: suspension, warning, overheating.
    Notice,
    Other,
}

/// A filing of the company, or an announcement about its stock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filing {
    pub id: String,
    pub symbol: Symbol,
    pub title: String,
    pub kind: FilingKind,
    pub date: NaiveDate,
    /// `DART`, `SEC` or `토스증권`.
    pub source: String,
    pub submitter: Option<String>,
    /// The form of the SEC, such as `10-Q`.
    pub form: Option<String>,
    pub url: Option<String>,
    /// Worth a look first: dilution, suspension, a correction of figures.
    pub is_critical: bool,
    pub origin: Origin,
}

/// Figures of one business year or of the last four quarters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Figures {
    /// `2025`, `2026.09` or `최근 4분기`.
    pub period: String,
    pub revenue: Option<Decimal>,
    pub operating_income: Option<Decimal>,
    pub net_income: Option<Decimal>,
    pub depreciation: Option<Decimal>,
    /// Operating income and depreciation. `None` if either is unknown, never a guess.
    pub ebitda: Option<Decimal>,
    pub operating_cash_flow: Option<Decimal>,
    pub capital_expenditure: Option<Decimal>,
    pub free_cash_flow: Option<Decimal>,
    pub gross_profit: Option<Decimal>,
    /// Research and development.
    pub research: Option<Decimal>,
    /// Paid for what is borrowed.
    pub interest: Option<Decimal>,
    pub taxes: Option<Decimal>,
    /// Paid to the owners. Zero only if that is known.
    pub dividends: Option<Decimal>,
    /// Own shares that were bought.
    pub buybacks: Option<Decimal>,
    /// On the last day.
    pub equity: Option<Decimal>,
    #[serde(default)]
    pub balance: Balance,
    /// All shares as after the splits since then, with those that options may add.
    pub shares: Option<Decimal>,
}

/// What a company owns and owes on the last day of a period, next to its equity.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Balance {
    pub assets: Option<Decimal>,
    pub liabilities: Option<Decimal>,
    pub current_assets: Option<Decimal>,
    pub current_liabilities: Option<Decimal>,
    pub debt: Option<Decimal>,
    /// With what can be turned into cash within a year.
    pub cash: Option<Decimal>,
}

/// What a price was measured against at some time: the four quarters up to the last one
/// that was over, or the last business year.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Basis {
    pub end: NaiveDate,
    pub revenue: Option<Decimal>,
    pub net_income: Option<Decimal>,
    pub equity: Option<Decimal>,
    /// As after the splits since then.
    pub shares: Option<Decimal>,
    /// What is borrowed, without the cash. Less than zero if there is more of that.
    #[serde(default)]
    pub net_debt: Option<Decimal>,
    #[serde(default)]
    pub ebitda: Option<Decimal>,
    /// Paid to the owners.
    #[serde(default)]
    pub dividends: Option<Decimal>,
}

/// How high the market valued the company on a day.
#[derive(Clone, Debug, PartialEq)]
pub struct Multiples {
    pub date: NaiveDate,
    /// `None` for a loss as well.
    pub per: Option<Decimal>,
    pub pbr: Option<Decimal>,
    pub ev_ebitda: Option<Decimal>,
    /// A ratio. `None` if nothing was paid.
    pub dividend_yield: Option<Decimal>,
}

/// Where a value is among those of the past.
#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    pub low: Decimal,
    pub middle: Decimal,
    pub high: Decimal,
    /// The share of days that were lower, from 0 to 1.
    pub rank: Decimal,
    /// From the first to the last day that has a value.
    pub from: NaiveDate,
    pub to: NaiveDate,
}

/// What a company earns, owns and costs. A missing number stays `None` and
/// [`Self::notes`] says why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fundamentals {
    pub symbol: Symbol,
    pub currency: Currency,
    /// The price all ratios use.
    pub price: Decimal,
    pub market_cap: Option<Decimal>,
    /// What the ratios with earnings are based on.
    pub latest: Figures,
    /// Business years, oldest first.
    pub years: Vec<Figures>,
    pub quarters: Vec<Figures>,
    /// What earlier prices were measured against, oldest first. Goes back further than
    /// [`Self::quarters`].
    pub history: Vec<Basis>,

    pub equity: Option<Decimal>,
    pub assets: Option<Decimal>,
    pub liabilities: Option<Decimal>,
    pub current_assets: Option<Decimal>,
    pub current_liabilities: Option<Decimal>,
    pub debt: Option<Decimal>,
    /// With what can be turned into cash within a year, such as short-term deposits.
    pub cash: Option<Decimal>,

    pub eps: Option<Decimal>,
    pub bps: Option<Decimal>,
    /// `None` for a loss as well. [`Self::is_loss`] tells the two apart.
    pub per: Option<Decimal>,
    pub pbr: Option<Decimal>,
    pub psr: Option<Decimal>,
    pub enterprise_value: Option<Decimal>,
    pub ev_ebitda: Option<Decimal>,
    pub peg: Option<Decimal>,
    /// Ratios: 0.12 is 12 %.
    pub roe: Option<Decimal>,
    pub roa: Option<Decimal>,
    pub operating_margin: Option<Decimal>,
    pub net_margin: Option<Decimal>,
    pub debt_ratio: Option<Decimal>,
    pub current_ratio: Option<Decimal>,
    pub dividend_yield: Option<Decimal>,
    pub revenue_growth: Option<Decimal>,

    /// `OpenDART 연결재무제표` or `SEC EDGAR`.
    pub source: String,
    /// The last day the figures cover.
    pub as_of: Option<NaiveDate>,
    pub notes: Vec<String>,
    pub origin: Origin,
}

/// What a fund has paid for each share on a day.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Payout {
    /// Who buys on this day doesn't get it any more.
    pub day: NaiveDate,
    /// As after the splits since then.
    pub amount: Decimal,
}

/// A fund files no figures like a company, but what it pays is known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fund {
    pub symbol: Symbol,
    /// The first day that is known. What was paid before isn't.
    pub since: NaiveDate,
    /// Oldest first.
    pub paid: Vec<Payout>,
    pub source: String,
    pub origin: Origin,
}

impl Fund {
    /// What it paid within the year up to a day. `None` if less than a year is known. The days
    /// of payment move from year to year, so no payment counts together with the same one of
    /// the year before, and none is missing because it comes some days later.
    pub fn year(&self, day: NaiveDate) -> Option<&[Payout]> {
        const LATE: i64 = 20;
        const SAME: i64 = 360;
        if self.since + Duration::days(365) > day {
            return None;
        }
        let end = self.paid.partition_point(|p| p.day <= day);
        let known = &self.paid[..end];
        let start = known.partition_point(|p| p.day <= day - Duration::days(365 + LATE));
        let year = &known[start..];
        let Some(last) = year.last() else {
            return Some(year);
        };
        let again = year.partition_point(|p| (last.day - p.day).num_days() >= SAME);
        Some(&year[again..])
    }

    /// What was paid in the year up to a day, as a share of a price. Zero if that is nothing.
    pub fn yield_at(&self, day: NaiveDate, price: Decimal) -> Option<Decimal> {
        let paid = self.year(day)?.iter().map(|p| p.amount).sum();
        share(Some(paid), above_zero(Some(price))).map(|v| v.round_dp(4))
    }
}

/// A report is out about so many days after the last one that it covers.
const KNOWN_AFTER: Duration = Duration::days(45);
/// After that a report says nothing about a price any more.
const OLD_AFTER: Duration = Duration::days(500);

fn share(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    Some(a?.checked_div(b?)?.round_dp(6))
}

fn above_zero(v: Option<Decimal>) -> Option<Decimal> {
    v.filter(|v| *v > Decimal::ZERO)
}

fn growth(from: Option<Decimal>, to: Option<Decimal>) -> Option<Decimal> {
    let from = above_zero(from)?;
    share(to?.checked_sub(from), Some(from))
}

/// One amount of a period.
pub type Part = fn(&Figures) -> Option<Decimal>;

impl Figures {
    /// The share of the revenue. 0.12 is 12 %.
    pub fn margin(&self, part: Part) -> Option<Decimal> {
        share(part(self), above_zero(self.revenue))
    }

    /// What was earned with the equity. Of a whole year, as quarters are shorter.
    pub fn roe(&self) -> Option<Decimal> {
        share(self.net_income, above_zero(self.equity))
    }

    pub fn eps(&self) -> Option<Decimal> {
        share(self.net_income, above_zero(self.shares)).map(|v| v.round_dp(2))
    }
}

impl Fundamentals {
    pub fn is_loss(&self) -> bool {
        self.latest.net_income.is_some_and(|v| v.is_sign_negative())
    }

    /// What is left of the earnings in cash, against the price of the whole company.
    pub fn cash_yield(&self) -> Option<Decimal> {
        share(self.latest.free_cash_flow, above_zero(self.market_cap))
    }

    /// What the business earns after taxes with the money of owners and lenders.
    pub fn roic(&self) -> Option<Decimal> {
        let earned = self
            .latest
            .operating_income?
            .checked_sub(self.latest.taxes?);
        let invested = self
            .equity?
            .checked_add(self.debt?)?
            .checked_sub(self.cash?);
        share(earned, above_zero(invested))
    }

    /// Below zero if there is more cash than debt.
    pub fn net_debt(&self) -> Option<Decimal> {
        self.debt?.checked_sub(self.cash?)
    }

    /// How many years of EBITDA the debt takes that the cash doesn't cover.
    pub fn net_debt_to_ebitda(&self) -> Option<Decimal> {
        share(self.net_debt(), above_zero(self.latest.ebitda)).map(|v| v.round_dp(2))
    }

    /// How many times the business earns the interest.
    pub fn interest_cover(&self) -> Option<Decimal> {
        let interest = above_zero(self.latest.interest);
        share(self.latest.operating_income, interest).map(|v| v.round_dp(1))
    }

    /// The share of the earnings that is paid out.
    pub fn payout(&self) -> Option<Decimal> {
        share(self.latest.dividends, above_zero(self.latest.net_income))
    }

    pub fn buyback_yield(&self) -> Option<Decimal> {
        share(self.latest.buybacks, above_zero(self.market_cap))
    }

    /// Dividends and own shares that were bought, against the market cap.
    pub fn shareholder_yield(&self) -> Option<Decimal> {
        let paid = self.latest.dividends?.checked_add(self.latest.buybacks?);
        share(paid, above_zero(self.market_cap))
    }

    /// How the number of shares has changed within a year. Owners of a growing one have a
    /// smaller part.
    pub fn share_change(&self) -> Option<Decimal> {
        let last = self.history.last()?;
        let year = |b: &&Basis| ((last.end - b.end).num_days() - 365).abs() <= 20;
        growth(self.history.iter().find(year)?.shares, last.shares)
    }

    /// The last quarter against the same one of the year before.
    pub fn quarter_growth(&self, part: Part) -> Option<Decimal> {
        let [.., before, _, _, _, last] = self.quarters.as_slice() else {
            return None;
        };
        // `2026.09` and `2025.09`. Weeks may shift the end by a month.
        let months = |f: &Figures| {
            let (year, month) = f.period.split_once('.')?;
            Some(year.parse::<i32>().ok()? * 12 + month.parse::<i32>().ok()?)
        };
        let apart = months(last)? - months(before)?;
        (11..=13).contains(&apart).then_some(())?;
        growth(part(before), part(last))
    }

    /// The growth a year over all business years that are known, and how many steps that is.
    pub fn yearly_growth(&self, part: Part) -> Option<(Decimal, usize)> {
        let steps = self.years.len().checked_sub(1).filter(|n| *n >= 2)?;
        let whole = share(part(self.years.last()?), above_zero(part(&self.years[0])))?;
        let whole = above_zero(Some(whole))?.to_f64()?;
        let rate = Decimal::from_f64(whole.powf(1.0 / steps as f64) - 1.0)?;
        Some((rate.round_dp(6), steps))
    }

    /// What the multiples and the yield were on earlier days, by what was known then. `days` are daily
    /// candles, oldest first, with prices as after the splits since then.
    pub fn multiples(&self, days: &[Candle]) -> Vec<Multiples> {
        let Some(now) = share(self.market_cap, above_zero(Some(self.price))) else {
            return Vec::new();
        };
        let last = self.history.last().and_then(|b| above_zero(b.shares));
        let mut next = 0;
        let value = |candle: &Candle| {
            let date = candle.at.date_naive();
            while self
                .history
                .get(next)
                .is_some_and(|b| b.end + KNOWN_AFTER <= date)
            {
                next += 1;
            }
            let basis = self.history.get(next.checked_sub(1)?)?;
            if basis.end + OLD_AFTER < date {
                return None;
            }
            // There were more or fewer shares then.
            let then = match (above_zero(basis.shares), last) {
                (Some(then), Some(last)) => now.checked_mul(then)?.checked_div(last)?,
                _ => now,
            };
            let cap = candle.close.checked_mul(then);
            let of = |part: Option<Decimal>| share(cap, above_zero(part)).map(|v| v.round_dp(2));
            Some(Multiples {
                date,
                per: of(basis.net_income),
                pbr: of(basis.equity),
                ev_ebitda: cap
                    .zip(basis.net_debt)
                    .and_then(|(cap, debt)| cap.checked_add(debt))
                    .and_then(|value| share(above_zero(Some(value)), above_zero(basis.ebitda)))
                    .map(|v| v.round_dp(2)),
                dividend_yield: share(above_zero(basis.dividends), cap).map(|v| v.round_dp(4)),
            })
        };
        days.iter().filter_map(value).collect()
    }
}

impl Past {
    /// Where `now` is among the values of earlier days. `None` if there are too few.
    pub fn of(
        days: &[Multiples],
        part: fn(&Multiples) -> Option<Decimal>,
        now: Decimal,
    ) -> Option<Self> {
        let known = days.iter().filter_map(|d| Some((d.date, part(d)?)));
        Self::among(&known.collect::<Vec<_>>(), now)
    }

    /// The same for the days that have a value, oldest first.
    pub fn among(known: &[(NaiveDate, Decimal)], now: Decimal) -> Option<Self> {
        const FEWEST: usize = 120;
        let mut values: Vec<Decimal> = known.iter().map(|(_, value)| *value).collect();
        if values.len() < FEWEST {
            return None;
        }
        values.sort();
        let lower = values.partition_point(|v| *v < now);
        Some(Self {
            low: values[0].min(now),
            middle: values[values.len() / 2],
            high: values[values.len() - 1].max(now),
            rank: share(Some(lower.into()), Some(values.len().into()))?,
            from: known.first()?.0,
            to: known.last()?.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;
    use crate::{Interval, sample};

    fn apple() -> (Fundamentals, Vec<Candle>) {
        let symbol = Symbol::new("AAPL");
        let f = sample::fundamentals(&symbol).unwrap();
        (f, sample::candles(&symbol, Interval::Day))
    }

    /// The days of the real ones move by some days a year.
    fn fund(days: &[&str]) -> Fund {
        let paid = days.iter().map(|day| Payout {
            day: day.parse().unwrap(),
            amount: dec!(0.25),
        });
        Fund {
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
    fn earlier_prices_are_measured_by_what_was_known_then() {
        let (mut f, mut days) = apple();
        days.truncate(3);
        f.price = dec!(10);
        f.market_cap = Some(dec!(1000));
        let first = days[1].at.date_naive() - KNOWN_AFTER;
        let basis = |end, net_income, shares| Basis {
            end,
            revenue: None,
            net_income: Some(net_income),
            equity: Some(dec!(500)),
            shares: Some(shares),
            net_debt: Some(dec!(-100)),
            ebitda: Some(dec!(200)),
            dividends: Some(dec!(10)),
        };
        // There was one report before, and then twice as much was earned with fewer shares.
        f.history = vec![
            basis(first - Duration::days(91), dec!(50), dec!(120)),
            basis(first, dec!(100), dec!(100)),
        ];
        for day in &mut days {
            day.close = dec!(5);
        }
        let all = f.multiples(&days);
        let per: Vec<_> = all.iter().map(|m| m.per.unwrap()).collect();
        assert_eq!(per, [dec!(12), dec!(5), dec!(5)]);
        assert_eq!(all[2].pbr, Some(dec!(1)));
        // 500 for the shares, of which 100 lie in the bank.
        assert_eq!(all[2].ev_ebitda, Some(dec!(2)));
        assert_eq!(all[2].dividend_yield, Some(dec!(0.02)));
        f.history[1].dividends = Some(Decimal::ZERO);
        f.history[1].net_debt = None;
        let last = &f.multiples(&days)[2];
        assert_eq!((last.ev_ebitda, last.dividend_yield), (None, None));
        f.history[1].net_income = Some(dec!(-1));
        assert_eq!(f.multiples(&days)[2].per, None);
    }

    #[test]
    fn the_last_value_of_the_past_is_the_one_of_today() {
        let (f, days) = apple();
        let all = f.multiples(&days);
        let last = all.last().unwrap();
        let off = (last.per.unwrap() / f.per.unwrap() - Decimal::ONE).abs();
        assert!(off < dec!(0.02), "{:?} {:?}", last.per, f.per);
        let past = Past::of(&all, |m| m.per, f.per.unwrap()).unwrap();
        assert!(past.low <= past.middle && past.middle <= past.high);
        assert!((past.to - past.from).num_days() > 1000);
        assert!(Past::of(&all[..50], |m| m.per, f.per.unwrap()).is_none());
    }

    #[test]
    fn growth_needs_the_same_quarter_of_the_year_before() {
        let (mut f, _) = apple();
        let last = f.quarters.len() - 1;
        f.quarters[last].revenue = Some(dec!(120));
        f.quarters[last - 4].revenue = Some(dec!(100));
        assert_eq!(f.quarter_growth(|f| f.revenue), Some(dec!(0.2)));
        f.quarters.remove(last - 2);
        assert_eq!(f.quarter_growth(|f| f.revenue), None);
    }

    #[test]
    fn growth_over_years_is_the_same_in_each_of_them() {
        let (mut f, _) = apple();
        f.years.truncate(3);
        f.years[0].revenue = Some(dec!(100));
        f.years[2].revenue = Some(dec!(121));
        assert_eq!(f.yearly_growth(|f| f.revenue), Some((dec!(0.1), 2)));
        f.years[2].revenue = Some(dec!(-1));
        assert_eq!(f.yearly_growth(|f| f.revenue), None);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReasonKind {
    Turnover,
    Gain,
    Loss,
    ForeignBuying,
    InstitutionBuying,
    Filing,
    News,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    pub kind: ReasonKind,
    /// A fact, such as `외국인 순매수 3위`. Never advice to buy or sell.
    pub text: String,
}

/// A stock where more happens than usual.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notable {
    pub symbol: Symbol,
    pub name: String,
    pub price: Option<Decimal>,
    pub change_rate: Option<Decimal>,
    pub reasons: Vec<Reason>,
    pub origin: Origin,
}
