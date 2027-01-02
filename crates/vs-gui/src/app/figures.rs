//! The company in numbers, beside the chart of its stock: how highly the market values it, now and
//! on earlier days, and what it earns, owes and gives back. Every figure says what it means.

pub(super) mod course;
pub(super) mod kind;

use std::hash::Hash;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Layout, Rect, Response, Sense, Ui, WidgetInfo,
    WidgetType, pos2, vec2,
};
use vs_core::chrono::NaiveDate;
use vs_core::{Basis, Decimal, Fundamentals, Interval, Origin, Store, Symbol, is_english, tr, trf};

use super::is_cut_off;
use super::stock::{BELOW_CHART, BELOW_TOP};
use crate::chart::{bars, candles, past};
use crate::format;
use crate::theme;
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::motion;
use crate::ui::page;
use crate::ui::spot::{self, With};
use crate::ui::text;
use crate::ui::widgets::{Touch, focus_ring, skeleton};
use course::{Course, Courses};
use kind::{GROWTH, Growth, Kind, MULTIPLES, Step, Value};

const ROW: f32 = 34.0;
/// Between two groups.
const BETWEEN: f32 = 28.0;
/// Of a name, and of its value.
const NAME: f32 = 14.5;
const VALUE: f32 = 15.0;
/// The ends of a scale, and the names of columns.
const SMALL: f32 = 12.5;
/// Of a row with what stands beside it, and between that and the value.
const ROOM: f32 = 12.0;

pub(super) struct State {
    /// What the curve is about, if that has a past.
    chosen: Kind,
    courses: Courses,
}

impl Default for State {
    fn default() -> Self {
        Self {
            chosen: Kind::Per,
            courses: Courses::default(),
        }
    }
}

/// How high the parts of the page beside it are, so the lines of both stand side by side.
pub(super) struct Beside {
    /// The three lines at the top.
    pub top: f32,
    pub chart: f32,
}

/// All of them below each other. `known` is missing for as long as it is on its way.
pub(super) fn column(
    ui: &mut Ui,
    store: &Store,
    state: &mut State,
    symbol: &Symbol,
    known: Option<&Fundamentals>,
    beside: &Beside,
) {
    price(ui, store, state, symbol, known, beside);
    for kind in kind::PRICE {
        row(ui, symbol, known, *kind);
    }
    group(
        ui,
        symbol,
        known,
        tr!("수익성", "Profitability"),
        kind::EARNINGS,
    );
    growth(ui, symbol, known);
    group(
        ui,
        symbol,
        known,
        tr!("재무 건전성", "Financial health"),
        kind::HEALTH,
    );
    group(
        ui,
        symbol,
        known,
        tr!("주주환원", "Shareholder returns"),
        kind::OWNERS,
    );
    group(
        ui,
        symbol,
        known,
        tr!("규모와 주당 가치", "Size and per-share values"),
        kind::SIZE,
    );
    if let Some(f) = known {
        notes(ui, f);
    }
}

fn group(ui: &mut Ui, symbol: &Symbol, known: Option<&Fundamentals>, title: &str, all: &[Kind]) {
    ui.add_space(BETWEEN);
    page::section(ui, title, |_| {});
    for kind in all {
        row(ui, symbol, known, *kind);
    }
}

/// What to know about all of them, and where they come from.
pub(super) fn notes(ui: &mut Ui, f: &Fundamentals) {
    ui.add_space(BETWEEN);
    if !f.notes.is_empty() {
        page::section(ui, tr!("이 지표를 읽을 때", "About these figures"), |_| {});
    }
    for note in &f.notes {
        text::paragraph(ui, note, 13.5, theme::muted());
        ui.add_space(4.0);
    }
    let day = f.as_of.map(|day| {
        trf!(
            " · {}까지의 실적",
            " · results up to {}",
            format::short_day(day)
        )
    });
    let source = trf!(
        "자료 {}{}",
        "Source: {}{}",
        f.source,
        day.unwrap_or_default()
    );
    text::paragraph(ui, &source, 13.5, theme::muted());
}

// --- How highly the market values it ------------------------------------------

/// Each multiple and the yield with its place in the past, and how one of them got there. They
/// are as high as the lines at the top of the page where those leave them enough, and the curve
/// ends with the chart below those.
fn price(
    ui: &mut Ui,
    store: &Store,
    state: &mut State,
    symbol: &Symbol,
    known: Option<&Fundamentals>,
    beside: &Beside,
) {
    /// The curve isn't one more of the lines above it.
    const APART: f32 = 12.0;
    /// As high as a line has to be.
    const LEAST: f32 = 24.0;
    let days = store.candles.get(&(symbol.clone(), Interval::Day));
    if let Some(f) = known {
        let candles = days.map_or(&[][..], |(candles, _)| candles);
        state.courses.update(f, candles);
    }
    let courses = known.map(|_| &state.courses);
    let of = |kind: Kind| courses.and_then(|courses| courses.of(kind));
    let is_waiting = known.is_none() || (days.is_none() && !is_cut_off(store));
    // Another one where it has too short a past, as for a company that was never in profit.
    let mut all = [state.chosen].into_iter().chain(MULTIPLES);
    let course = all.find_map(|kind| Some((kind, of(kind)?)));

    let about = course.map_or(String::new(), |(_, course)| {
        let time = format::duration(course.past.from, course.past.to);
        trf!("최근 {time}", "last {time}")
    });
    // The price at the top of the page says so as well.
    let quote = store.quotes.get(symbol);
    let is_marked = quote.is_some_and(|q| q.origin == Origin::Sample);
    let is_sample = !is_marked && known.is_some_and(|f| f.origin == Origin::Sample);
    let top = ui.cursor().top();
    page::section_about(ui, tr!("주가 수준", "Valuation"), &about, is_sample, |_| {});
    if course.is_none() && !is_waiting {
        for kind in MULTIPLES {
            row(ui, symbol, known, kind);
        }
        return;
    }
    let first = ui.cursor().min;
    // What they take more than there is beside them is missing in the curve.
    let most = top + beside.top;
    let rows = MULTIPLES.len() as f32;
    let height = ((most - first.y - APART) / rows).floor().max(LEAST);
    let end = most.max(first.y + rows * height + APART);
    let chart = beside.chart - (end - most);
    let mut wanted = None;
    for (i, kind) in MULTIPLES.into_iter().enumerate() {
        let is_chosen = course.is_some_and(|(chosen, _)| chosen == kind);
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        if multiple(ui, symbol, rect, known, kind, of(kind), is_chosen) {
            wanted = Some(kind);
        }
        if is_chosen {
            let y = first.y + (i as f32 + 0.5) * height;
            let mark = Rect::from_center_size(pos2(first.x - 10.5, y), vec2(3.0, 16.0));
            let mark = motion::slide(ui.ctx(), ui.id().with("chosen"), i, mark);
            ui.painter().rect_filled(mark, 1.5, theme::text());
        }
    }
    ui.add_space(end - ui.cursor().top() + BELOW_TOP);
    // In a narrow column a high one would only look steep.
    let most = 0.9 * ui.available_width();
    let size = vec2(ui.available_width(), chart.min(most));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    match known.zip(course) {
        Some((f, (kind, course))) => way(ui, f, kind, course, rect),
        // Side by side with what the chart says.
        None => {
            let place = rect.with_min_y(rect.top() + candles::LEGEND);
            inside(ui, "no way", place, Layout::default(), |ui| {
                page::empty(
                    ui,
                    tr!(
                        "지난 흐름을 기다리고 있습니다.",
                        "Waiting for the past values."
                    ),
                    None,
                );
            });
        }
    }
    ui.add_space(BELOW_CHART);
    if let Some(kind) = wanted {
        state.chosen = kind;
    }
}

/// One of the multiples, and where it is between the lowest and the highest of its past as soon
/// as that is known. Returns whether the user wants to see how it got there.
fn multiple(
    ui: &mut Ui,
    symbol: &Symbol,
    rect: Rect,
    known: Option<&Fundamentals>,
    kind: Kind,
    course: Option<&Course>,
    is_chosen: bool,
) -> bool {
    /// Where the value ends, and where the line with its ends begins.
    const END: f32 = 130.0;
    const START: f32 = 138.0;
    /// What the numbers at both ends take.
    const SIDE: f32 = 32.0;
    const GAP: f32 = 10.0;
    let at = rect.left_center() + vec2(END, 0.0);
    let Some(f) = known else {
        paint_name(ui, rect, short_name(kind.name()));
        skeleton(ui, at - vec2(50.0, 0.0), 50.0, 11.0);
        return false;
    };
    let text = text_of(f, kind);
    let name = format!("{} {}", kind.name(), spoken(&text));
    let id = ("figure", symbol, kind);
    let response = match course {
        Some(_) => place(ui, id, rect, Sense::click(), || {
            WidgetInfo::selected(WidgetType::RadioButton, true, is_chosen, &name)
        }),
        None => place(ui, id, rect, read(), || {
            WidgetInfo::labeled(WidgetType::Label, true, &name)
        }),
    };
    menus::explain_beside(&response, |ui| explain(ui, f, kind, course));

    let right = Align2::RIGHT_CENTER;
    let name = paint_name(ui, rect, short_name(kind.name()));
    let room = at.x - name.right() - 8.0;
    let galley = text::fitted_number(ui, &text, theme::semibold, VALUE, 10.0, room);
    text::put(ui.painter(), at, right, galley, color_of(&text));

    let Some(Course { past, .. }) = course else {
        return false;
    };
    let ends = [past.low, past.middle, past.high].map(|v| kind.unit() * format::float(v));
    let from = pos2(rect.left() + START + SIDE, at.y);
    let to = rect.right_center();
    for (at, value) in [(from, ends[0]), (to, ends[2])] {
        let font = theme::regular(SMALL);
        text::paint_number(ui, at, right, &past::short(value), font, theme::muted());
    }
    let line = Rect::from_x_y_ranges(from.x + GAP..=to.x - SIDE - GAP, at.y - 1.5..=at.y + 1.5);
    let now = match kind.value(f) {
        Value::Known(now) => Some(kind.unit() * format::float(now)),
        _ => None,
    };
    past::place(ui.painter(), line, ends, now);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// What it was on every day that can be computed.
pub(super) fn way(ui: &mut Ui, f: &Fundamentals, kind: Kind, course: &Course, rect: Rect) {
    let past = &course.past;
    let note = match kind.value(f) {
        Value::Known(_) => trf!(
            "지금보다 낮았던 날 {}",
            "Lower than now on {} of days",
            share(past.rank)
        ),
        Value::Word(word, _) => {
            let is = format::particle(word, "이라", "라");
            let lower = word.to_lowercase();
            trf!("지금은 {word}{is} 값이 없습니다", "No value now: {lower}")
        }
        Value::Unknown => tr!("지금 값은 알 수 없습니다", "The value now is unknown").into(),
    };
    let line = past::Past {
        name: kind.name(),
        values: &course.values,
        ends: course.ends,
        middle: kind.unit() * format::float(past.middle),
        note: &note,
        gap: &|day| why_gap(f, kind, day),
        write: &|value| {
            let value = Decimal::from_f64_retain(value / kind.unit()).unwrap_or_default();
            kind.text(f.currency, value.round_dp(4))
        },
    };
    past::past(ui, ui.id().with(("way", &f.symbol)), rect, &line);
}

fn share(rank: Decimal) -> String {
    format!("{:.0}%", 100.0 * format::float(rank))
}

/// Why there was no value on a day. One of the last two reports before it counted then.
fn why_gap(f: &Fundamentals, kind: Kind, day: NaiveDate) -> &'static str {
    let (part, word): (fn(&Basis) -> Option<Decimal>, _) = match kind {
        Kind::Per => (|basis| basis.net_income, tr!("적자", "Loss")),
        Kind::Pbr => (|basis| basis.equity, tr!("자본잠식", "Negative equity")),
        Kind::EvEbitda => (|basis| basis.ebitda, tr!("적자", "Loss")),
        Kind::Dividend => (|basis| basis.dividends, tr!("배당 없음", "No dividend")),
        _ => (|_| None, ""),
    };
    let before = f.history.iter().rev().filter(|basis| basis.end < day);
    let is_below = |basis: &Basis| part(basis).is_some_and(|value| value <= Decimal::ZERO);
    match before.take(2).any(is_below) {
        true => word,
        false => tr!("값 없음", "No value"),
    }
}

// --- What it earns, owes and gives back ---------------------------------------

/// A name at the start of a line.
/// A name where there is little room beside the values. Only English ones are too long.
fn short_name(name: &str) -> &str {
    match name {
        "Dividend yield" => "Div. yield",
        "Operating income" => "Op. income",
        name => name,
    }
}

fn paint_name(ui: &Ui, rect: Rect, name: &str) -> Rect {
    let font = theme::regular(NAME);
    let left = Align2::LEFT_CENTER;
    text::paint(ui, rect.left_center(), left, name, font, theme::muted())
}

/// The place of a value that is still on its way, as the `i`th one of several.
fn paint_waiting(ui: &Ui, rect: Rect, i: usize) {
    let width = 44.0 + ((i * 17) % 26) as f32;
    skeleton(ui, rect.right_center() - vec2(width, 0.0), width, 11.0);
}

/// A figure with its value at the other end of the line, and the years before as small columns.
pub(super) fn row(ui: &mut Ui, symbol: &Symbol, known: Option<&Fundamentals>, kind: Kind) {
    /// What values take that have such columns in front of them.
    const SHORT: f32 = 66.0;
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let Some(f) = known else {
        paint_name(ui, rect, kind.name());
        paint_waiting(ui, rect, kind as usize);
        return;
    };
    let text = text_of(f, kind);
    let name = format!("{} {}", kind.name(), spoken(&text));
    let info = || WidgetInfo::labeled(WidgetType::Label, true, &name);
    let response = place(ui, ("figure", symbol, kind), rect, read(), info);
    menus::explain_beside(&response, |ui| explain(ui, f, kind, None));
    let name = paint_name(ui, rect, kind.name());
    let years = kind.years(f);
    let heights: Vec<_> = years.iter().map(|(_, v)| v.map(format::float)).collect();
    let right = rect.right_center();
    let room = match years.is_empty() {
        true => rect.right() - name.right() - ROOM,
        false => SHORT,
    };
    bars::marks(ui.painter(), right - vec2(SHORT + ROOM, 0.0), &heights);
    let galley = text::fitted_number(ui, &text, theme::semibold, VALUE, 10.0, room);
    text::put(
        ui.painter(),
        right,
        Align2::RIGHT_CENTER,
        galley,
        color_of(&text),
    );
}

/// How sales and earnings grow: in the last quarter, in the last business year, and on average.
fn growth(ui: &mut Ui, symbol: &Symbol, known: Option<&Fundamentals>) {
    const HEAD: f32 = 20.0;
    /// What the names take, and the most that a value does.
    const FRONT: f32 = 66.0;
    const WIDEST: f32 = 98.0;
    ui.add_space(BETWEEN);
    page::section(ui, tr!("성장", "Growth"), |_| {});
    let size = vec2(ui.available_width(), ROW);
    let Some(f) = known else {
        for (i, growth) in GROWTH.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            paint_name(ui, rect, short_name(&growth.name));
            paint_waiting(ui, rect, i);
        }
        return;
    };
    let all = GROWTH.map(|growth| Steps::of(growth, f));
    let columns = Steps::columns(&all);
    let (head, _) = ui.allocate_exact_size(vec2(size.x, HEAD), Sense::hover());
    let width = ((head.width() - FRONT) / 3.0).min(WIDEST);
    let right = |i: usize| head.right() - (columns.len() - 1 - i) as f32 * width;
    let anchor = Align2::RIGHT_CENTER;
    for (i, (_, name)) in columns.iter().enumerate() {
        let at = pos2(right(i), head.center().y);
        text::paint_number(ui, at, anchor, name, theme::regular(SMALL), theme::muted());
    }
    for (growth, steps) in GROWTH.iter().zip(&all) {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let texts = columns.iter().map(|(column, _)| {
            let text = steps.get(*column).and_then(Step::text);
            text.unwrap_or(format::UNKNOWN.into())
        });
        let texts: Vec<String> = texts.collect();
        let info = || {
            let all = columns.iter().zip(&texts);
            let all = all.map(|((_, name), text)| format!("{name} {}", spoken(text)));
            let all = all.collect::<Vec<_>>().join(", ");
            let text = trf!("{} 성장 {all}", "{} growth: {all}", growth.name);
            WidgetInfo::labeled(WidgetType::Label, true, text)
        };
        let response = place(
            ui,
            ("growth", symbol, growth.name.get()),
            rect,
            read(),
            info,
        );
        menus::explain_beside(&response, |ui| explain_growth(ui, f, *growth, steps));
        let name = paint_name(ui, rect, short_name(&growth.name));
        for (i, text) in texts.iter().enumerate() {
            let at = pos2(right(i), rect.center().y);
            let room = (width - 8.0).min(at.x - name.right() - 8.0);
            let galley = text::fitted_number(ui, text, theme::semibold, VALUE, 10.0, room);
            text::put(ui.painter(), at, anchor, galley, color_of(text));
        }
    }
}

/// How one thing has grown in three ways.
struct Steps {
    quarter: Option<Step>,
    year: Option<Step>,
    years: Option<(Step, usize)>,
}

#[derive(Clone, Copy)]
enum Column {
    Quarter,
    Year,
    Years,
}

impl Steps {
    fn of(growth: Growth, f: &Fundamentals) -> Self {
        Self {
            quarter: growth.quarter(f),
            year: growth.year(f),
            years: growth.years(f),
        }
    }

    fn get(&self, column: Column) -> Option<&Step> {
        match column {
            Column::Quarter => self.quarter.as_ref(),
            Column::Year => self.year.as_ref(),
            Column::Years => self.years.as_ref().map(|(step, _)| step),
        }
    }

    /// What is known for at least one of them, and its name. Korean reports have no quarters of
    /// the year before, and a column without a value would only take room.
    fn columns(all: &[Self]) -> Vec<(Column, String)> {
        let has = |column| {
            let mut texts = all.iter().filter_map(|steps| steps.get(column)?.text());
            texts.next().is_some()
        };
        let mut columns = Vec::new();
        if has(Column::Quarter) {
            columns.push((Column::Quarter, tr!("최근 분기", "Last qtr").to_owned()));
        }
        columns.push((Column::Year, tr!("최근 연도", "Last FY").to_owned()));
        let years = all.iter().find_map(|steps| Some(steps.years.as_ref()?.1));
        if let Some(years) = years.filter(|_| has(Column::Years)) {
            columns.push((Column::Years, trf!("{years}년 연평균", "{years}-yr avg")));
        }
        columns
    }
}

// --- What a figure means ------------------------------------------------------

/// For what can only be read, also with the keyboard.
pub(super) fn read() -> Sense {
    Sense::focusable_noninteractive() | Sense::hover()
}

/// The place of a figure. It lights up, and says more under the pointer or with the focus. Who
/// looks for it gets there by the same `id`.
pub(super) fn place(
    ui: &mut Ui,
    id: impl Hash,
    rect: Rect,
    sense: Sense,
    info: impl Fn() -> WidgetInfo,
) -> Response {
    let lit = rect.expand2(vec2(ROOM, -0.5));
    let response = ui.interact(lit, ui.id().with(&id), sense);
    response.widget_info(info);
    let shown = spot::here(ui, spot::name(&id), rect, With::Nothing);
    let mut touch = Touch::of(ui, &response);
    touch.hover = touch.hover.max(shown);
    let round = CornerRadius::from(theme::RADIUS);
    ui.painter().rect_filled(lit, round, touch.light());
    spot::bar(ui, rect, shown);
    focus_ring(ui, &response, lit.shrink(1.0), theme::RADIUS);
    response
}

/// A name with its value at the other end of the line, which says what it means.
pub(super) fn fact(ui: &mut Ui, height: f32, name: &str, value: Option<String>, what: &str) {
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let value = value.as_deref().unwrap_or(format::UNKNOWN);
    let said = format!("{name} {}", spoken(value));
    let info = || WidgetInfo::labeled(WidgetType::Label, true, &said);
    let response = place(ui, ("fact", name), rect, read(), info);
    menus::explain_beside(&response, |ui| {
        text::paragraph(ui, what, 13.5, theme::text());
    });
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let font = theme::regular(14.5);
    text::paint(ui, rect.left_center(), left, name, font, theme::muted());
    let font = theme::semibold(15.0);
    let at = rect.right_center();
    text::paint_number(ui, at, right, value, font, color_of(value));
}

pub(super) fn text_of(f: &Fundamentals, kind: Kind) -> String {
    match kind.value(f) {
        Value::Known(value) => kind.text(f.currency, value),
        Value::Word(word, _) => word.into(),
        Value::Unknown => format::UNKNOWN.into(),
    }
}

fn color_of(text: &str) -> Color32 {
    match text {
        format::UNKNOWN => theme::muted(),
        _ => theme::text(),
    }
}

/// A name of something in a sentence, where an English one has no capital.
fn in_sentence(name: &str) -> String {
    match is_english() {
        true => name.to_lowercase(),
        false => name.into(),
    }
}

/// What screen readers say.
fn spoken(text: &str) -> &str {
    match text {
        format::UNKNOWN => tr!("알 수 없음", "Unknown"),
        text => text,
    }
}

/// The first line of an explanation.
fn heading(ui: &mut Ui, name: &str, value: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let font = || theme::semibold(15.0);
    text::paint(ui, rect.left_center(), left, name, font(), theme::text());
    let at = rect.right_center();
    text::paint_number(ui, at, right, value, font(), color_of(value));
}

pub(super) fn explain(ui: &mut Ui, f: &Fundamentals, kind: Kind, course: Option<&Course>) {
    /// The values of all years.
    const YEARS: f32 = 78.0;
    let about = kind.about(f);
    heading(ui, kind.name(), &text_of(f, kind));
    text::paragraph(ui, about.what, 13.5, theme::text());
    let value = kind.value(f);
    let why = match &value {
        Value::Known(_) => None,
        Value::Word(_, why) => Some(why.clone()),
        Value::Unknown => Some(kind.why_unknown(f)),
    };
    if let Some(why) = why {
        text::paragraph(ui, &why, 13.0, theme::text());
    }
    let years = kind.years(f);
    if let Some(course) = course {
        before(ui, kind, course, matches!(value, Value::Known(_)));
    } else if !years.is_empty() {
        let size = vec2(ui.available_width(), YEARS);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        bars::years(ui, rect, &years, kind.is_percent());
    } else if let Value::Known(value) = value {
        scale(ui, kind, value);
    }
    text::paragraph(ui, &about.from, 13.0, theme::muted());
    text::paragraph(ui, about.how, 13.0, theme::muted());
}

/// Where a multiple is among those of earlier days.
fn before(ui: &mut Ui, kind: Kind, course: &Course, has_now: bool) {
    let past = &course.past;
    let values = [past.low, past.middle, past.high];
    let [low, middle, high] = values.map(|value| {
        let value = past::short(kind.unit() * format::float(value));
        format!(
            "{value}{}",
            if kind.is_percent() {
                "%"
            } else {
                tr!("배", "x")
            }
        )
    });
    let from = format::short_day(past.from);
    let mut text = trf!(
        "{from}부터 최저 {low}, 중간 {middle}, 최고 {high}입니다.",
        "Since {from}: low {low}, median {middle}, high {high}."
    );
    if has_now {
        text += &trf!(
            " 지금보다 낮았던 날은 {}입니다.",
            " It was lower than now on {} of days.",
            share(past.rank)
        );
    }
    text::paragraph(ui, &text, 13.0, theme::text());
    let how = tr!(
        "지난 값은 그날의 주가와 그때까지 나온 실적으로 계산했습니다.",
        "Past values use the price of each day and the results published by then."
    );
    text::paragraph(ui, how, 13.0, theme::muted());
}

fn explain_growth(ui: &mut Ui, f: &Fundamentals, growth: Growth, steps: &Steps) {
    heading(ui, &trf!("{} 성장", "{} growth", growth.name), "");
    let subject = format::particle(&growth.name, "이", "가");
    let what = trf!(
        "{}{subject} 얼마나 늘거나 줄었는지 나타냅니다.",
        "How much {} has risen or fallen.",
        in_sentence(&growth.name)
    );
    text::paragraph(ui, &what, 13.5, theme::text());
    let years = steps.years.as_ref();
    let average = years.map_or(tr!("연평균", "Yearly average").into(), |(_, years)| {
        trf!("{years}년 연평균", "{years}-year average")
    });
    let all = [
        (
            tr!("최근 분기", "Last quarter"),
            steps.get(Column::Quarter),
            tr!(
                "1년 전 같은 분기의 실적이 없습니다.",
                "there are no results for the same quarter a year ago."
            ),
        ),
        (
            tr!("최근 연도", "Last fiscal year"),
            steps.get(Column::Year),
            tr!(
                "두 사업연도의 실적이 있어야 합니다.",
                "results of two fiscal years are needed."
            ),
        ),
        (
            &*average,
            steps.get(Column::Years),
            tr!(
                "세 사업연도의 실적이 있어야 합니다.",
                "results of three fiscal years are needed."
            ),
        ),
    ];
    let sum = |value: Option<Decimal>| {
        value.map_or(tr!("알 수 없음", "Unknown").into(), |v| {
            format::amount(f.currency, v)
        })
    };
    for (name, step, why) in all {
        let Some(step) = step else {
            text::paragraph(ui, &format!("{name}: {why}"), 13.0, theme::muted());
            continue;
        };
        let rate = step
            .text()
            .unwrap_or(tr!("계산할 수 없음", "can't be calculated").into());
        text::paragraph(ui, &format!("{name} {rate}"), 13.0, theme::text());
        ui.add_space(-4.0);
        let text = format!("{}, {} → {}", step.time, sum(step.before), sum(step.now));
        text::paragraph(ui, &text, 13.0, theme::muted());
    }
    let how = tr!(
        "분기는 1년 전 같은 분기와 견줍니다. 계절에 따라 달라지는 회사가 많기 때문입니다.",
        "Quarters are compared with the same quarter a year ago, as many businesses are seasonal."
    );
    text::paragraph(ui, how, 13.0, theme::muted());
}

/// Where a value is between the ends of a scale that is the same for all stocks.
fn scale(ui: &mut Ui, kind: Kind, value: Decimal) {
    let Some([low, high]) = kind.scale() else {
        return;
    };
    let unit = match kind {
        _ if kind.is_percent() => "%",
        Kind::Peg => "",
        _ => tr!("배", "x"),
    };
    let end = |value: i64| {
        let sign = if value < 0 { format::MINUS } else { "" };
        format!("{sign}{}{unit}", value.abs())
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let font = || theme::regular(SMALL);
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let at = rect.left_center();
    let start = text::paint(ui, at, left, &end(low), font(), theme::muted());
    let at = rect.right_center();
    let stop = text::paint(ui, at, right, &end(high), font(), theme::muted());
    let y = rect.center().y;
    let line = Rect::from_x_y_ranges(start.right() + 10.0..=stop.left() - 10.0, y - 2.0..=y + 2.0);
    let round = CornerRadius::from(2.0);
    let value = format::float(value) * if kind.is_percent() { 100.0 } else { 1.0 };
    let share = ((value - low as f64) / (high - low) as f64) as f32;
    if low >= 0 {
        bars::place_on_scale(ui, line, share);
        return;
    }
    // From the middle to either side.
    let painter = ui.painter();
    painter.rect_filled(line, round, theme::track());
    let middle = line.center().x;
    let x = line.left() + line.width() * share.clamp(0.0, 1.0);
    let bar = Rect::from_x_y_ranges(middle.min(x)..=middle.max(x), line.y_range());
    painter.rect_filled(bar, round, theme::data());
    let zero = Rect::from_center_size(pos2(middle, y), vec2(1.5, 9.0));
    painter.rect_filled(zero, 0.0, theme::data());
}

#[cfg(test)]
mod tests {
    use vs_core::chrono::Days;
    use vs_core::rust_decimal::dec;
    use vs_core::sample;

    use super::*;

    #[test]
    fn a_gap_says_what_was_there_instead() {
        let mut f = sample::fundamentals(&Symbol::new("AAPL")).unwrap();
        let last = f.history.len() - 1;
        let day = f.history[last].end + Days::new(60);
        assert_eq!(why_gap(&f, Kind::Per, day), "값 없음");
        f.history[last].net_income = Some(dec!(-5));
        f.history[last].equity = Some(dec!(-5));
        assert_eq!(why_gap(&f, Kind::Per, day), "적자");
        assert_eq!(why_gap(&f, Kind::Pbr, day), "자본잠식");
        assert_eq!(why_gap(&f, Kind::Psr, day), "값 없음");
        // Long before that nobody knew it.
        assert_eq!(why_gap(&f, Kind::Per, f.history[1].end), "값 없음");
    }

    #[test]
    fn a_way_to_grow_that_nobody_knows_has_no_column() {
        let mut f = sample::fundamentals(&Symbol::new("AAPL")).unwrap();
        let names = |f: &Fundamentals| {
            let columns = Steps::columns(&GROWTH.map(|growth| Steps::of(growth, f)));
            columns
                .into_iter()
                .map(|(_, name)| name)
                .collect::<Vec<_>>()
        };
        let years = f.years.len() - 1;
        let average = format!("{years}년 연평균");
        assert_eq!(names(&f), ["최근 분기", "최근 연도", &average]);
        // As in Korea, where only the quarters of this year are known.
        f.quarters.drain(..f.quarters.len() - 3);
        assert_eq!(names(&f), ["최근 연도", &average]);
        f.years.drain(..years - 1);
        assert_eq!(names(&f), ["최근 연도"]);
    }
}
