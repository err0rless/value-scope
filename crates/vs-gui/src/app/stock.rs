//! Everything about one stock, understandable at a glance: what it costs, how it got there,
//! what the company earns, what it has announced, and the panel that makes orders.

use std::collections::HashMap;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Layout, Rangef, Rect, Sense, Ui, UiBuilder, WidgetInfo,
    WidgetType, pos2, vec2,
};
use vs_core::chrono::Datelike;
use vs_core::{
    AiJob, AiTask, Command, Country, Currency, Decimal, Figures, Flow, Interval, MarketHours, News,
    OrderPrice, Origin, Quote, RuleState, Session, Side, Store, Symbol, TradeMode, Trigger,
};

use super::ai::{self, Ask, Place};
use super::order::{self, session_name};
use super::{Act, Cx, figures, news, timeline};
use crate::chart::bars::{self, Figure};
use crate::chart::candles::{self, Chart, Line, Mark, Subject};
use crate::format;
use crate::theme;
use crate::ui::chrome;
use crate::ui::icons::Icon;
use crate::ui::inside;
use crate::ui::page::{self, GAP, INSET};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Emphasis, Trend, icon_button, paint_change, paint_fitted_change, sample_tag,
    segmented, tinted_icon_button, toggle, whole_on_hover,
};

const HEADER: f32 = 84.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum By {
    #[default]
    Quarters,
    Years,
}

#[derive(Default)]
pub(super) struct State {
    /// What the user reads about a stock in the place of its filings.
    reading: HashMap<Symbol, AiTask>,
    /// Something to read that has just been opened, and may be out of sight.
    is_opened: bool,
    chart: Chart,
    /// The chart takes the whole page.
    is_large: bool,
    by: By,
    timeline: timeline::Shown,
    /// Candles that the engine has been asked for.
    asked: Option<(Symbol, Interval)>,
}

impl State {
    /// For another stock. What the user wants to see of it stays.
    pub fn start_over(&mut self) {
        self.timeline = timeline::Shown::default();
        self.asked = None;
    }

    pub fn read(&mut self, symbol: Symbol, task: AiTask) {
        self.reading.insert(symbol, task);
        self.is_opened = true;
    }

    pub fn reads(&self, symbol: &Symbol, task: &AiTask) -> bool {
        self.reading.get(symbol) == Some(task)
    }

    /// The answer that is shown. If it was canceled the filings are back.
    fn answer<'a>(&self, store: &'a Store, symbol: &Symbol) -> Option<&'a AiJob> {
        let task = self.reading.get(symbol).filter(|_| ai::is_on(store))?;
        ai::find(store, task)
    }
}

/// Where a page and the order panel next to it are.
pub(super) struct Places {
    /// Where the page scrolls.
    pub area: Rect,
    /// The left and right edge of its contents.
    pub column: Rangef,
    pub panel: Rect,
}

/// The same for every page with the panel. In very wide windows both stay together in the
/// middle, so the panel is never far away from what it is about.
pub(super) fn places(window: Rect) -> Places {
    const WIDEST: f32 = 1680.0;
    let room = window.width() - page::EDGE - GAP - order::WIDTH - chrome::GAP;
    let width = room.min(WIDEST);
    let left = window.left() + page::EDGE + ((room - width) / 2.0).round();
    let column = Rangef::new(left, left + width);
    let panel = Rect::from_min_max(
        pos2(column.max + GAP, window.top() + 16.0),
        pos2(
            column.max + GAP + order::WIDTH,
            window.bottom() - chrome::COVERED,
        ),
    );
    let area = window
        .with_min_x(window.left() + page::EDGE)
        .with_max_x(column.max);
    Places {
        area,
        column,
        panel,
    }
}

pub(super) fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    order: &mut order::State,
    symbol: Option<&Symbol>,
    window: Rect,
) {
    let Some(symbol) = symbol else {
        let room = window.with_max_y(window.bottom() - chrome::COVERED);
        let builder = UiBuilder::new().max_rect(room);
        ui.scope_builder(builder, |ui| {
            let text = "살펴볼 종목을 찾아 주세요.";
            if page::empty(ui, room.height(), Icon::Stock, text, Some("종목 찾기")) {
                cx.act(Act::Search);
            }
        });
        return;
    };
    let Places {
        area,
        column,
        panel,
    } = places(window);
    page::scroll(ui, ("stock", symbol), area, column, |ui| {
        contents(ui, cx, state, symbol, window);
    });
    order::panel(ui, cx, order, Some(symbol), panel, false);
}

fn contents(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol, window: Rect) {
    /// From here on filings have a column of their own.
    const WIDE: f32 = 880.0;
    let width = ui.available_width();
    let is_wide = width >= WIDE && !state.is_large;
    header(ui, cx, symbol);
    // What the page has above the bar at the bottom.
    let room = window.height() - 16.0 - HEADER - GAP - chrome::COVERED;
    let today = cx.now.date_naive();
    if state.is_large {
        chart(ui, cx, state, symbol, room.max(300.0));
        figures_tray(ui, cx, state, symbol);
    } else {
        let height = (room - GAP - figures::HEIGHT).clamp(272.0, 620.0).round();
        if is_wide {
            let side = (width * 0.36).clamp(330.0, 460.0).round();
            page::columns(ui, &[width - side - GAP, side], |columns| {
                let [main, side] = columns else { return };
                chart(main, cx, state, symbol, height);
                figures_tray(main, cx, state, symbol);
                let whole = height + GAP + figures::HEIGHT;
                filings(side, cx, state, symbol, whole);
            });
        } else {
            timeline::alert(ui, cx.store, symbol, today);
            chart(ui, cx, state, symbol, height);
            figures_tray(ui, cx, state, symbol);
        }
    }
    if !is_wide {
        filings(ui, cx, state, symbol, 420.0);
    }
    results(ui, cx, state, symbol);
    // Only Korea tells who buys. The news take the room otherwise.
    let flows = cx.store.flows.get(symbol).filter(|f| !f.is_empty());
    match flows {
        Some(flows) if symbol.country() == Country::Kr => {
            let side = if is_wide {
                (width * 0.36).clamp(330.0, 460.0).round()
            } else {
                (width * 0.46).round()
            };
            page::columns(ui, &[width - side - GAP, side], |columns| {
                let [main, side] = columns else { return };
                let quote = cx.store.quotes.get(symbol);
                let is_sample = quote.is_some_and(|q| q.origin == Origin::Sample);
                stock_news(main, cx, symbol, Some(FLOWS));
                self::flows(side, flows, is_sample);
            });
        }
        _ => stock_news(ui, cx, symbol, None),
    }
}

fn figures_tray(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol) {
    let store = cx.store;
    figures::show(ui, symbol, store.fundamentals.get(symbol), |ui| {
        if !ai::is_on(store) {
            return;
        }
        let task = AiTask::Company(symbol.clone());
        let is_open = state.reads(symbol, &task) && state.answer(store, symbol).is_some();
        let ask = Ask {
            text: "AI 정리",
            name: "AI로 이 회사 정리",
            task: task.clone(),
            is_open,
            is_plain: false,
        };
        if !ask.show(ui, cx) {
            return;
        }
        if is_open {
            state.reading.remove(symbol);
        } else {
            state.read(symbol.clone(), task);
        }
    });
}

/// The filings, or what the assistant has written about one of them or about the company.
fn filings(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol, height: f32) {
    let Some(job) = state.answer(cx.store, symbol) else {
        if let Some(task) = timeline::show(ui, cx, symbol, &mut state.timeline, height) {
            state.read(symbol.clone(), task);
        }
        return;
    };
    let top = ui.cursor().min;
    if std::mem::take(&mut state.is_opened) {
        // All of it, above the bar at the bottom of the window.
        let size = vec2(ui.available_width(), height + chrome::COVERED);
        ui.scroll_to_rect(Rect::from_min_size(top, size), None);
    }
    let is_left = match &job.task {
        AiTask::Filing(_, id) => timeline::summary(ui, cx, symbol, id, job, height),
        _ => {
            let figures = cx.store.fundamentals.get(symbol);
            let is_sample =
                figures.is_some_and(|f| matches!(f, Ok(f) if f.origin == Origin::Sample));
            let place = Place {
                title: "AI 정리",
                leave: "정리 닫고 공시 보기",
                is_sample,
                height: Some(height),
                ..Place::default()
            };
            ai::tray(ui, cx, job, &place)
        }
    };
    if is_left {
        state.reading.remove(symbol);
    }
}

// --- What it costs ------------------------------------------------------------

/// One tray, with the price on the left and what else matters about it on the right.
fn header(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol) {
    let store = cx.store;
    let size = vec2(ui.available_width(), HEADER);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().add(page::tray_shape(rect));
    let facts = (rect.width() * 0.52).clamp(304.0, 560.0);
    let left = rect.with_max_x(rect.right() - facts - INSET);
    // The star itself stands in line with the price, not the surface around it.
    let first = left
        .with_min_x(left.left() + INSET - 8.0)
        .with_max_y(left.top() + 46.0);
    name(ui, cx, symbol, first);
    let second = left
        .with_min_x(left.left() + INSET)
        .with_min_y(left.top() + 38.0);
    price(
        ui,
        store,
        symbol,
        second.with_max_y(second.top() + 42.0),
        cx.now,
    );
    self::facts(ui, store, symbol, rect.with_min_x(rect.right() - facts));
}

fn name(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, rect: Rect) {
    let store = cx.store;
    let layout = Layout::left_to_right(Align::Center);
    inside(ui, "name", rect, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let is_watched = store.is_watched(symbol);
        let (icon, label, color) = if is_watched {
            (Icon::StarFilled, "관심 종목에서 빼기", theme::TEXT)
        } else {
            (Icon::Star, "관심 종목에 넣기", theme::MUTED)
        };
        if tinted_icon_button(ui, icon, label, true, color).clicked() {
            cx.send(Command::Watch(symbol.clone(), !is_watched));
        }
        let title = store.name(symbol);
        let market = store.stocks.get(symbol).map(|s| s.market.as_str());
        let about = match market {
            Some(market) if !market.is_empty() => format!("{symbol} · {market}"),
            // Nothing else is known yet.
            _ if title == symbol.as_str() => String::new(),
            _ => symbol.to_string(),
        };
        let about = text::line(ui, &about, theme::regular(13.0));
        let quote = store.quotes.get(symbol);
        let is_sample = quote.is_some_and(|q| q.origin == Origin::Sample);
        let mark = if is_sample { 46.0 } else { 0.0 };
        let room = ui.available_width() - about.size().x - mark - 12.0;
        let galley = text::elided(ui, title, theme::semibold(22.0), room.max(60.0));
        let is_cut = galley.elided;
        let (place, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title));
        ui.painter().galley(place.min, galley, theme::TEXT);
        whole_on_hover(response, is_cut, title);
        let (place, _) = ui.allocate_exact_size(about.size(), Sense::hover());
        let at = place.min + vec2(0.0, 2.0);
        ui.painter().galley(at, about, theme::MUTED);
        if is_sample {
            sample_tag(ui);
        }
    });
}

fn price(ui: &mut Ui, store: &Store, symbol: &Symbol, rect: Rect, now: vs_core::Time) {
    let currency = symbol.country().currency();
    let left = Align2::LEFT_CENTER;
    let middle = rect.center().y;
    let Some(quote) = store.quotes.get(symbol) else {
        let text = "시세를 기다리고 있습니다.";
        let font = theme::regular(14.0);
        text::paint(ui, rect.left_center(), left, text, font, theme::MUTED);
        return;
    };
    let text = format::money(currency, quote.price);
    let room = rect.width() * 0.5;
    let number = text::fitted_number(ui, &text, theme::semibold, 31.0, 17.0, room);
    let end = text::put(ui.painter(), rect.left_center(), left, number, theme::TEXT);
    let x = end.right() + 14.0;
    let room = rect.right() - x;
    let change = quote.change().zip(quote.change_rate());
    let change = change.map(|(change, rate)| {
        let change = format::change(currency, change, quote.price);
        let text = format!("{change} ({})", format::signed_percent(rate));
        (text, Trend::of(rate.round_dp(4)))
    });
    // Alone the time stands in the middle next to the price.
    let second = match &change {
        Some((text, trend)) => {
            let at = pos2(x, middle - 9.0);
            paint_fitted_change(ui, at, left, text, *trend, [14.5, 10.0], room);
            middle + 10.5
        }
        None => middle,
    };
    let when = when(store, symbol, quote, now);
    let font = theme::regular(12.5);
    text::paint_elided(ui, pos2(x, second), room, &when, font, theme::MUTED);
    let response = ui.interact(rect, ui.id().with("price"), Sense::hover());
    response.widget_info(|| {
        let change = change.as_ref();
        let change = change.map_or(String::new(), |(text, _)| format!(", {text}"));
        WidgetInfo::labeled(WidgetType::Label, true, format!("현재가 {text}{change}"))
    });
}

/// The session of the market, and the time of the price in Korea.
fn when(store: &Store, symbol: &Symbol, quote: &Quote, now: vs_core::Time) -> String {
    let hours = store.hours.iter().find(|h| h.country == symbol.country());
    let session = hours.map(|hours| session_text(hours, now));
    let time = quote.at.map(|at| {
        if (now - at).num_minutes() < 1 {
            "방금".to_owned()
        } else if at.date_naive() == now.date_naive() {
            format!("{} 기준", format::clock(at))
        } else {
            let day = format::day(now.date_naive(), at.date_naive());
            format!("{day} {} 기준", format::clock(at))
        }
    });
    let parts = [session, time].into_iter().flatten();
    parts.collect::<Vec<_>>().join(" · ")
}

/// `정규장 06:00까지`, `장 마감, 18:00 프리마켓`. All times are Korean.
pub(super) fn session_text(hours: &MarketHours, now: vs_core::Time) -> String {
    let name = session_name(hours.session);
    let Some(until) = hours.until else {
        return name.into();
    };
    let until = until.with_timezone(now.offset());
    let day = match (until.date_naive() - now.date_naive()).num_days() {
        0 => String::new(),
        // Nobody calls five in the morning another day.
        1 if until.signed_duration_since(now).num_hours() < 12 => String::new(),
        1 => "내일 ".into(),
        _ => format!("{} ", format::day(now.date_naive(), until.date_naive())),
    };
    let time = format::clock(until);
    match hours.session {
        Session::Closed => format!("{name} · {day}{time}에 열림"),
        _ => format!("{name} {day}{time}까지"),
    }
}

/// What the user owns of it, where the price is in its range, and how much is traded.
fn facts(ui: &mut Ui, store: &Store, symbol: &Symbol, rect: Rect) {
    let currency = symbol.country().currency();
    let inner = rect.shrink2(vec2(INSET, 0.0));
    let held = store
        .portfolio()
        .and_then(|p| p.holdings.iter().find(|h| h.symbol == *symbol));
    let is_paper = store
        .portfolio()
        .is_some_and(|p| p.mode == TradeMode::Paper && p.origin == Origin::Live);
    let count = if inner.width() > 440.0 { 3 } else { 2 };
    let cell = |i: usize| {
        let width = (inner.width() - (count - 1) as f32 * 26.0) / count as f32;
        let left = inner.left() + i as f32 * (width + 26.0);
        Rect::from_x_y_ranges(left..=left + width, inner.y_range())
    };
    for i in 0..count {
        let x = cell(i).left() - 13.0;
        let line = Rect::from_x_y_ranges(x..=x + 1.0, inner.top() + 16.0..=inner.bottom() - 16.0);
        ui.painter().rect_filled(line, 0.0, theme::LINE);
    }
    let mut next = 0;
    let mut place = || {
        next += 1;
        cell(next - 1)
    };
    if let Some(h) = held {
        let title = if is_paper {
            "모의 보유"
        } else {
            "내 보유"
        };
        let profit = format!(
            "{} ({})",
            format::signed_sum(currency, h.profit),
            format::signed_percent(h.profit_rate)
        );
        let trend = Trend::of(h.profit_rate.round_dp(4));
        let sub = (profit, Some(trend));
        let value = format!(
            "{} · {}",
            format::shares(h.quantity),
            format::sum(currency, h.value)
        );
        fact(ui, place(), title, &value, &sub);
    }
    range(ui, store, symbol, place());
    if next_is_free(held.is_some(), count) {
        traded(ui, store, symbol, place());
    }
    if held.is_none() && count == 3 {
        let cash = store.portfolio_of(store.mode).map(|p| match currency {
            Currency::Krw => p.cash.krw,
            Currency::Usd => p.cash.usd,
        });
        let value = cash.map_or(format::UNKNOWN.into(), |c| format::sum(currency, c));
        let sub = ("보유하지 않은 종목".into(), None);
        fact(ui, place(), "주문 가능", &value, &sub);
    }
}

/// Whether there is a place left after the first ones.
fn next_is_free(is_held: bool, count: usize) -> bool {
    usize::from(is_held) + 1 < count
}

fn fact(ui: &Ui, rect: Rect, title: &str, value: &str, (sub, trend): &(String, Option<Trend>)) {
    let left = Align2::LEFT_CENTER;
    let at = |y: f32| pos2(rect.left(), rect.top() + y);
    let font = theme::regular(12.5);
    text::paint(ui, at(20.0), left, title, font, theme::QUIET);
    let galley = text::fitted_number(ui, value, theme::semibold, 14.5, 10.0, rect.width());
    text::put(ui.painter(), at(42.0), left, galley, theme::TEXT);
    match trend {
        Some(trend) => {
            paint_fitted_change(ui, at(63.0), left, sub, *trend, [12.5, 9.5], rect.width());
        }
        None => {
            let font = theme::regular(12.5);
            text::paint_elided(ui, at(63.0), rect.width(), sub, font, theme::MUTED);
        }
    }
}

/// The lowest and the highest price of the candles that are known, and where it is now.
fn range(ui: &Ui, store: &Store, symbol: &Symbol, rect: Rect) {
    let currency = symbol.country().currency();
    let key = (symbol.clone(), Interval::Day);
    let candles = store.candles.get(&key).map_or(&[][..], |(c, _)| c);
    let low = candles.iter().map(|c| c.low).min();
    let high = candles.iter().map(|c| c.high).max();
    let title = match candles.len() {
        // A year has about 250 trading days.
        245.. => "52주 범위".into(),
        0 => "가격 범위".into(),
        days => format!("{days}일 범위"),
    };
    let (Some(low), Some(high)) = (low, high) else {
        let value = format::UNKNOWN;
        fact(
            ui,
            rect,
            &title,
            value,
            &("일봉이 아직 없습니다".into(), None),
        );
        return;
    };
    let left = Align2::LEFT_CENTER;
    let at = |y: f32| pos2(rect.left(), rect.top() + y);
    let font = theme::regular(12.5);
    text::paint(ui, at(20.0), left, &title, font, theme::QUIET);
    let line = Rect::from_x_y_ranges(rect.x_range(), rect.top() + 40.0..=rect.top() + 44.0);
    let painter = ui.painter();
    painter.rect_filled(line, CornerRadius::from(2.0), theme::TRACK);
    let now = store.quotes.get(symbol).map(|q| q.price);
    let share = now.and_then(|now| {
        let share = (now - low).checked_div(high - low)?;
        Some(format::float(share).clamp(0.0, 1.0) as f32)
    });
    if let Some(share) = share {
        let x = line.left() + 4.0 + (line.width() - 8.0) * share;
        let filled = line.with_max_x(x);
        let color = theme::DATA.gamma_multiply(0.45);
        painter.rect_filled(filled, CornerRadius::from(2.0), color);
        painter.circle_filled(pos2(x, line.center().y), 6.0, theme::TRAY);
        painter.circle_filled(pos2(x, line.center().y), 4.5, theme::KNOB);
    }
    let small = |value| {
        let text = format::money(currency, value);
        text::fitted_number(
            ui,
            &text,
            theme::regular,
            12.5,
            9.0,
            rect.width() / 2.0 - 4.0,
        )
    };
    text::put(painter, at(63.0), left, small(low), theme::MUTED);
    let at = pos2(rect.right(), rect.top() + 63.0);
    text::put(painter, at, Align2::RIGHT_CENTER, small(high), theme::MUTED);
}

fn traded(ui: &Ui, store: &Store, symbol: &Symbol, rect: Rect) {
    let currency = symbol.country().currency();
    let quote = store.quotes.get(symbol);
    let volume = quote.and_then(|q| q.volume);
    let volume = volume.map_or(format::UNKNOWN.into(), |v| {
        format!("{}주", format::count(v))
    });
    let turnover = quote.and_then(|q| q.turnover);
    let sub = turnover.map_or(String::new(), |t| {
        format!("거래대금 {}", format::amount(currency, t))
    });
    fact(ui, rect, "오늘 거래량", &volume, &(sub, None));
}

// --- The chart ----------------------------------------------------------------

fn chart(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol, height: f32) {
    const HEADING: f32 = 46.0;
    page::tray(ui, height, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADING), Sense::hover());
        let inner = rect.shrink2(vec2(INSET - 6.0, 0.0));
        let layout = Layout::left_to_right(Align::Center);
        inside(ui, "chart controls", inner, layout, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let intervals = [
                Choice::new(Interval::Day, "일봉"),
                Choice::new(Interval::Minute, "1분봉"),
            ];
            segmented(ui, &mut state.chart.interval, &intervals, 30.0, None);
            ui.add_space(8.0);
            let unit = match state.chart.interval {
                Interval::Day => "일",
                Interval::Minute => "분",
            };
            for (i, length) in candles::AVERAGES.into_iter().enumerate() {
                let is_on = state.chart.averages[i];
                let name = format!("{length}{unit} 이동평균선");
                let mark = Some(theme::AVERAGES[i].0);
                if toggle(ui, &length.to_string(), &name, is_on, mark).clicked() {
                    state.chart.averages[i] = !is_on;
                }
            }
            let end = Layout::right_to_left(Align::Center);
            ui.with_layout(end, |ui| {
                let (icon, name) = if state.is_large {
                    (Icon::Shrink, "차트 작게 보기")
                } else {
                    (Icon::Expand, "차트 크게 보기")
                };
                if icon_button(ui, icon, name, true).clicked() {
                    state.is_large = !state.is_large;
                }
            });
        });
        let size = vec2(ui.available_width(), height - HEADING);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let place = Rect::from_min_max(
            rect.min + vec2(INSET, 0.0),
            rect.max - vec2(INSET - 6.0, 8.0),
        );
        picture(ui, cx, state, symbol, place);
    });
}

fn picture(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol, rect: Rect) {
    let store = cx.store;
    let key = (symbol.clone(), state.chart.interval);
    let known = store.candles.get(&key);
    if known.is_none() && state.asked.as_ref() != Some(&key) {
        cx.send(Command::LoadCandles(key.0.clone(), key.1));
        state.asked = Some(key);
    }
    let candles = known.map_or(&[][..], |(candles, _)| candles);
    if candles.is_empty() {
        let text = match known {
            Some(_) => "이 종목의 차트 자료가 없습니다.",
            None => "차트를 기다리고 있습니다.",
        };
        inside(ui, "no chart", rect, Layout::default(), |ui| {
            page::empty(ui, rect.height(), Icon::Stock, text, None);
        });
        return;
    }
    let filings = store.filings.get(symbol).map_or(&[][..], |f| f);
    let marks: Vec<Mark> = filings
        .iter()
        .map(|f| Mark {
            date: f.date,
            text: format!("{}: {}", timeline::kind(f.kind).1, f.title),
            is_critical: f.is_critical,
        })
        .collect();
    let subject = Subject {
        symbol,
        currency: symbol.country().currency(),
        candles,
        lines: &lines(store, symbol),
        marks: &marks,
    };
    state.chart.show(ui, rect, &subject);
}

/// What the user has to do with prices of this stock.
fn lines(store: &Store, symbol: &Symbol) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut add = |price: Decimal, name: &str, color: Color32| {
        lines.push(Line {
            price,
            name: name.into(),
            color,
        });
    };
    let held = store
        .portfolio()
        .and_then(|p| p.holdings.iter().find(|h| h.symbol == *symbol));
    if let Some(held) = held {
        add(held.average_price, "내 평균", theme::TEXT);
    }
    let is_ours = |mode: TradeMode, other: &Symbol| mode == store.mode && other == symbol;
    for order in &store.orders {
        if let (true, true, OrderPrice::Limit(price)) = (
            order.state.is_open(),
            is_ours(order.mode, &order.symbol),
            order.price,
        ) {
            let (name, color) = match order.side {
                Side::Buy => ("매수 주문", theme::UP),
                Side::Sell => ("매도 주문", theme::DOWN),
            };
            add(price, name, color);
        }
    }
    for rule in &store.rules {
        if rule.state != RuleState::Watching || !is_ours(rule.mode, &rule.draft.symbol) {
            continue;
        }
        match rule.draft.trigger {
            Trigger::PriceAtMost(price) | Trigger::PriceAtLeast(price) => {
                add(price, "자동매매", theme::MUTED);
            }
            Trigger::Bracket {
                stop_loss,
                take_profit,
            } => {
                add(stop_loss, "손절", theme::MUTED);
                add(take_profit, "익절", theme::MUTED);
            }
            _ => {}
        }
    }
    lines
}

// --- What the company earns ---------------------------------------------------

fn results(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol) {
    const HEIGHT: f32 = 188.0;
    const LEAST: f32 = 196.0;
    const SPACE: f32 = 32.0;
    let Some(Ok(f)) = cx.store.fundamentals.get(symbol) else {
        return;
    };
    page::tray(ui, 0.0, |ui| {
        page::heading(ui, "실적", f.origin == Origin::Sample, |ui| {
            let choices = [
                Choice::new(By::Quarters, "분기"),
                Choice::new(By::Years, "연간"),
            ];
            segmented(ui, &mut state.by, &choices, 30.0, None);
        });
        let list = match state.by {
            By::Quarters => &f.quarters,
            By::Years => &f.years,
        };
        if list.is_empty() {
            let text = match state.by {
                By::Quarters => "분기 실적 자료가 없습니다.",
                By::Years => "연간 실적 자료가 없습니다.",
            };
            page::empty(ui, 120.0, Icon::Earnings, text, None);
            return;
        }
        type Part = fn(&Figures) -> Option<Decimal>;
        let figures: [(&str, Part); 6] = [
            ("매출", |f| f.revenue),
            ("영업이익", |f| f.operating_income),
            ("EBITDA", |f| f.ebitda),
            ("순이익", |f| f.net_income),
            ("영업활동 현금흐름", |f| f.operating_cash_flow),
            ("잉여현금흐름", |f| f.free_cash_flow),
        ];
        let room = ui.available_width() - 2.0 * INSET;
        let fitting = ((room + SPACE) / (LEAST + SPACE)).floor() as usize;
        // No row is left half empty.
        let columns = match fitting {
            0 | 1 => 1,
            2 => 2,
            3..=5 => 3,
            _ => 6,
        };
        let rows = figures.len().div_ceil(columns);
        let size = vec2(ui.available_width(), rows as f32 * (HEIGHT + 20.0) - 6.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let width = (room - (columns - 1) as f32 * SPACE) / columns as f32;
        for (i, (name, part)) in figures.iter().enumerate() {
            let at = vec2(
                INSET + (i % columns) as f32 * (width + SPACE),
                (i / columns) as f32 * (HEIGHT + 20.0),
            );
            let place = Rect::from_min_size(rect.min + at, vec2(width, HEIGHT));
            let values: Vec<_> = list.iter().map(|f| (f.period.clone(), part(f))).collect();
            let id = ui
                .id()
                .with(("result", symbol, name, state.by == By::Years));
            let figure = Figure {
                name,
                currency: f.currency,
                values: &values,
            };
            bars::figure(ui, id, place, &figure);
        }
    });
}

// --- Who buys -----------------------------------------------------------------

const FLOW: f32 = 84.0;
/// The height of all of it.
const FLOWS: f32 = page::HEADING + 3.0 * FLOW;

/// Three kinds of investors over the last weeks, newest at the end.
fn flows(ui: &mut Ui, flows: &[Flow], is_sample: bool) {
    const DAYS: usize = 20;
    page::tray(ui, 0.0, |ui| {
        page::heading(ui, "투자자별 순매수", is_sample, |ui| {
            page::aside(ui, "최근 20거래일");
        });
        let mut days: Vec<&Flow> = flows.iter().take(DAYS).collect();
        days.reverse();
        type Part = fn(&Flow) -> Option<Decimal>;
        let kinds: [(&str, Part); 3] = [
            ("외국인", |f| f.foreigner),
            ("기관", |f| f.institution),
            ("개인", |f| f.individual),
        ];
        for (name, part) in kinds {
            let size = vec2(ui.available_width(), FLOW);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let inner = rect.shrink2(vec2(INSET, 0.0));
            let values: Vec<_> = days.iter().map(|f| part(f)).collect();
            let plot = Rect::from_min_max(
                pos2(inner.left(), inner.top() + 24.0),
                pos2(inner.right(), inner.bottom() - 14.0),
            );
            let id = ui.id().with(("flow", name));
            let pointed = bars::balance(ui, id, plot, &values);
            let at = pos2(inner.left(), inner.top() + 9.0);
            let left = Align2::LEFT_CENTER;
            let font = theme::semibold(13.0);
            text::paint(ui, at, left, name, font, theme::TEXT);
            let (when, sum) = match pointed {
                Some(i) => {
                    let day = days[i].date;
                    (format!("{}월 {}일", day.month(), day.day()), values[i])
                }
                None => {
                    let latest = values.iter().rev().take(5).flatten();
                    ("최근 5일".into(), latest.copied().reduce(|a, b| a + b))
                }
            };
            let end = inner.right();
            let right = Align2::RIGHT_CENTER;
            let text = sum.map_or(format::UNKNOWN.into(), |v| {
                format!("{}주", format::signed_count(v))
            });
            let trend = sum.map_or(Trend::Flat, Trend::of);
            let at = pos2(end, inner.top() + 9.0);
            let place = paint_change(ui, at, right, &text, trend, 13.0);
            let at = pos2(place.left() - 8.0, at.y);
            let font = theme::regular(12.5);
            text::paint_number(ui, at, right, &when, font, theme::QUIET);
        }
    });
}

// --- News ---------------------------------------------------------------------

/// Next to something else it has the height of that, and scrolls.
fn stock_news(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, height: Option<f32>) {
    const MOST: usize = 8;
    let store = cx.store;
    let mut list: Vec<&News> = store
        .news
        .iter()
        .filter(|n| n.symbols.contains(symbol))
        .collect();
    list.sort_by_key(|n| std::cmp::Reverse(n.at));
    list.truncate(MOST);
    page::tray(ui, height.unwrap_or(170.0), |ui| {
        let is_sample = list.iter().any(|n| n.origin == Origin::Sample);
        page::heading(ui, "이 종목의 뉴스", is_sample, |ui| {
            let more = Button::new("전체 뉴스").small();
            let more = more.emphasis(Emphasis::Quiet);
            if more.show(ui).clicked() {
                cx.act(Act::Go(super::Page::News));
            }
        });
        if list.is_empty() {
            let text = news::why_empty(store, "최근 이 종목을 다룬 뉴스가 없습니다.");
            let room = height.map_or(112.0, |height| height - page::HEADING);
            page::empty(ui, room, Icon::News, &text, None);
            return;
        }
        let Some(height) = height else {
            for item in list {
                news::row(ui, cx, item, true);
            }
            ui.add_space(8.0);
            return;
        };
        let room = height - page::HEADING - 8.0;
        page::list(ui, ("news of", symbol), room, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for item in list {
                news::row(ui, cx, item, false);
            }
        });
    });
}
