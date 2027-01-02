//! Finds stocks that meet conditions, among all that can be bought.

use std::sync::Arc;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{Country, Origin, Symbol, tr};

/// A figure that stocks are compared by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Metric {
    /// In won for both countries, so that they can be compared.
    MarketCap,
    Per,
    Pbr,
    Psr,
    EvEbitda,
    DividendYield,
    CashYield,
    Roe,
    OperatingMargin,
    RevenueGrowth,
    IncomeGrowth,
    /// Of sales, for each of three years.
    LongGrowth,
    DebtRatio,
    CurrentRatio,
}

/// How a value is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Won,
    /// 12.3배
    Times,
    /// The value is a ratio: 0.12 is 12 %.
    Percent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricGroup {
    Size,
    Price,
    Profit,
    Growth,
    Safety,
}

impl MetricGroup {
    /// In the order of the screen.
    pub const ALL: [Self; 5] = [
        Self::Size,
        Self::Price,
        Self::Profit,
        Self::Growth,
        Self::Safety,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Size => tr!("규모", "Size"),
            Self::Price => tr!("가격", "Valuation"),
            Self::Profit => tr!("수익성", "Profitability"),
            Self::Growth => tr!("성장", "Growth"),
            Self::Safety => tr!("재무 안전", "Financial health"),
        }
    }
}

impl Metric {
    /// In the order of the screen.
    pub const ALL: [Self; 14] = [
        Self::MarketCap,
        Self::Per,
        Self::Pbr,
        Self::Psr,
        Self::EvEbitda,
        Self::DividendYield,
        Self::CashYield,
        Self::Roe,
        Self::OperatingMargin,
        Self::RevenueGrowth,
        Self::IncomeGrowth,
        Self::LongGrowth,
        Self::DebtRatio,
        Self::CurrentRatio,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::MarketCap => tr!("시가총액", "Market cap"),
            Self::Per => tr!("PER", "P/E"),
            Self::Pbr => tr!("PBR", "P/B"),
            Self::Psr => tr!("PSR", "P/S"),
            Self::EvEbitda => "EV/EBITDA",
            Self::DividendYield => tr!("배당수익률", "Dividend yield"),
            Self::CashYield => tr!("FCF 수익률", "FCF yield"),
            Self::Roe => "ROE",
            Self::OperatingMargin => tr!("영업이익률", "Operating margin"),
            Self::RevenueGrowth => tr!("매출 성장률", "Revenue growth"),
            Self::IncomeGrowth => tr!("순이익 성장률", "Net income growth"),
            Self::LongGrowth => tr!("3년 매출 성장률", "3Y revenue growth"),
            Self::DebtRatio => tr!("부채비율", "Liabilities/equity"),
            Self::CurrentRatio => tr!("유동비율", "Current ratio"),
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::MarketCap => tr!(
                "회사 전체의 값. 미국 종목은 지금 환율로 바꿉니다.",
                "What the whole company is worth. US stocks are converted at the current rate."
            ),
            Self::Per => tr!(
                "시가총액이 1년 순이익의 몇 배인지. 적자면 비워 둡니다.",
                "Market cap as a multiple of one year of net income. Blank after a loss."
            ),
            Self::Pbr => tr!(
                "시가총액이 자본의 몇 배인지.",
                "Market cap as a multiple of equity."
            ),
            Self::Psr => tr!(
                "시가총액이 1년 매출의 몇 배인지.",
                "Market cap as a multiple of one year of revenue."
            ),
            Self::EvEbitda => tr!(
                "빚까지 더한 회사 값이 1년 현금 벌이의 몇 배인지.",
                "Company value including debt as a multiple of one year of EBITDA."
            ),
            Self::DividendYield => tr!(
                "1년 배당을 시가총액으로 나눈 값.",
                "One year of dividends divided by market cap."
            ),
            Self::CashYield => tr!(
                "1년 잉여현금흐름을 시가총액으로 나눈 값.",
                "One year of free cash flow divided by market cap."
            ),
            Self::Roe => tr!(
                "자본으로 1년에 얼마를 벌었는지.",
                "What equity earned in one year."
            ),
            Self::OperatingMargin => tr!(
                "매출에서 영업이익으로 남은 비율.",
                "Share of revenue left as operating income."
            ),
            Self::RevenueGrowth => tr!(
                "최근 1년 매출이 그 전 1년보다 얼마나 늘었는지.",
                "Revenue of the last year against the year before."
            ),
            Self::IncomeGrowth => {
                tr!(
                    "최근 1년 순이익이 그 전 1년보다 얼마나 늘었는지. 전에 적자였으면 비워 둡니다.",
                    "Net income of the last year against the year before. Blank if that was a loss."
                )
            }
            Self::LongGrowth => tr!(
                "지난 3년 동안 매출이 해마다 평균 얼마나 늘었는지.",
                "Average yearly revenue growth over the last three years."
            ),
            Self::DebtRatio => tr!(
                "부채가 자본의 몇 %인지.",
                "Liabilities as a percentage of equity."
            ),
            Self::CurrentRatio => tr!(
                "1년 안에 바꿀 수 있는 자산이 1년 안에 갚을 빚의 몇 %인지.",
                "Current assets as a percentage of liabilities due within a year."
            ),
        }
    }

    pub const fn unit(self) -> Unit {
        match self {
            Self::MarketCap => Unit::Won,
            Self::Per | Self::Pbr | Self::Psr | Self::EvEbitda => Unit::Times,
            _ => Unit::Percent,
        }
    }

    pub const fn group(self) -> MetricGroup {
        match self {
            Self::MarketCap => MetricGroup::Size,
            Self::Per
            | Self::Pbr
            | Self::Psr
            | Self::EvEbitda
            | Self::DividendYield
            | Self::CashYield => MetricGroup::Price,
            Self::Roe | Self::OperatingMargin => MetricGroup::Profit,
            Self::RevenueGrowth | Self::IncomeGrowth | Self::LongGrowth => MetricGroup::Growth,
            Self::DebtRatio | Self::CurrentRatio => MetricGroup::Safety,
        }
    }

    /// OpenDART tells only the main accounts of many companies at once.
    pub const fn is_korean(self) -> bool {
        !matches!(
            self,
            Self::EvEbitda | Self::DividendYield | Self::CashYield | Self::LongGrowth
        )
    }

    /// Whether the smallest values are the ones that people look for.
    pub const fn is_better_low(self) -> bool {
        matches!(
            self,
            Self::Per | Self::Pbr | Self::Psr | Self::EvEbitda | Self::DebtRatio
        )
    }

    /// The stops of a slider. At the first one there is no least, and at the last one no most:
    /// some values are far beyond them.
    pub const fn stops(self) -> &'static [f64] {
        const E8: f64 = 1e8;
        match self {
            Self::MarketCap => &[
                1e2 * E8,
                3e2 * E8,
                1e3 * E8,
                3e3 * E8,
                1e4 * E8,
                3e4 * E8,
                1e5 * E8,
                3e5 * E8,
                1e6 * E8,
                3e6 * E8,
                1e7 * E8,
            ],
            Self::Per => &[
                0.0, 5.0, 8.0, 10.0, 12.0, 15.0, 20.0, 25.0, 30.0, 40.0, 60.0, 100.0,
            ],
            Self::Pbr => &[0.0, 0.3, 0.5, 0.7, 1.0, 1.5, 2.0, 3.0, 5.0, 8.0, 12.0, 20.0],
            Self::Psr => &[0.0, 0.3, 0.5, 1.0, 1.5, 2.0, 3.0, 5.0, 8.0, 12.0, 20.0],
            Self::EvEbitda => &[0.0, 3.0, 5.0, 7.0, 10.0, 12.0, 15.0, 20.0, 30.0, 50.0],
            Self::DividendYield => &[0.0, 0.01, 0.02, 0.03, 0.04, 0.05, 0.06, 0.08, 0.1],
            Self::CashYield => &[-0.05, 0.0, 0.02, 0.03, 0.04, 0.05, 0.07, 0.1, 0.15, 0.2],
            Self::Roe => &[-0.2, 0.0, 0.05, 0.08, 0.1, 0.15, 0.2, 0.25, 0.3, 0.5],
            Self::OperatingMargin => &[-0.2, 0.0, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5],
            Self::RevenueGrowth | Self::LongGrowth => {
                &[-0.2, -0.1, 0.0, 0.05, 0.1, 0.15, 0.2, 0.3, 0.5, 1.0]
            }
            Self::IncomeGrowth => &[-0.5, -0.2, 0.0, 0.05, 0.1, 0.2, 0.3, 0.5, 1.0, 2.0],
            Self::DebtRatio => &[0.0, 0.2, 0.3, 0.5, 0.7, 1.0, 1.5, 2.0, 3.0, 5.0],
            Self::CurrentRatio => &[0.0, 0.5, 0.8, 1.0, 1.2, 1.5, 2.0, 3.0, 5.0],
        }
    }
}

/// One value of each [`Metric`]. Unknown ones are `None` and never meet a condition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Values([Option<f64>; Metric::ALL.len()]);

impl Values {
    pub fn get(&self, metric: Metric) -> Option<f64> {
        self.0[metric as usize]
    }

    pub fn set(&mut self, metric: Metric, value: Option<f64>) {
        self.0[metric as usize] = value.filter(|v| v.is_finite());
    }
}

/// A stock with what is known of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub symbol: Symbol,
    pub name: String,
    /// `KOSPI`, `NASDAQ` and so on.
    pub market: String,
    /// In the currency of its country.
    pub price: Decimal,
    pub values: Values,
    /// Earned something in the last year after a loss in the one before.
    pub is_turned: bool,
    /// The last day that its figures cover.
    pub as_of: Option<NaiveDate>,
}

/// What a value has to be. `None` is no limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub least: Option<f64>,
    pub most: Option<f64>,
}

impl Range {
    pub const fn from(least: f64) -> Self {
        Self {
            least: Some(least),
            most: None,
        }
    }

    pub const fn up_to(most: f64) -> Self {
        Self {
            least: None,
            most: Some(most),
        }
    }

    pub fn is_open(&self) -> bool {
        self.least.is_none() && self.most.is_none()
    }

    pub fn has(&self, value: f64) -> bool {
        self.least.is_none_or(|least| value >= least) && self.most.is_none_or(|most| value <= most)
    }
}

/// All of it has to be true of a stock.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// Both if `None`.
    pub country: Option<Country>,
    /// At most one of each metric, and none that is open. [`Self::set`] sees to that.
    pub ranges: Vec<(Metric, Range)>,
    /// See [`Row::is_turned`].
    pub is_turned: bool,
}

impl Filter {
    pub fn range(&self, metric: Metric) -> Range {
        let mut ranges = self.ranges.iter();
        let found = ranges.find(|(known, _)| *known == metric);
        found.map(|(_, range)| *range).unwrap_or_default()
    }

    /// An open range takes the condition away.
    pub fn set(&mut self, metric: Metric, range: Range) {
        let known = self.ranges.iter().position(|(known, _)| *known == metric);
        match (known, range.is_open()) {
            (Some(at), true) => {
                self.ranges.remove(at);
            }
            (Some(at), false) => self.ranges[at].1 = range,
            (None, false) => self.ranges.push((metric, range)),
            (None, true) => {}
        }
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty() && !self.is_turned
    }

    pub fn has(&self, row: &Row) -> bool {
        self.country.is_none_or(|c| row.symbol.country() == c)
            && (!self.is_turned || row.is_turned)
            && self
                .ranges
                .iter()
                .all(|(metric, range)| row.values.get(*metric).is_some_and(|v| range.has(v)))
    }

    /// The ones that Korean stocks can't meet, because nobody tells them.
    pub fn foreign(&self) -> impl Iterator<Item = Metric> {
        let metrics = self.ranges.iter().map(|(metric, _)| *metric);
        metrics.filter(|metric| !metric.is_korean())
    }

    /// Where those are that meet it, by one metric. What isn't known comes last in both
    /// directions.
    pub fn find(&self, rows: &[Row], by: Metric, is_rising: bool) -> Vec<usize> {
        let meets = |at: &usize| self.has(&rows[*at]);
        let mut found: Vec<usize> = (0..rows.len()).filter(meets).collect();
        found.sort_by(|a, b| {
            let (a, b) = (&rows[*a], &rows[*b]);
            let (x, y) = (a.values.get(by), b.values.get(by));
            let order = match (x, y) {
                (Some(x), Some(y)) if is_rising => x.total_cmp(&y),
                (Some(x), Some(y)) => y.total_cmp(&x),
                (x, y) => y.is_some().cmp(&x.is_some()),
            };
            order.then_with(|| a.symbol.cmp(&b.symbol))
        });
        found
    }

    /// The same rows themselves.
    pub fn choose<'a>(&self, rows: &'a [Row], by: Metric, is_rising: bool) -> Vec<&'a Row> {
        let found = self.find(rows, by, is_rising);
        found.into_iter().map(|at| &rows[at]).collect()
    }
}

/// Conditions that somebody has thought about before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    Cheap,
    Steady,
    Payer,
    Turned,
    Growing,
    CashRich,
}

impl Preset {
    /// In the order of the screen.
    pub const ALL: [Self; 6] = [
        Self::Cheap,
        Self::Steady,
        Self::Payer,
        Self::Turned,
        Self::Growing,
        Self::CashRich,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cheap => tr!("싸고 잘 버는 회사", "Cheap and profitable"),
            Self::Steady => tr!("꾸준히 크는 회사", "Steady growers"),
            Self::Payer => tr!("빚 적은 배당주", "Low-debt dividend payers"),
            Self::Turned => tr!("흑자로 돌아선 회사", "Back to profit"),
            Self::Growing => tr!("빠르게 크는 회사", "Fast growers"),
            Self::CashRich => tr!("현금을 잘 버는 회사", "Strong cash flow"),
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Cheap => tr!(
                "PER와 PBR이 낮으면서 ROE가 높습니다.",
                "Low P/E and P/B with a high ROE."
            ),
            Self::Steady => tr!(
                "매출이 3년 동안 늘었고 영업이익률도 좋습니다.",
                "Revenue has grown for three years, with a good operating margin."
            ),
            Self::Payer => tr!(
                "배당수익률이 3% 이상이고 부채비율이 낮습니다.",
                "A dividend yield of 3% or more with low liabilities."
            ),
            Self::Turned => tr!(
                "지난해 적자에서 올해 흑자가 됐습니다.",
                "A loss last year, a profit this year."
            ),
            Self::Growing => tr!(
                "1년 사이 매출과 순이익이 크게 늘었습니다.",
                "Revenue and net income rose sharply in a year."
            ),
            Self::CashRich => tr!(
                "시가총액에 비해 남는 현금이 많습니다.",
                "Plenty of free cash flow for the market cap."
            ),
        }
    }

    /// Without tiny companies, whose figures jump and whose stocks are hard to sell.
    pub fn filter(self) -> Filter {
        use Metric::*;
        const TRILLION: f64 = 1e12;
        let ranges: &[(Metric, Range)] = match self {
            Self::Cheap => &[
                (Per, Range::up_to(12.0)),
                (Pbr, Range::up_to(1.5)),
                (Roe, Range::from(0.1)),
            ],
            Self::Steady => &[
                (LongGrowth, Range::from(0.1)),
                (RevenueGrowth, Range::from(0.1)),
                (OperatingMargin, Range::from(0.15)),
            ],
            Self::Payer => &[
                (
                    DividendYield,
                    Range {
                        least: Some(0.03),
                        most: Some(0.1),
                    },
                ),
                (DebtRatio, Range::up_to(1.0)),
                (Per, Range::up_to(25.0)),
            ],
            Self::Turned => &[],
            Self::Growing => &[
                (RevenueGrowth, Range::from(0.2)),
                (IncomeGrowth, Range::from(0.3)),
            ],
            Self::CashRich => &[
                (CashYield, Range::from(0.07)),
                (DebtRatio, Range::up_to(1.5)),
            ],
        };
        let mut filter = Filter {
            is_turned: self == Self::Turned,
            ..Filter::default()
        };
        filter.set(MarketCap, Range::from(TRILLION));
        for (metric, range) in ranges {
            filter.set(*metric, *range);
        }
        // Korean figures lack these, so nothing there would meet them.
        if filter.foreign().next().is_some() {
            filter.country = Some(Country::Us);
        }
        filter
    }

    /// What its stocks are sorted by, and whether the smallest comes first.
    pub const fn order(self) -> (Metric, bool) {
        match self {
            Self::Cheap => (Metric::Per, true),
            Self::Steady => (Metric::LongGrowth, false),
            Self::Payer => (Metric::DividendYield, false),
            Self::Turned => (Metric::MarketCap, false),
            Self::Growing => (Metric::RevenueGrowth, false),
            Self::CashRich => (Metric::CashYield, false),
        }
    }
}

/// How far the figures of all companies are.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ScreenState {
    /// Nobody has asked for them.
    #[default]
    Idle,
    /// From 0 to 1. Rows that are there can be used in the meantime.
    Loading(f32),
    Ready,
    /// Why there are none, and what the user can do about it.
    Failed(String),
}

/// All stocks that can be searched, and how far they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screening {
    pub state: ScreenState,
    pub rows: Arc<Vec<Row>>,
    /// What is missing and why, such as Korean companies without a key for OpenDART.
    pub notes: Vec<String>,
    pub origin: Origin,
}

/// A stock that can be bought, as the broker tells it, with its price.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub symbol: Symbol,
    pub name: String,
    pub market: String,
    pub price: Decimal,
    /// Of its class alone.
    pub shares: Option<Decimal>,
    /// It may stand for several shares of the company, or for a part of one.
    pub is_depositary: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn metrics_are_in_the_order_of_their_values() {
        for (i, metric) in Metric::ALL.into_iter().enumerate() {
            assert_eq!(metric as usize, i);
            assert!(metric.stops().is_sorted_by(|a, b| a < b), "{metric:?}");
        }
    }

    #[test]
    fn what_is_unknown_meets_no_condition_and_comes_last() {
        let row = |symbol: &str, per| {
            let mut row = sample::screening().rows[0].clone();
            row.symbol = Symbol::new(symbol);
            row.values = Values::default();
            row.values.set(Metric::Per, per);
            row
        };
        let rows = [
            row("A", None),
            row("B", Some(30.0)),
            row("C", Some(8.0)),
            row("005930", Some(f64::NAN)),
        ];
        let names = |filter: &Filter, is_rising| {
            let chosen = filter.choose(&rows, Metric::Per, is_rising);
            let names = chosen.iter().map(|row| row.symbol.as_str().to_owned());
            names.collect::<Vec<_>>().join(" ")
        };
        let mut filter = Filter::default();
        assert_eq!(names(&filter, true), "C B 005930 A");
        assert_eq!(names(&filter, false), "B C 005930 A");
        filter.country = Some(Country::Kr);
        assert_eq!(names(&filter, true), "005930");
        filter.country = None;
        filter.set(Metric::Per, Range::up_to(30.0));
        assert_eq!(names(&filter, true), "C B");
        filter.set(Metric::Per, Range::from(8.1));
        assert_eq!(names(&filter, true), "B");
        // An open one is no condition.
        filter.set(Metric::Per, Range::default());
        assert!(filter.is_empty());
    }

    #[test]
    fn every_preset_finds_something_and_asks_no_more_than_is_known() {
        let screening = sample::screening();
        for preset in Preset::ALL {
            let filter = preset.filter();
            let (by, is_rising) = preset.order();
            let found = filter.choose(&screening.rows, by, is_rising);
            assert!(!found.is_empty(), "{preset:?}");
            assert!(found.len() < screening.rows.len() / 2, "{preset:?}");
            let is_american = filter.country == Some(Country::Us);
            assert_eq!(filter.foreign().next().is_some(), is_american);
        }
    }
}
