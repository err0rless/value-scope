//! What a fund pays, beside the chart of its price. It has no figures like those of a company.

use eframe::egui::{Sense, Ui, vec2};
use vs_core::chrono::NaiveDate;
use vs_core::{Candle, Decimal, Interval, Origin, Past, Payouts, Store, Symbol, Time};

use super::figures::Beside;
use super::stock::{BELOW_CHART, BELOW_TOP};
use crate::chart::past;
use crate::format;
use crate::theme;
use crate::ui::page;
use crate::ui::text;

/// The yield on every day, computed once for as long as nothing changes.
#[derive(Default)]
pub(super) struct State {
    key: Option<Key>,
    /// As ratios.
    days: Vec<(NaiveDate, Decimal)>,
}

type Key = (Symbol, Option<NaiveDate>, usize, Option<Time>);

impl State {
    fn update(&mut self, fund: &Payouts, candles: &[Candle]) {
        let last = fund.paid.last().map(|p| p.day);
        let end = candles.last().map(|c| c.at);
        let key = (fund.symbol.clone(), last, candles.len(), end);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let days = candles.iter().filter_map(|candle| {
            let day = candle.at.date_naive();
            Some((day, fund.yield_at(day, candle.close)?))
        });
        self.days = days.collect();
        self.key = Some(key);
    }
}

/// How often it pays.
fn rhythm(count: usize) -> String {
    match count {
        0 => "없음".into(),
        1 => "한 해 한 번".into(),
        2 => "반년마다".into(),
        4 => "분기마다".into(),
        12 => "매월".into(),
        50..=53 => "매주".into(),
        count => format!("한 해 {count}번"),
    }
}

/// Its yield of now and of earlier days, and the last payments.
pub(super) fn column(
    ui: &mut Ui,
    store: &Store,
    state: &mut State,
    fund: &Payouts,
    beside: &Beside,
    today: NaiveDate,
) {
    /// As many as a fund that pays monthly has in a year.
    const MOST: usize = 12;
    let symbol = &fund.symbol;
    let currency = symbol.country().currency();
    let candles = store.candles.get(&(symbol.clone(), Interval::Day));
    state.update(fund, candles.map_or(&[][..], |(candles, _)| candles));
    let price = store.quotes.get(symbol).map(|quote| quote.price);
    let now = price.and_then(|price| fund.yield_at(today, price));
    let year = fund.year(today);

    let top = ui.cursor().top();
    let is_sample = fund.origin == Origin::Sample;
    page::section_about(ui, "분배금", "최근 1년", is_sample, |_| {});
    let sum = year.map(|year| year.iter().map(|p| p.amount).sum::<Decimal>());
    let unknown = || format::UNKNOWN.to_owned();
    let facts = [
        ("분배율", now.map_or_else(unknown, percent)),
        (
            "주당 분배금",
            sum.map_or_else(unknown, |sum| amount(currency, sum)),
        ),
        ("주기", year.map_or_else(unknown, |year| rhythm(year.len()))),
    ];
    for (name, value) in &facts {
        page::fact(ui, name, value, theme::text());
    }
    if year.is_none() {
        let text = "1년 치 기록이 쌓이면 분배율을 계산합니다.";
        text::paragraph(ui, text, 13.5, theme::muted());
    }
    let is_paying = state.days.iter().any(|(_, value)| !value.is_zero());
    if let Some((now, past)) = now
        .filter(|_| is_paying)
        .and_then(|now| Some((now, Past::among(&state.days, now)?)))
    {
        // The curve ends with the chart beside it.
        let end = (top + beside.top).max(ui.cursor().top() + 8.0);
        let height = beside.chart - (end - top - beside.top);
        ui.add_space(end - ui.cursor().top() + BELOW_TOP);
        let width = ui.available_width();
        let size = vec2(width, height.min(0.9 * width));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let unit = |value: Decimal| 100.0 * format::float(value);
        let days = state.days.iter().map(|(day, value)| (*day, unit(*value)));
        let mut values: Vec<_> = days.collect();
        if let Some(last) = values.last_mut() {
            last.1 = unit(now);
        }
        let lower = 100.0 * format::float(past.rank);
        let line = past::Past {
            name: "분배율",
            ends: past::ends(&values),
            values: &values,
            middle: unit(past.middle),
            note: &format!("지금보다 낮았던 날 {lower:.0}%"),
            gap: &|_| "값 없음",
            write: &|value| {
                let value = Decimal::from_f64_retain(value / 100.0).unwrap_or_default();
                percent(value.round_dp(4))
            },
        };
        past::past(ui, ui.id().with(("yield", symbol)), rect, &line);
    }
    ui.add_space(BELOW_CHART);
    if !fund.paid.is_empty() {
        page::section_about(ui, "지난 분배금", "분배락일", false, |_| {});
        for paid in fund.paid.iter().rev().take(MOST) {
            let value = amount(currency, paid.amount);
            page::fact(ui, &format::short_day(paid.day), &value, theme::text());
        }
        ui.add_space(BELOW_CHART);
    }
    let about = "최근 1년 동안의 주당 분배금(세전)을 지금 주가로 나눈 값입니다. 앞으로도 그만큼 준다는 뜻은 아닙니다.";
    text::paragraph(ui, about, 13.5, theme::muted());
    ui.add_space(4.0);
    text::paragraph(ui, &format!("자료 {}", fund.source), 13.5, theme::muted());
}

fn percent(rate: Decimal) -> String {
    match rate.is_zero() {
        true => "0%".into(),
        false => format::percent_fine(rate),
    }
}

/// Often only some cents, so it has more places than a price.
fn amount(currency: vs_core::Currency, value: Decimal) -> String {
    let places = if value < Decimal::ONE { 4 } else { 2 };
    match currency {
        vs_core::Currency::Usd => format!("${}", format::number(value, places)),
        vs_core::Currency::Krw => format::money(currency, value),
    }
}
