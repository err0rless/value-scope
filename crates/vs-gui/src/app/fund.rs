//! What a fund pays, beside the chart of its price. It has no figures like those of a company.
//! What it pays follows from what is in it, so nothing here says that more is better.

use eframe::egui::{Sense, Ui, vec2};
use vs_core::chrono::NaiveDate;
use vs_core::{Candle, Decimal, Interval, Origin, Past, Payouts, Store, Symbol, Time, tr, trf};

use super::figures::{self, Beside};
use super::payouts::{self, History, rhythm};
use super::stock::{BELOW_CHART, BELOW_TOP};
use crate::chart::past;
use crate::format;
use crate::theme;
use crate::ui::page;
use crate::ui::text;
use crate::ui::widgets::more;

/// Of a line in the column.
const ROW: f32 = 30.0;

/// What was worked out once for as long as nothing changes.
#[derive(Default)]
pub(super) struct State {
    key: Option<Key>,
    /// The yield on every day, as ratios.
    days: Vec<(NaiveDate, Decimal)>,
    years: Option<(Paid, History)>,
    /// The one of which every payment is shown.
    opened: Option<Symbol>,
}

type Key = (Symbol, Option<NaiveDate>, usize, Option<Time>);
/// Whose payments, how many there were, and the day on which they were counted.
type Paid = (Symbol, usize, NaiveDate);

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

    fn history(&mut self, fund: &Payouts, today: NaiveDate) -> &History {
        let paid = (fund.symbol.clone(), fund.paid.len(), today);
        let known = self.years.take().filter(|(known, _)| *known == paid);
        let years = known.unwrap_or_else(|| (paid, History::of_payments(fund, today)));
        &self.years.insert(years).1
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
    let symbol = &fund.symbol;
    let currency = symbol.country().currency();
    let candles = store.candles.get(&(symbol.clone(), Interval::Day));
    state.update(fund, candles.map_or(&[][..], |(candles, _)| candles));
    let price = store.quotes.get(symbol).map(|quote| quote.price);
    let now = price.and_then(|price| fund.yield_at(today, price));
    let year = fund.year(today);

    let top = ui.cursor().top();
    let is_sample = fund.origin == Origin::Sample;
    page::section_about(
        ui,
        tr!("분배금", "Distributions"),
        tr!("최근 1년", "last 12 months"),
        is_sample,
        |_| {},
    );
    let sum = year.map(|year| year.iter().map(|p| p.amount).sum::<Decimal>());
    let unknown = || format::UNKNOWN.to_owned();
    let facts = [
        (
            tr!("분배율", "Distribution yield"),
            now.map_or_else(unknown, percent),
            tr!(
                "최근 1년 동안의 주당 분배금(세전)을 지금 주가로 나눈 값입니다. 앞으로도 그만큼 준다는 \
             뜻은 아닙니다.",
                "The distributions per share of the last 12 months (before tax) divided by \
                 the current price. It doesn't mean that the fund will keep paying as \
                 much."
            ),
        ),
        (
            tr!("주당 분배금", "Per share"),
            sum.map_or_else(unknown, |sum| format::per_share(currency, sum)),
            tr!(
                "최근 1년에 분배락일이 지난 분배금을 모두 더했습니다. 세금을 떼기 전입니다.",
                "All distributions whose ex-date was in the last 12 months, before tax."
            ),
        ),
        (
            tr!("주기", "Frequency"),
            year.map_or_else(unknown, |year| rhythm(year.len())),
            tr!(
                "최근 1년 동안 분배금이 나온 횟수로 정했습니다.",
                "Based on the number of distributions in the last 12 months."
            ),
        ),
    ];
    for (name, value, what) in facts {
        figures::fact(ui, ROW, name, Some(value), what);
    }
    if year.is_none() {
        let text = tr!(
            "1년 치 기록이 쌓이면 분배율을 계산합니다.",
            "The yield is calculated once there is a year of records."
        );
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
            name: tr!("분배율", "Distribution yield"),
            ends: past::ends(&values),
            values: &values,
            middle: unit(past.middle),
            note: &trf!(
                "지금보다 낮았던 날 {lower:.0}%",
                "Lower than now on {lower:.0}% of days"
            ),
            gap: &|_| tr!("값 없음", "No value"),
            write: &|value| {
                let value = Decimal::from_f64_retain(value / 100.0).unwrap_or_default();
                percent(value.round_dp(4))
            },
        };
        past::past(ui, ui.id().with(("yield", symbol)), rect, &line);
    }
    ui.add_space(BELOW_CHART);
    if !fund.paid.is_empty() {
        years(ui, state.history(fund, today), symbol);
        payments(ui, state, fund, year.map_or(0, <[_]>::len), today);
    }
    text::paragraph(
        ui,
        &trf!("자료 {}", "Source: {}", fund.source),
        13.5,
        theme::muted(),
    );
}

/// What a share got in each year, and how that has changed.
fn years(ui: &mut Ui, history: &History, symbol: &Symbol) {
    const HEIGHT: f32 = 168.0;
    /// Who pays what bonds bring may have paid nearly nothing some years ago. A rate of that
    /// means nothing.
    const MOST: Decimal = Decimal::from_parts(5, 0, 0, false, 1);
    if history.years.len() < 2 {
        return;
    }
    let currency = symbol.country().currency();
    let id = ui.id().with(("paid", symbol));
    let size = [HEIGHT, f32::INFINITY];
    history.chart(
        ui,
        id,
        tr!("연도별 주당 분배금", "Distributions per share by year"),
        currency,
        size,
    );
    ui.add_space(6.0);
    // The first one stands above the bars already.
    for (name, rate) in history.growth().into_iter().skip(1) {
        let Some(rate) = rate.filter(|rate| rate.abs() <= MOST) else {
            continue;
        };
        let what = tr!(
            "그 기간에 해마다 같은 비율로 늘었다고 볼 때의 값입니다.",
            "As if it had grown by the same rate every year of that time."
        );
        figures::fact(ui, ROW, &name, Some(format::growth(rate)), what);
    }
    let [rises, steps] = history.rises();
    if steps >= 3 {
        let what = tr!(
            "분배금은 담고 있는 주식의 배당이나 채권의 이자에 따라 늘고 줍니다. 늘었다고 더 \
                    좋은 상품이라는 뜻은 아닙니다.",
            "Distributions rise and fall with the dividends of the stocks or the \
             interest of the bonds in the fund. A rise doesn't mean that the fund is \
             better."
        );
        let value = trf!("{steps}년 중 {rises}년", "{rises} of {steps} years");
        figures::fact(
            ui,
            ROW,
            tr!("전해보다 늘어난 해", "Years with a rise"),
            Some(value),
            what,
        );
    }
    ui.add_space(BELOW_CHART);
}

/// The payments of the last year, or all of them, and when the next one may come.
fn payments(ui: &mut Ui, state: &mut State, fund: &Payouts, in_year: usize, today: NaiveDate) {
    /// A fund that pays every month has that many in a year.
    const MOST: usize = 12;
    let symbol = &fund.symbol;
    let few = in_year.clamp(4, MOST);
    let has_all = state.opened.as_ref() == Some(symbol);
    page::section_about(
        ui,
        tr!("지난 분배금", "Past distributions"),
        tr!("분배락일", "ex-date"),
        false,
        |ui| {
            if fund.paid.len() <= few {
                return;
            }
            let (text, name) = match has_all {
                true => (
                    tr!("줄이기", "See less"),
                    tr!("지난 분배금 줄이기", "See fewer past distributions"),
                ),
                false => (
                    tr!("모두 보기", "See all"),
                    tr!("지난 분배금 모두 보기", "See all past distributions"),
                ),
            };
            if more(ui, text, name).clicked() {
                state.opened = (!has_all).then(|| symbol.clone());
            }
        },
    );
    let count = if has_all {
        fund.paid.len()
    } else {
        few.min(fund.paid.len())
    };
    let currency = symbol.country().currency();
    let shown = fund.paid.iter().rev().take(count);
    let places = format::cent_parts(currency, shown.clone().map(|p| p.amount));
    let shown: Vec<_> = shown.collect();
    page::rows(ui, count, ROW, |ui, i| {
        let value = format::per_share_at(currency, shown[i].amount, places);
        page::fact(ui, &format::short_day(shown[i].day), &value, theme::text());
    });
    // With more of them the next one is never far away.
    let next = payouts::next(fund, today, tr!("분배락일", "ex-date")).filter(|_| in_year <= MOST);
    if let Some(next) = next {
        ui.add_space(8.0);
        text::paragraph(ui, &next, 13.5, theme::text());
        ui.add_space(2.0);
        let who = tr!(
            "분배락일 전날까지 산 사람이 받습니다.",
            "Whoever buys by the day before the ex-date gets it."
        );
        text::paragraph(ui, who, 13.5, theme::muted());
    }
    ui.add_space(BELOW_CHART);
}

fn percent(rate: Decimal) -> String {
    match rate.is_zero() {
        true => "0%".into(),
        false => format::percent_fine(rate),
    }
}
