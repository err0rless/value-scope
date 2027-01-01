//! Indices, exchange rates, yields and statistics.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};

use crate::Origin;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IndicatorGroup {
    America,
    Korea,
    Currency,
    Interest,
    /// Gold, oil and the like, and bitcoin.
    Material,
    Economy,
}

impl IndicatorGroup {
    pub const ALL: [Self; 6] = [
        Self::America,
        Self::Korea,
        Self::Currency,
        Self::Interest,
        Self::Material,
        Self::Economy,
    ];
}

/// How a value is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IndicatorUnit {
    /// Points of an index, or units of one currency for another.
    Number,
    Won,
    /// The price of a fund.
    Dollar,
    /// 4.25 means 4.25 %. Its change is a difference: `+0.05%p`, never a rate.
    Percent,
}

/// What is known about an indicator before any value is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IndicatorKind {
    pub id: &'static str,
    pub name: &'static str,
    pub group: IndicatorGroup,
    pub unit: IndicatorUnit,
    /// An American fund that stands for what has no free prices of its own.
    pub is_fund: bool,
}

const fn kind(
    id: &'static str,
    name: &'static str,
    group: IndicatorGroup,
    unit: IndicatorUnit,
) -> IndicatorKind {
    IndicatorKind {
        id,
        name,
        group,
        unit,
        is_fund: false,
    }
}

const fn fund(id: &'static str, name: &'static str, group: IndicatorGroup) -> IndicatorKind {
    IndicatorKind {
        is_fund: true,
        ..kind(id, name, group, IndicatorUnit::Dollar)
    }
}

/// All there are, in the order of the screen.
pub const INDICATORS: [IndicatorKind; 38] = {
    use IndicatorGroup::*;
    use IndicatorUnit::*;
    [
        fund("SPY", "S&P 500 ETF (SPY)", America),
        fund("QQQ", "나스닥 100 ETF (QQQ)", America),
        fund("DIA", "다우 ETF (DIA)", America),
        fund("IWM", "러셀 2000 ETF (IWM)", America),
        fund("SOXX", "반도체 ETF (SOXX)", America),
        kind("VIX", "변동성 지수 (VIX)", America, Number),
        kind("KOSPI", "코스피", Korea, Number),
        kind("KOSDAQ", "코스닥", Korea, Number),
        kind("USDKRW", "달러/원", Currency, Won),
        kind("JPYKRW", "100엔/원", Currency, Won),
        kind("EURKRW", "유로/원", Currency, Won),
        kind("CNYKRW", "위안/원", Currency, Won),
        kind("GBPKRW", "파운드/원", Currency, Won),
        kind("USDJPY", "달러/엔", Currency, Number),
        kind("EURUSD", "유로/달러", Currency, Number),
        kind("US_RATE", "미국 기준금리 (실효)", Interest, Percent),
        kind("US_3M", "미국 국채 3개월", Interest, Percent),
        kind("US_2Y", "미국 국채 2년", Interest, Percent),
        kind("US_5Y", "미국 국채 5년", Interest, Percent),
        kind("US_10Y", "미국 국채 10년", Interest, Percent),
        kind("US_30Y", "미국 국채 30년", Interest, Percent),
        kind(
            "US_10Y_2Y",
            "미국 장단기 금리차 (10년-2년)",
            Interest,
            Percent,
        ),
        fund("TLT", "미국 장기국채 ETF (TLT)", Interest),
        kind("KR_BOND_2Y", "한국 국채 2년", Interest, Percent),
        kind("KR_BOND_3Y", "한국 국채 3년", Interest, Percent),
        kind("KR_BOND_5Y", "한국 국채 5년", Interest, Percent),
        kind("KR_BOND_10Y", "한국 국채 10년", Interest, Percent),
        kind("KR_BOND_20Y", "한국 국채 20년", Interest, Percent),
        kind("KR_BOND_30Y", "한국 국채 30년", Interest, Percent),
        fund("GLD", "금 ETF (GLD)", Material),
        fund("SLV", "은 ETF (SLV)", Material),
        fund("USO", "원유 ETF (USO)", Material),
        fund("UNG", "천연가스 ETF (UNG)", Material),
        fund("CPER", "구리 ETF (CPER)", Material),
        fund("IBIT", "비트코인 ETF (IBIT)", Material),
        kind("US_CPI", "미국 소비자물가 (1년 전 대비)", Economy, Percent),
        kind(
            "US_CORE_CPI",
            "미국 근원 소비자물가 (1년 전 대비)",
            Economy,
            Percent,
        ),
        kind("US_JOBLESS", "미국 실업률", Economy, Percent),
    ]
};

/// Values of a history, about five years of working days.
const LONGEST: usize = 1320;
/// Values of the small line.
const LINE: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Indicator {
    /// One of [`INDICATORS`].
    pub id: String,
    pub name: String,
    pub group: IndicatorGroup,
    pub unit: IndicatorUnit,
    pub value: Decimal,
    /// From the value before: of the day before, or of the month before.
    pub change: Option<Decimal>,
    /// The same as a rate. Not for percentages.
    pub change_rate: Option<Decimal>,
    /// Values by day or month with the newest last, which is the one above. Up to
    /// five years.
    pub history: Vec<(NaiveDate, f32)>,
    /// Oldest first, for a small line: the last weeks of the history.
    pub trend: Vec<f32>,
    /// The day or the first day of the month it is about.
    pub date: Option<NaiveDate>,
    /// Who publishes it.
    pub source: String,
    pub origin: Origin,
}

impl Indicator {
    /// From values by day with the newest last. `base` is what the change counts from, if it
    /// isn't the value before the newest. Nothing without values or for an unknown `id`.
    pub fn of(
        id: &str,
        values: &[(NaiveDate, Decimal)],
        base: Option<Decimal>,
        source: &str,
        origin: Origin,
    ) -> Option<Self> {
        let kind = INDICATORS.iter().find(|kind| kind.id == id)?;
        let (date, value) = *values.last()?;
        let before = values.len().checked_sub(2).map(|i| values[i].1);
        let base = base.or(before);
        let is_percent = kind.unit == IndicatorUnit::Percent;
        let base_of_rate = base.filter(|b| !b.is_zero() && !is_percent);
        let from = values.len().saturating_sub(LONGEST);
        let history: Vec<(NaiveDate, f32)> = values[from..]
            .iter()
            .filter_map(|(date, value)| Some((*date, value.to_f32()?)))
            .collect();
        let line = &history[history.len().saturating_sub(LINE)..];
        Some(Self {
            id: id.into(),
            name: kind.name.into(),
            group: kind.group,
            unit: kind.unit,
            value,
            change: base.map(|b| value - b),
            change_rate: base_of_rate.map(|b| ((value - b) / b).round_dp(6)),
            trend: line.iter().map(|(_, value)| *value).collect(),
            history,
            date: Some(date),
            source: source.into(),
            origin,
        })
    }

    /// Lengthens the history with what another source knows of the days before.
    pub fn extend(&mut self, other: &Self) {
        let first = self.history.first().map(|(day, _)| *day);
        let is_before = |day: NaiveDate| first.is_none_or(|first| day < first);
        let older = other.history.iter().filter(|(day, _)| is_before(*day));
        let all: Vec<_> = older.chain(&self.history).copied().collect();
        self.history = all[all.len().saturating_sub(LONGEST)..].to_vec();
        let line = &self.history[self.history.len().saturating_sub(LINE)..];
        self.trend = line.iter().map(|(_, value)| *value).collect();
    }

    /// Its place on the screen.
    pub fn rank(&self) -> usize {
        let place = INDICATORS.iter().position(|kind| kind.id == self.id);
        place.unwrap_or(INDICATORS.len())
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    fn days(values: &[Decimal]) -> Vec<(NaiveDate, Decimal)> {
        let start = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        start.iter_days().zip(values.iter().copied()).collect()
    }

    #[test]
    fn percentages_change_by_a_difference() {
        let values = days(&[dec!(4.00), dec!(4.25)]);
        let rate = Indicator::of("US_10Y", &values, None, "", Origin::Live).unwrap();
        assert_eq!((rate.change, rate.change_rate), (Some(dec!(0.25)), None));
        let index = Indicator::of("KOSPI", &values, Some(dec!(5)), "", Origin::Live).unwrap();
        assert_eq!(index.change_rate, Some(dec!(-0.15)));
        assert_eq!(index.history.len(), 2);
        assert!(Indicator::of("?", &values, None, "", Origin::Live).is_none());
        assert!(Indicator::of("KOSPI", &[], None, "", Origin::Live).is_none());
    }

    #[test]
    fn every_indicator_is_there_once() {
        for (i, kind) in INDICATORS.iter().enumerate() {
            assert!(INDICATORS[i + 1..].iter().all(|other| other.id != kind.id));
        }
    }
}
