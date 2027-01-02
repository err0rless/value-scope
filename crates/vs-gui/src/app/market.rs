//! The markets in two parts. The first has indices, exchange rates, yields, materials and
//! statistics: one of them is shown large, and the stocks that stand out today are beside it. The
//! second finds stocks by conditions.

mod find;

use eframe::egui::style::ScrollAnimation;
use eframe::egui::{Align, Align2, Id, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use vs_core::chrono::{Datelike, Days, Months, NaiveDate};
use vs_core::{
    Country, Currency, Decimal, INDICATORS, Indicator, IndicatorGroup, IndicatorKind,
    IndicatorUnit, Notable, Origin, Session, Store, Symbol, Time,
};

use super::order::session_name;
use super::{Act, Cx, is_cut_off, stock};
use crate::chart::curve::{self, Curve, Yields, curve_at, yields};
use crate::chart::spark;
use crate::format;
use crate::theme;
use crate::ui::inside;
use crate::ui::motion;
use crate::ui::page::{self, Grid, Hero};
use crate::ui::text;
use crate::ui::widgets::{
    Choice, Trend, more, paint_fitted_change, parts, strong_change, whole_on_hover, words,
    words_width,
};

/// A part of the page, with the names that are enough below its title.
struct Group {
    title: &'static str,
    rows: &'static [(&'static str, &'static str)],
}

/// Two below each other in every column.
const GROUPS: [[Group; 2]; 3] = [
    [
        Group {
            title: "증시",
            rows: &[
                ("SPY", "S&P 500"),
                ("QQQ", "나스닥 100"),
                ("DIA", "다우"),
                ("IWM", "러셀 2000"),
                ("SOXX", "반도체"),
                ("VIX", "변동성 지수"),
                ("KOSPI", "코스피"),
                ("KOSDAQ", "코스닥"),
            ],
        },
        Group {
            title: "원자재 · 비트코인",
            rows: &[
                ("GLD", "금"),
                ("SLV", "은"),
                ("USO", "원유"),
                ("UNG", "천연가스"),
                ("CPER", "구리"),
                ("IBIT", "비트코인"),
            ],
        },
    ],
    [
        Group {
            title: "환율",
            rows: &[
                ("USDKRW", "달러/원"),
                ("JPYKRW", "100엔/원"),
                ("EURKRW", "유로/원"),
                ("CNYKRW", "위안/원"),
                ("GBPKRW", "파운드/원"),
                ("USDJPY", "달러/엔"),
                ("EURUSD", "유로/달러"),
            ],
        },
        Group {
            title: "미국 경제",
            rows: &[
                ("US_CPI", "소비자물가"),
                ("US_CORE_CPI", "근원 물가"),
                ("US_JOBLESS", "실업률"),
            ],
        },
    ],
    [
        Group {
            title: "미국 금리",
            rows: &[
                ("US_RATE", "기준금리"),
                ("US_3M", "3개월"),
                ("US_2Y", "2년"),
                ("US_5Y", "5년"),
                ("US_10Y", "10년"),
                ("US_30Y", "30년"),
                ("US_10Y_2Y", "10년 − 2년"),
                ("TLT", "장기국채"),
            ],
        },
        Group {
            title: "한국 금리",
            rows: &[
                ("KR_BOND_2Y", "2년"),
                ("KR_BOND_3Y", "3년"),
                ("KR_BOND_5Y", "5년"),
                ("KR_BOND_10Y", "10년"),
                ("KR_BOND_20Y", "20년"),
                ("KR_BOND_30Y", "30년"),
            ],
        },
    ],
];

/// The bonds of a country by how long they run.
const TERMS: [&[(&str, &str)]; 2] = [
    &[
        ("US_3M", "3개월"),
        ("US_2Y", "2년"),
        ("US_5Y", "5년"),
        ("US_10Y", "10년"),
        ("US_30Y", "30년"),
    ],
    &[
        ("KR_BOND_2Y", "2년"),
        ("KR_BOND_3Y", "3년"),
        ("KR_BOND_5Y", "5년"),
        ("KR_BOND_10Y", "10년"),
        ("KR_BOND_20Y", "20년"),
        ("KR_BOND_30Y", "30년"),
    ],
];

/// What is shown of the chosen one.
#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    /// All yields of its country, for a bond.
    Terms,
    /// Its own way over that many months.
    Months(u32),
}

/// What the page is divided into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Part {
    #[default]
    Indicators,
    Find,
}

pub(super) struct State {
    part: Part,
    /// The user goes back to this one with the next frame.
    next: Option<Part>,
    find: find::State,
    chosen: &'static str,
    view: View,
    /// Whether all stocks that stand out are listed.
    has_all: bool,
    /// It was chosen on another page, and the top of this one may be out of sight.
    is_opened: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            part: Part::default(),
            next: None,
            find: find::State::default(),
            chosen: "SPY",
            view: View::Months(12),
            has_all: false,
            is_opened: false,
        }
    }
}

impl State {
    /// Shows one of [`INDICATORS`] large. Another page leads to it, so nothing moves here.
    pub fn choose(&mut self, id: &'static str) {
        (self.part, self.next) = (Part::Indicators, None);
        self.chosen = id;
        self.is_opened = true;
    }

    /// Where the user is, to come back to.
    pub fn part(&self) -> Part {
        self.next.unwrap_or(self.part)
    }

    /// Goes to where they have been before. What isn't on the screen yet has nothing to move.
    pub fn go(&mut self, part: Part, is_there: bool) {
        match is_there {
            true => self.next = Some(part),
            false => (self.part, self.next) = (part, None),
        }
    }
}

/// Rows of the longest column, with which a higher window is filled.
const LONGEST: f32 = 14.0;
const ROW: f32 = 24.0;
/// Between the chart and the tables.
const BELOW_TOP: f32 = 22.0;
/// Between the three lines at the top and the chart.
const BELOW_HERO: f32 = 18.0;
const CHART: f32 = 98.0;

/// Between the words for the parts and what belongs to them.
const BELOW_PARTS: f32 = 8.0;

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    // What the user leaves is painted once more, for the picture of it that fades.
    let now = state.part;
    if let Some(next) = state.next.take() {
        state.part = next;
    }
    match now {
        Part::Indicators => indicators(ui, cx, state, window),
        Part::Find => find::show(ui, cx, &mut state.find, &mut state.part, window),
    }
}

/// The words for both parts. They stand at the same place in both, and the ground of the chosen
/// one goes over although only the first part scrolls as a whole.
fn choose_part(ui: &mut Ui, grid: &Grid, part: &mut Part) {
    let line = page::first_line(ui, grid);
    ui.add_space(BELOW_PARTS);
    let choices = [
        Choice::new(Part::Indicators, "지표"),
        Choice::new(Part::Find, "종목 찾기"),
    ];
    let builder = UiBuilder::new().id(Id::new("parts of the market"));
    let mut ui = ui.new_child(builder.max_rect(line));
    if let Some(chosen) = parts(&mut ui, "parts", line, *part, &choices) {
        *part = chosen;
    }
}

/// The contents of `now`, which those of the next part take the place of.
fn turn<R>(ui: &mut Ui, now: Part, next: Part, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = Id::new("part of the market");
    motion::swap(ui, id, [now as usize, next as usize], add)
}

fn indicators(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    page::scroll(ui, "market", window, 0..3, |ui, grid| {
        let spare = grid.spare.max(0.0);
        let row = (ROW + spare * 0.45 / LONGEST).min(34.0).round();
        let height = (CHART + (spare * 0.5).min(220.0)).round();
        if std::mem::take(&mut state.is_opened) {
            let top = ui.cursor().min - vec2(0.0, grid.above());
            let line = Rect::from_min_size(top, vec2(ui.available_width(), 1.0));
            // The page is only just coming, so there is nothing that could be seen to move.
            let way = ScrollAnimation::none();
            ui.scroll_to_rect_animation(line, Some(Align::Min), way);
        }
        let now = Part::Indicators;
        page::columns(ui, grid, [2, 1], |[main, side]| {
            choose_part(main, grid, &mut state.part);
            let next = state.part;
            turn(main, now, next, |ui| chosen(ui, cx, state, grid, height));
            turn(side, now, next, |ui| notable(ui, cx, state));
        });
        turn(ui, now, state.part, |ui| {
            ui.add_space(BELOW_TOP);
            // The groups of a row begin at the same height.
            for line in 0..2 {
                page::columns(ui, grid, [1, 1, 1], |columns| {
                    for (ui, groups) in columns.into_iter().zip(&GROUPS) {
                        group(ui, cx, state, &groups[line], row);
                    }
                });
                if line == 0 {
                    ui.add_space(16.0);
                }
            }
        });
    });
}

pub(super) fn kind(id: &str) -> &'static IndicatorKind {
    let kind = INDICATORS.iter().find(|kind| kind.id == id);
    kind.expect("the groups only have known ones")
}

pub(super) fn find<'a>(store: &'a Store, id: &str) -> Option<&'a Indicator> {
    store.indicators.iter().find(|i| i.id == id)
}

/// `미국 10년`, as its group is not beside it.
pub(super) fn full_name(id: &str) -> String {
    let all = GROUPS.iter().flatten();
    let rows = all.flat_map(|group| group.rows);
    let short = rows.clone().find(|(other, _)| *other == id);
    let short = short.map_or(id, |(_, name)| name);
    match kind(id) {
        _ if id.starts_with("KR_") => format!("한국 국채 {short}"),
        _ if matches!(
            id,
            "US_RATE" | "US_CPI" | "US_CORE_CPI" | "US_JOBLESS" | "TLT"
        ) =>
        {
            format!("미국 {short}")
        }
        kind if kind.group == IndicatorGroup::Interest => format!("미국 국채 {short}"),
        _ => short.into(),
    }
}

/// Exchange rates below ten need more places than all others.
fn places(indicator: &Indicator) -> u32 {
    match indicator.unit {
        IndicatorUnit::Percent if indicator.group == IndicatorGroup::Economy => 1,
        IndicatorUnit::Number if indicator.value.abs() < Decimal::TEN => 4,
        _ => 2,
    }
}

pub(super) fn write(indicator: &Indicator, value: Decimal) -> String {
    let number = format::number(value, places(indicator));
    match indicator.unit {
        IndicatorUnit::Number | IndicatorUnit::Won => number,
        IndicatorUnit::Dollar => format::money(Currency::Usd, value),
        IndicatorUnit::Percent => number + "%",
    }
}

/// How much it has changed, as a part of it or, for a percentage, as a difference.
pub(super) fn change(indicator: &Indicator) -> (String, Trend) {
    let places = places(indicator);
    match (indicator.unit, indicator.change, indicator.change_rate) {
        (IndicatorUnit::Percent, Some(change), _) => {
            let text = format::number(change.abs(), places) + "%p";
            (text, Trend::of(change.round_dp(places)))
        }
        (_, _, Some(rate)) => {
            let text = format::percent_fine(rate.abs());
            (text, Trend::of(rate.round_dp(4)))
        }
        _ => (format::UNKNOWN.into(), Trend::Flat),
    }
}

fn is_monthly(indicator: &Indicator) -> bool {
    indicator.group == IndicatorGroup::Economy
}

/// The day or the month that it is about, if it is not of today.
fn old_date(indicator: &Indicator, now: Time) -> Option<String> {
    let date = indicator.date?;
    let today = now.date_naive();
    if is_monthly(indicator) {
        let year = if date.year() == today.year() {
            String::new()
        } else {
            format!("{}년 ", date.year())
        };
        return Some(format!("{year}{}월", date.month()));
    }
    (date < today).then(|| format::day(today, date))
}

/// The same next to others. An American trading day runs past midnight in Korea, so what trades
/// there is of the present one as long as the market is open.
pub(super) fn past_day(store: &Store, indicator: &Indicator, now: Time) -> Option<String> {
    let mut hours = store.hours.iter();
    let is_open = hours.any(|h| h.country == Country::Us && h.session != Session::Closed);
    if kind(&indicator.id).is_fund && is_open {
        return None;
    }
    old_date(indicator, now)
}

/// When it is from, and who says so. A price of the broker goes with the session.
fn when(cx: &Cx, indicator: &Indicator) -> String {
    let symbol = Symbol::new(&indicator.id);
    if let Some(quote) = cx.store.quotes.get(&symbol) {
        return stock::when(cx.store, &symbol, quote, cx.now);
    }
    let is_korean = indicator.group == IndicatorGroup::Korea;
    let country = is_korean.then_some(Country::Kr);
    let country = country.or(kind(&indicator.id).is_fund.then_some(Country::Us));
    let is_sample = indicator.origin == Origin::Sample;
    match old_date(indicator, cx.now) {
        Some(date) if is_sample => format!("{date} 기준"),
        Some(date) => format!("{date} 기준 · {}", indicator.source),
        None => {
            let hours = cx.store.hours.iter().find(|h| Some(h.country) == country);
            let session = hours.map(|hours| stock::session_text(hours, cx.now));
            session.unwrap_or_else(|| "오늘".into())
        }
    }
}

// --- The one that was chosen -------------------------------------------------

fn chosen(ui: &mut Ui, cx: &mut Cx, state: &mut State, grid: &Grid, height: f32) {
    let store = cx.store;
    let name = full_name(state.chosen);
    let is_fund = kind(state.chosen).is_fund;
    let Some(indicator) = find(store, state.chosen) else {
        // Its price comes from the broker, like that of any stock.
        if is_fund && is_cut_off(store) {
            let hero = Hero {
                label: &name,
                about: "토스증권에 연결하지 못했습니다.",
                is_sample: false,
                number: format::UNKNOWN.to_owned().into(),
                taken: 0.0,
            };
            page::hero(ui, grid, &hero);
        } else {
            page::waiting(ui, grid, &name, "아직 값을 받지 못했습니다.", 0.0);
        }
        ui.add_space(BELOW_HERO + height);
        return;
    };
    let about = match is_fund {
        true => format!("{} · 미국 ETF", indicator.id),
        false if is_monthly(indicator) && indicator.id != "US_JOBLESS" => "1년 전 대비".into(),
        false => String::new(),
    };
    let mut number = write(indicator, indicator.value);
    if indicator.unit == IndicatorUnit::Won {
        number.push('원');
    }
    let around = page::hero(
        ui,
        grid,
        &Hero {
            label: &name,
            about: &about,
            is_sample: indicator.origin == Origin::Sample,
            number: number.into(),
            taken: if is_fund { 130.0 } else { 0.0 },
        },
    );
    if is_fund {
        let layout = Layout::right_to_left(Align::Center);
        inside(ui, "as a stock", around.above, layout, |ui| {
            let name = format!("{} 종목 화면으로", indicator.id);
            if more(ui, "종목으로 보기", &name).clicked() {
                cx.act(Act::Open(Symbol::new(&indicator.id)));
            }
        });
    }
    let terms = TERMS
        .iter()
        .find(|terms| terms.iter().any(|(id, _)| *id == state.chosen));
    let views = views(indicator, terms.is_some());
    // What was chosen for another one stays the choice, for when it can be seen again.
    let mut view = nearest(&views, state.view);
    let before = view;
    let choices: Vec<Choice<View>> = views
        .iter()
        .map(|(view, name)| Choice::new(*view, name))
        .collect();
    words(ui, "view", (around.below, Align::Max), &mut view, &choices);
    if view != before {
        state.view = view;
    }
    // Which way it went, and from when it is.
    let (text, trend) = change(indicator);
    let text = match indicator.change.filter(|_| indicator.change_rate.is_some()) {
        Some(change) => format!("{} · {text}", write(indicator, change.abs())),
        None => text,
    };
    let left = around.below.left_center();
    let end = strong_change(ui, left, &text, trend);
    let at = pos2(end.right() + 28.0, left.y);
    let room = around.below.right() - words_width(ui, &choices) - 28.0 - at.x;
    let (font, color) = (theme::regular(16.0), theme::muted());
    text::paint_elided(ui, at, room, &when(cx, indicator), font, color);

    ui.add_space(BELOW_HERO);
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.id().with(("chosen", state.chosen));
    // Whatever is chosen, its line comes from the one before.
    let place = ui.id().with("line");
    match (view, terms) {
        (View::Terms, Some(terms)) => {
            let lines = lines(store, terms);
            let names: Vec<&str> = terms.iter().map(|(_, name)| *name).collect();
            let chosen = terms.iter().position(|(id, _)| *id == state.chosen);
            // The same for all bonds of a country, of which only the mark moves.
            let id = place.with(terms[0].0);
            yields(ui, place, id, rect, &names, &lines, chosen);
        }
        (view, _) => {
            let months = match view {
                View::Months(months) => months,
                View::Terms => 12,
            };
            way(ui, [place, id], rect, indicator, months, is_fund);
        }
    }
}

/// What can be seen of it. Nothing is offered that its history is too short for.
fn views(indicator: &Indicator, has_terms: bool) -> Vec<(View, &'static str)> {
    const MONTHS: [(u32, &str); 3] = [(1, "1개월"), (3, "3개월"), (6, "6개월")];
    const YEARS: [(u32, &str); 3] = [(12, "1년"), (36, "3년"), (60, "5년")];
    let months = MONTHS.iter().filter(|_| !is_monthly(indicator));
    let history = &indicator.history;
    let mut views = Vec::new();
    if has_terms {
        views.push((View::Terms, "금리 곡선"));
    }
    let (Some((oldest, _)), Some((newest, _))) = (history.first(), history.last()) else {
        return views;
    };
    for (at, (months, name)) in months.chain(&YEARS).enumerate() {
        // The first day of a span may be a holiday.
        let start = newest.checked_sub_months(Months::new(*months));
        let start = start.and_then(|start| start.checked_add_days(Days::new(10)));
        if at == 0 || start.is_some_and(|start| *oldest <= start) {
            views.push((View::Months(*months), *name));
        }
    }
    views
}

/// The one that was chosen, or else the next shorter one. What is chosen for bonds only is a
/// year for all others.
fn nearest(views: &[(View, &str)], chosen: View) -> View {
    if views.iter().any(|(view, _)| *view == chosen) {
        return chosen;
    }
    let most = match chosen {
        View::Months(months) => months,
        View::Terms => 12,
    };
    let mut spans = views.iter().filter_map(|(view, _)| match view {
        View::Months(months) => Some(*months),
        View::Terms => None,
    });
    let first = spans.next().unwrap_or(1);
    let fits = spans.rfind(|months| *months <= most);
    View::Months(fits.unwrap_or(first))
}

/// Its own way, with a scale beside it.
fn way(
    ui: &mut Ui,
    [place, id]: [eframe::egui::Id; 2],
    rect: Rect,
    indicator: &Indicator,
    months: u32,
    is_fund: bool,
) {
    let history = indicator.history.iter();
    let values: Vec<(NaiveDate, f64)> = history.map(|(day, v)| (*day, f64::from(*v))).collect();
    let whole = |value: f64| Decimal::from_f64_retain(value).unwrap_or_default();
    let note = match indicator.group {
        _ if !is_fund => "",
        IndicatorGroup::America => "지수가 아니라 ETF 가격",
        IndicatorGroup::Interest => "금리가 아니라 ETF 가격",
        _ => "현물이 아니라 ETF 가격",
    };
    let name = format!("{} 그래프", indicator.name);
    let value = Curve {
        name: &name,
        values: values.as_slice().into(),
        count: curve::since(&values, months),
        write: &|value| write(indicator, whole(value)),
        scale: Some(&|value| {
            let text = format::plain(whole(value));
            if indicator.unit == IndicatorUnit::Percent {
                return text + "%";
            }
            text
        }),
        note,
    };
    curve_at(ui, Some(place), id, rect, &value);
}

/// The yields of now, of a month ago and of a year ago, as far as they are known.
fn lines(store: &Store, terms: &[(&str, &str)]) -> Vec<Yields> {
    let bonds: Vec<Option<&Indicator>> = terms.iter().map(|(id, _)| find(store, id)).collect();
    let newest = bonds.iter().flatten().filter_map(|bond| bond.date).max();
    let ago = |name: &str, months: u32| {
        let day = newest?.checked_sub_months(Months::new(months))?;
        let values: Vec<Option<f64>> = bonds
            .iter()
            .map(|bond| {
                let history = &(*bond)?.history;
                let after = history.partition_point(|(other, _)| *other <= day);
                let (_, value) = history.get(after.checked_sub(1)?)?;
                Some(f64::from(*value))
            })
            .collect();
        let known = values.iter().flatten().count();
        (known > 1).then(|| Yields {
            name: name.into(),
            values,
        })
    };
    let all = [ago("지금", 0), ago("1개월 전", 1), ago("1년 전", 12)];
    all.into_iter().flatten().collect()
}

// --- What stands out ---------------------------------------------------------

/// How many stocks fit beside the chart.
const FEW: usize = 5;

fn notable(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    const ROW: f32 = 52.0;
    let mut list: Vec<&Notable> = cx.store.notable.iter().collect();
    list.sort_by_key(|n| n.symbol.country() == Country::Kr);
    page::section(ui, "눈여겨볼 종목", |ui| {
        if list.len() > FEW {
            let text = if state.has_all {
                "접기"
            } else {
                "모두 보기"
            };
            let name = format!("눈여겨볼 종목 {text}");
            if more(ui, text, &name).clicked() {
                state.has_all = !state.has_all;
            }
        }
    });
    if list.is_empty() {
        // It can't be told whether there are none or they haven't been looked for.
        let text = match is_cut_off(cx.store) {
            true => "토스증권에 연결하지 못해 찾지 못했습니다.",
            false => "아직 눈에 띄게 움직이는 종목이 없습니다.",
        };
        page::empty(ui, text, None);
        return;
    }
    if !state.has_all {
        list.truncate(FEW);
    }
    ui.add_space(-2.0);
    for notable in list {
        let name = format!("{} 살펴보기", notable.name);
        let reasons: Vec<&str> = notable.reasons.iter().map(|r| r.text.as_str()).collect();
        let reasons = reasons.join(" · ");
        let mut is_cut = false;
        let response = page::row(ui, &notable.symbol, ROW, &name, |ui, rect, _| {
            is_cut = notable_row(ui, rect, notable, &reasons);
        });
        if response.clicked() {
            cx.act(Act::Open(notable.symbol.clone()));
        }
        whole_on_hover(response, is_cut, &reasons);
    }
}

/// Returns whether there are more reasons than room for them.
fn notable_row(ui: &Ui, rect: Rect, notable: &Notable, reasons: &str) -> bool {
    const NUMBERS: f32 = 104.0;
    let (first, second) = (rect.center().y - 9.5, rect.center().y + 10.0);
    let width = rect.width() - NUMBERS;
    let at = pos2(rect.left(), first);
    let font = theme::semibold(15.0);
    text::paint_elided(ui, at, width, &notable.name, font, theme::text());
    let at = pos2(rect.left(), second);
    let font = theme::regular(13.5);
    let (_, is_cut) = text::paint_elided(ui, at, width, reasons, font, theme::muted());
    let right = Align2::RIGHT_CENTER;
    let currency = notable.symbol.country().currency();
    let price = notable.price;
    let price = price.map_or(format::UNKNOWN.into(), |p| format::money(currency, p));
    let galley = text::fitted_number(ui, &price, theme::semibold, 15.0, 10.0, NUMBERS - 8.0);
    let at = pos2(rect.right(), first);
    text::put(ui.painter(), at, right, galley, theme::text());
    if let Some(rate) = notable.change_rate {
        let text = format::percent_fine(rate.abs());
        let trend = Trend::of(rate.round_dp(4));
        let at = pos2(rect.right(), second);
        paint_fitted_change(ui, at, right, &text, trend, [13.5, 10.0], NUMBERS - 8.0);
    }
    is_cut
}

// --- The tables --------------------------------------------------------------

fn group(ui: &mut Ui, cx: &mut Cx, state: &mut State, group: &Group, height: f32) {
    let store = cx.store;
    let known = group.rows.iter().filter_map(|(id, _)| find(store, id));
    let published = known.filter(|i| !kind(&i.id).is_fund);
    let dates: Vec<Option<String>> = published.map(|i| old_date(i, cx.now)).collect();
    // One day for all of them is said once.
    let shared =
        dates.first().cloned().flatten().filter(|first| {
            dates.len() > 1 && dates.iter().all(|date| date.as_ref() == Some(first))
        });
    let about = match &shared {
        Some(date) => format!("{date} 기준"),
        None if group.title == "증시" => sessions(store),
        None => String::new(),
    };
    page::section_about(ui, group.title, &about, false, |_| {});
    ui.add_space(-2.0);
    for (id, name) in group.rows {
        let indicator = find(store, id);
        let suffix = match indicator {
            _ if kind(id).is_fund => (*id).to_owned(),
            Some(indicator) if shared.is_none() => old_date(indicator, cx.now).unwrap_or_default(),
            _ => String::new(),
        };
        if row(
            ui,
            id,
            [name, &suffix],
            indicator,
            state.chosen == *id,
            height,
        ) {
            state.chosen = id;
        }
    }
}

/// Whether the markets trade. America does so nearly around the clock.
fn sessions(store: &Store) -> String {
    let of = |country: Country| {
        let hours = store.hours.iter().find(|h| h.country == country)?;
        Some(session_name(hours.session))
    };
    let america = of(Country::Us).map(|name| format!("미국 {name}"));
    let korea = of(Country::Kr).map(|name| format!("국내 {name}"));
    let parts: Vec<String> = [america, korea].into_iter().flatten().collect();
    parts.join(" · ")
}

/// Returns whether it was chosen.
fn row(
    ui: &mut Ui,
    id: &str,
    [name, suffix]: [&str; 2],
    indicator: Option<&Indicator>,
    is_chosen: bool,
    height: f32,
) -> bool {
    const SIZE: f32 = 14.5;
    const CHANGE: f32 = 74.0;
    const VALUE: f32 = 84.0;
    const LINE: f32 = 52.0;
    let value = indicator.map_or(format::UNKNOWN.into(), |i| write(i, i.value));
    let label = format!("{} {value}", full_name(id));
    let response = page::choice_row(ui, id, height, &label, is_chosen, |ui, rect, on| {
        let y = rect.center().y;
        let end = rect.right() - CHANGE - VALUE;
        // In narrow columns the line would push the names together.
        let has_line = rect.width() > 330.0;
        let line = Rect::from_center_size(pos2(end - LINE / 2.0, y), vec2(LINE, 15.0));
        let room = if has_line { line.left() } else { end } - 10.0 - rect.left();
        let (place, _) = text::paint_choice(ui, rect.left_center(), room, name, SIZE, on);
        let at = pos2(place.right() + 7.0, y);
        let room = rect.left() + room - at.x;
        if !suffix.is_empty() && room > 20.0 {
            let font = theme::regular(13.0);
            text::paint_elided(ui, at, room, suffix, font, theme::muted());
        }
        let right = Align2::RIGHT_CENTER;
        let galley = text::fitted_number(ui, &value, theme::semibold, SIZE, 10.0, VALUE - 6.0);
        let at = pos2(rect.right() - CHANGE, y);
        text::put(ui.painter(), at, right, galley, theme::text());
        let Some(indicator) = indicator else {
            return;
        };
        if has_line {
            small_line(ui, line, indicator);
        }
        let (text, trend) = change(indicator);
        let sizes = [SIZE, 10.0];
        paint_fitted_change(
            ui,
            rect.right_center(),
            right,
            &text,
            trend,
            sizes,
            CHANGE - 6.0,
        );
    });
    response.clicked()
}

/// Its way of the last weeks.
pub(super) fn small_line(ui: &Ui, rect: Rect, indicator: &Indicator) {
    let last = indicator.trend.last().copied().unwrap_or(0.0).abs();
    let least = match (indicator.unit, indicator.group) {
        (IndicatorUnit::Percent, IndicatorGroup::Economy) => 1.0,
        (IndicatorUnit::Percent, _) => 0.4,
        _ => last * 0.05,
    };
    spark::line(ui.painter(), rect, &indicator.trend, least);
}

#[cfg(test)]
mod tests {
    use vs_core::sample;

    use super::*;

    #[test]
    fn every_indicator_has_one_place() {
        let rows = || GROUPS.iter().flatten().flat_map(|group| group.rows);
        for kind in &INDICATORS {
            let places = rows().filter(|(id, _)| *id == kind.id).count();
            assert_eq!(places, 1, "{}", kind.id);
        }
        assert_eq!(rows().count(), INDICATORS.len());
    }

    #[test]
    fn percentages_change_by_points() {
        let all = sample::indicators();
        let of = |id: &str| all.iter().find(|i| i.id == id).unwrap();
        assert_eq!(change(of("US_10Y")), ("0.04%p".into(), Trend::Up));
        assert_eq!(change(of("US_CORE_CPI")), ("0.1%p".into(), Trend::Down));
        assert_eq!(change(of("SPY")), ("0.44%".into(), Trend::Up));
        assert_eq!(write(of("EURUSD"), of("EURUSD").value), "1.1547");
    }

    #[test]
    fn only_what_its_history_covers_is_offered() {
        let mut bond = sample::indicators()
            .into_iter()
            .find(|i| i.id == "KR_BOND_3Y")
            .unwrap();
        let names = |i: &Indicator| -> Vec<&str> {
            views(i, true).into_iter().map(|(_, name)| name).collect()
        };
        let all = ["금리 곡선", "1개월", "3개월", "6개월", "1년", "3년", "5년"];
        assert_eq!(names(&bond), all);
        // That many days of trading aren't a year.
        let days = bond.history.len();
        bond.history.drain(..days - 200);
        assert_eq!(names(&bond), all[..4]);
        bond.history.drain(..185);
        assert_eq!(names(&bond), all[..2]);
        bond.history.clear();
        assert_eq!(names(&bond), all[..1]);
    }

    #[test]
    fn a_span_that_isnt_there_gives_way_to_the_next_shorter_one() {
        let days = [1, 3, 6, 12, 36].map(|months| (View::Months(months), ""));
        assert_eq!(nearest(&days, View::Months(3)), View::Months(3));
        assert_eq!(nearest(&days, View::Months(60)), View::Months(36));
        assert_eq!(nearest(&days, View::Terms), View::Months(12));
        let months = [12, 36].map(|months| (View::Months(months), ""));
        assert_eq!(nearest(&months, View::Months(1)), View::Months(12));
        assert_eq!(nearest(&[], View::Terms), View::Months(1));
    }
}
