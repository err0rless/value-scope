//! Everything about one stock, understandable at a glance: what it costs, how it got there,
//! what the company earns and what it has announced. The panel beside it makes orders.

use std::collections::HashMap;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Layout, Pos2, Rect, RectAlign, Sense, Ui, WidgetInfo,
    WidgetType, pos2, vec2,
};
use vs_core::chrono::Datelike;
use vs_core::{
    AiJob, AiTask, Command, Country, Decimal, Figures, Flow, Interval, MarketHours, News,
    OrderPrice, Origin, Quote, RuleState, Session, Side, Store, Symbol, TradeMode, Trigger,
};

use super::ai::{self, Ask, Place};
use super::figures::{self, Fact};
use super::order::{self, session_name};
use super::{Act, Cx, is_cut_off, news, timeline};
use crate::chart::bars::{self, Figure};
use crate::chart::candles::{self, Chart, Line, Mark, Range, Subject};
use crate::format::{self, own};
use crate::theme;
use crate::ui::chrome;
use crate::ui::glass;
use crate::ui::icons::Icon;
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::page::{self, Grid, Hero, SECTION};
use crate::ui::text;
use crate::ui::widgets::{
    Choice, Touch, Trend, focus_ring, icon_button, more, paint_change, strong_change,
    tinted_icon_button, words, words_width,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum By {
    #[default]
    Quarters,
    Years,
}

/// What can take the place of the overview below the chart.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Whole {
    Figures,
    Filings,
}

#[derive(Default)]
pub(super) struct State {
    /// What the user reads about a stock in the place of its overview.
    reading: HashMap<Symbol, AiTask>,
    whole: Option<Whole>,
    /// One of them has just been opened, and may be out of sight.
    is_opened: bool,
    chart: Chart,
    /// The chart takes the height of the window.
    is_large: bool,
    by: By,
    filings: timeline::Shown,
    /// Candles that the engine has been asked for.
    asked: Option<(Symbol, Interval)>,
}

impl State {
    /// For another stock. What the user wants to see of it stays.
    pub fn start_over(&mut self) {
        self.filings = timeline::Shown::default();
        self.whole = None;
        self.asked = None;
    }

    pub fn read(&mut self, symbol: Symbol, task: AiTask) {
        self.reading.insert(symbol, task);
        self.is_opened = true;
    }

    pub fn reads(&self, symbol: &Symbol, task: &AiTask) -> bool {
        self.reading.get(symbol) == Some(task)
    }

    fn open(&mut self, whole: Whole) {
        self.whole = Some(whole);
        self.is_opened = true;
    }

    /// The answer that is shown. If it was canceled the overview is back.
    fn answer<'a>(&self, store: &'a Store, symbol: &Symbol) -> Option<&'a AiJob> {
        let task = self.reading.get(symbol).filter(|_| ai::is_on(store))?;
        ai::find(store, task)
    }
}

/// The button for the assistant.
const ASK: &str = "AI 정리";
/// Between the three lines at the top and the chart, which has its own free line.
const BELOW_TOP: f32 = 6.0;
/// The line of dates ends the chart, and takes a part of the usual space.
const BELOW_CHART: f32 = 28.0;

pub(super) fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    order: &mut order::State,
    symbol: Option<&Symbol>,
    window: Rect,
) {
    let Some(symbol) = symbol else {
        page::scroll(ui, "no stock", window, 0..3, |ui, grid| {
            let title = "살펴볼 종목을 찾아 주세요.";
            let text =
                "이름이나 코드로 찾으면 시세와 지표, 공시와 뉴스를 한 화면에서 볼 수 있습니다.";
            if page::invitation(ui, grid, "종목", [title, text], "종목 찾기") {
                cx.act(Act::Search);
            }
        });
        return;
    };
    let capsule = page::scroll(ui, ("stock", symbol), window, 0..2, |ui, grid| {
        let capsule = top(ui, cx, state, grid, symbol);
        ui.add_space(BELOW_TOP);
        chart(ui, cx, state, symbol, height(grid, window, state.is_large));
        ui.add_space(BELOW_CHART);
        below(ui, cx, state, grid, symbol);
        capsule
    });
    glass::capture(ui.painter());
    if let Some(rect) = capsule {
        explain(ui, cx, state, symbol, rect);
    }
    order::panel(ui, cx, order, Some(symbol), window, false);
}

/// How high the chart is. A higher window has more of it.
fn height(grid: &Grid, window: Rect, is_large: bool) -> f32 {
    if is_large {
        let above = grid.above() + page::hero_height(grid) + BELOW_TOP;
        return (window.height() - above - chrome::COVERED - 12.0).max(296.0);
    }
    (296.0 + 0.55 * grid.spare).clamp(256.0, 640.0).round()
}

/// What the assistant says about the company, and the filings and news of it.
fn explain(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol, rect: Rect) {
    let task = AiTask::Company(symbol.clone());
    let is_open = state.reads(symbol, &task) && state.answer(cx.store, symbol).is_some();
    let ask = Ask {
        text: ASK,
        name: "AI로 이 회사 정리",
        task: task.clone(),
        is_open,
    };
    if !ask.float(ui, cx, rect) {
        return;
    }
    if is_open {
        state.reading.remove(symbol);
    } else {
        state.read(symbol.clone(), task);
    }
}

// --- What it costs ------------------------------------------------------------

/// The three lines at the top. Returns the place of the button for the assistant.
fn top(ui: &mut Ui, cx: &mut Cx, state: &mut State, grid: &Grid, symbol: &Symbol) -> Option<Rect> {
    const STAR: f32 = 40.0;
    let store = cx.store;
    let currency = symbol.country().currency();
    let title = store.name(symbol);
    let market = store.stocks.get(symbol).map_or("", |s| s.market.as_str());
    let about = match market {
        // Nothing else is known yet.
        "" if title == symbol.as_str() => String::new(),
        "" => symbol.to_string(),
        market => format!("{symbol} · {}", format::exchange(market)),
    };
    let capsule = match ai::is_on(store) {
        true => chrome::capsule_width(ui, ASK),
        false => 0.0,
    };
    let taken = STAR + capsule;
    let quote = store.quotes.get(symbol);
    let number = match quote {
        Some(quote) => Some(format::money(currency, quote.price)),
        None => is_cut_off(store).then(|| format::UNKNOWN.into()),
    };
    let around = match number {
        Some(number) => {
            let hero = Hero {
                label: title,
                about: &about,
                is_sample: quote.is_some_and(|q| q.origin == Origin::Sample),
                number: number.into(),
                taken,
            };
            page::hero(ui, grid, &hero)
        }
        None => page::waiting(ui, grid, title, &about, taken),
    };
    let layout = Layout::left_to_right(Align::Center);
    inside(ui, "star", around.above, layout, |ui| {
        let is_watched = store.is_watched(symbol);
        let (icon, label, color) = if is_watched {
            (Icon::StarFilled, "관심 종목에서 빼기", theme::text())
        } else {
            (Icon::Star, "관심 종목에 넣기", theme::muted())
        };
        if tinted_icon_button(ui, icon, label, true, color).clicked() {
            cx.send(Command::Watch(symbol.clone(), !is_watched));
        }
    });

    let known = store.candles.get(&(symbol.clone(), Interval::Day));
    let days = known.map_or(0, |(candles, _)| candles.len());
    let mut ranges = vec![
        Choice::new(Some(Range::Day), "1일").named("1일, 1분봉"),
        Choice::new(Some(Range::Month), "1개월").named("1개월, 일봉"),
        Choice::new(Some(Range::Quarter), "3개월").named("3개월, 일봉"),
        Choice::new(Some(Range::Half), "6개월").named("6개월, 일봉"),
    ];
    if days >= YEAR {
        ranges.push(Choice::new(Some(Range::Year), "1년").named("1년, 일봉"));
    }
    let mut range = state.chart.range();
    let place = (around.below, Align::Max);
    let is_changed = words(ui, "range", place, &mut range, &ranges);
    if let Some(range) = range.filter(|_| is_changed) {
        state.chart.choose(range);
    }

    let left = around.below.left_center();
    let mut at = left;
    let text = match quote {
        Some(quote) => {
            if let Some((change, rate)) = quote.change().zip(quote.change_rate()) {
                let change = format::change(currency, change, quote.price);
                let text = format!("{change} · {}", format::percent_fine(rate.abs()));
                let trend = Trend::of(rate.round_dp(4));
                at.x = strong_change(ui, left, &text, trend).right() + 28.0;
            }
            when(store, symbol, quote, cx.now)
        }
        None if is_cut_off(store) => "토스증권에 연결하지 못했습니다.".into(),
        None => "시세를 기다리고 있습니다.".into(),
    };
    let room = around.below.right() - words_width(ui, &ranges) - 24.0 - at.x;
    if room > 40.0 {
        let font = theme::regular(16.0);
        text::paint_elided(ui, at, room, &text, font, theme::muted());
    }
    let size = vec2(capsule, 36.0);
    let place = Align2::RIGHT_CENTER.anchor_size(around.above.right_center(), size);
    (capsule > 0.0).then_some(place)
}

/// A year has about 250 trading days.
const YEAR: usize = 245;

/// The session of the market, and the time of the price in Korea if that isn't now.
pub(super) fn when(store: &Store, symbol: &Symbol, quote: &Quote, now: vs_core::Time) -> String {
    let hours = store.hours.iter().find(|h| h.country == symbol.country());
    let session = hours.map(|hours| session_text(hours, now));
    let time = quote.at.and_then(|at| {
        if (now - at).num_minutes() < 1 {
            return None;
        }
        let day = match at.date_naive() == now.date_naive() {
            true => String::new(),
            false => format!("{} ", format::day(now.date_naive(), at.date_naive())),
        };
        Some(format!("{day}{} 기준", format::clock(at)))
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

// --- The chart ----------------------------------------------------------------

fn chart(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol, height: f32) {
    let store = cx.store;
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let key = (symbol.clone(), state.chart.interval());
    let known = store.candles.get(&key);
    if known.is_none() && state.asked.as_ref() != Some(&key) {
        cx.send(Command::LoadCandles(key.0.clone(), key.1));
        state.asked = Some(key);
    }
    let candles = known.map_or(&[][..], |(candles, _)| candles);
    if candles.is_empty() {
        let text = match known {
            Some(_) => "이 종목의 차트 자료가 없습니다.",
            None if is_cut_off(store) => "차트를 받지 못했습니다.",
            None => "차트를 기다리고 있습니다.",
        };
        let place = rect.with_min_y(rect.top() + candles::LEGEND);
        inside(ui, "no chart", place, Layout::default(), |ui| {
            page::empty(ui, text, None);
        });
        return;
    }
    // What stands at the end of the line of dates.
    let foot = pos2(rect.right(), rect.bottom() - 8.0);
    let (icon, name) = if state.is_large {
        (Icon::Shrink, "차트 작게 보기")
    } else {
        (Icon::Expand, "차트 크게 보기")
    };
    let size = vec2(32.0, 32.0);
    let place = Align2::RIGHT_CENTER.anchor_size(foot + vec2(8.0, 0.0), size);
    let is_clicked = inside(ui, "size", place, Layout::default(), |ui| {
        icon_button(ui, icon, name, true).clicked()
    });
    if is_clicked {
        state.is_large = !state.is_large;
    }
    let taken = averages(ui, &mut state.chart, foot - vec2(28.0, 0.0)) + 28.0;

    let filings = store.filings.get(symbol).map_or(&[][..], |f| f);
    let marks: Vec<Mark> = filings
        .iter()
        .map(|f| Mark {
            date: f.date,
            text: format!("{}: {}", timeline::kind(f.kind), f.title),
            is_critical: f.is_critical,
        })
        .collect();
    let subject = Subject {
        symbol,
        currency: symbol.country().currency(),
        candles,
        lines: &lines(store, symbol),
        marks: &marks,
        has_volume: state.is_large,
        taken,
    };
    state.chart.show(ui, rect, &subject);
}

/// The averages in the chart with their names, which also is a menu of all of them. Returns
/// how wide that is.
fn averages(ui: &mut Ui, chart: &mut Chart, right: Pos2) -> f32 {
    const LINE: f32 = 16.0;
    const SPACE: f32 = 14.0;
    let unit = match chart.interval() {
        Interval::Day => "일",
        Interval::Minute => "분",
    };
    let names = candles::AVERAGES.map(|length| format!("{length}{unit}"));
    let shown: Vec<usize> = (0..names.len()).filter(|i| chart.averages[*i]).collect();
    let font = || theme::regular(13.0);
    let words = match shown.as_slice() {
        [] => vec![(None, text::line(ui, "이동평균선", font()))],
        shown => shown
            .iter()
            .map(|i| (Some(*i), text::number(ui, &names[*i], font())))
            .collect(),
    };
    let wide = |(line, word): &(Option<usize>, _)| {
        let word: &std::sync::Arc<eframe::egui::Galley> = word;
        word.size().x + if line.is_some() { LINE + 6.0 } else { 0.0 }
    };
    let width = words.iter().map(wide).sum::<f32>() + SPACE * (words.len() - 1) as f32;
    let rect = Align2::RIGHT_CENTER.anchor_size(right, vec2(width, 28.0));
    let lit = rect.expand2(vec2(8.0, 0.0));
    let response = ui.interact(lit, ui.id().with("averages"), Sense::click());
    response.widget_info(|| {
        let shown = shown.iter().map(|i| names[*i].as_str());
        let shown = shown.collect::<Vec<_>>().join(", ");
        let name = format!("이동평균선 고르기, 지금 {shown}");
        WidgetInfo::labeled(WidgetType::Button, true, name)
    });
    let touch = Touch::of(ui, &response);
    let painter = ui.painter();
    painter.rect_filled(lit, CornerRadius::from(8.0), touch.light());
    let mut x = rect.left();
    for (line, word) in words {
        if let Some(i) = line {
            let (color, width) = theme::average(i);
            let y = rect.center().y;
            let line =
                Rect::from_min_max(pos2(x, y - width / 2.0), pos2(x + LINE, y + width / 2.0));
            painter.rect_filled(line, 0.0, color);
            x += LINE + 6.0;
        }
        let at = pos2(x, rect.center().y);
        x = text::put(painter, at, Align2::LEFT_CENTER, word, theme::muted()).right() + SPACE;
    }
    focus_ring(ui, &response, lit, 8.0);
    menus::menu(&response, "이동평균선", RectAlign::TOP_END, |ui| {
        for (i, name) in names.iter().enumerate() {
            let name = format!("{name} 이동평균선");
            if menus::choice(ui, &name, "", chart.averages[i]).clicked() {
                chart.averages[i] = !chart.averages[i];
            }
        }
    });
    width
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
    if let Some(average) = held.and_then(|held| own::drawn(held.average_price)) {
        add(average, "내 평균", theme::text());
    }
    let is_ours = |mode: TradeMode, other: &Symbol| mode == store.mode && other == symbol;
    for order in &store.orders {
        if let (true, true, OrderPrice::Limit(price)) = (
            order.state.is_open(),
            is_ours(order.mode, &order.symbol),
            order.price,
        ) {
            let (name, color) = match order.side {
                Side::Buy => ("매수 주문", theme::up()),
                Side::Sell => ("매도 주문", theme::down()),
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
                add(price, "자동매매", theme::muted());
            }
            Trigger::Bracket {
                stop_loss,
                take_profit,
            } => {
                add(stop_loss, "손절", theme::muted());
                add(take_profit, "익절", theme::muted());
            }
            _ => {}
        }
    }
    lines
}

// --- Below the chart ----------------------------------------------------------

/// The overview, or what the user wants to read in its place.
fn below(ui: &mut Ui, cx: &mut Cx, state: &mut State, grid: &Grid, symbol: &Symbol) {
    let store = cx.store;
    if std::mem::take(&mut state.is_opened) {
        // It begins at the upper edge of the window.
        let top = ui.cursor().min - vec2(0.0, grid.above());
        let line = Rect::from_min_size(top, vec2(ui.available_width(), 1.0));
        ui.scroll_to_rect(line, Some(Align::Min));
    }
    if let Some(job) = state.answer(store, symbol) {
        if answer(ui, cx, symbol, job) {
            state.reading.remove(symbol);
        }
        return;
    }
    let figures = store.fundamentals.get(symbol).and_then(|f| f.as_ref().ok());
    match (state.whole, figures) {
        (Some(Whole::Figures), Some(f)) => {
            if figures::all(ui, symbol, f) {
                state.whole = None;
            }
        }
        (Some(Whole::Filings), _) => match timeline::all(ui, cx, symbol, &mut state.filings) {
            Some(timeline::Wanted::Summary(task)) => state.read(symbol.clone(), task),
            Some(_) => state.whole = None,
            None => {}
        },
        _ => overview(ui, cx, state, grid, symbol),
    }
}

/// What the assistant has written about the company or a filing. Returns whether the user has
/// read enough.
fn answer(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, job: &AiJob) -> bool {
    if let AiTask::Filing(_, id) = &job.task {
        return timeline::summary(ui, cx, symbol, id, job);
    }
    let figures = cx.store.fundamentals.get(symbol);
    let is_sample = figures.is_some_and(|f| matches!(f, Ok(f) if f.origin == Origin::Sample));
    let place = Place {
        title: ASK,
        leave: "정리 닫기",
        is_sample,
        is_wide: true,
        ..Place::default()
    };
    ai::section(ui, cx, job, &place)
}

fn overview(ui: &mut Ui, cx: &mut Cx, state: &mut State, grid: &Grid, symbol: &Symbol) {
    /// As many as there are rows of figures next to them.
    const FILINGS: usize = 4;
    let store = cx.store;
    held(ui, store, grid, symbol);
    // They are computed from the price.
    let broken = Err("시세를 받지 못해 지표를 계산할 수 없습니다.".to_owned());
    let figures = store.fundamentals.get(symbol);
    let figures = figures.or(is_cut_off(store).then_some(&broken));
    page::columns(ui, grid, [1, 1], |[left, right]| {
        if figures::overview(left, symbol, figures) {
            state.open(Whole::Figures);
        }
        match timeline::overview(right, cx, symbol, FILINGS) {
            Some(timeline::Wanted::Summary(task)) => state.read(symbol.clone(), task),
            Some(_) => state.open(Whole::Filings),
            None => {}
        }
    });
    ui.add_space(SECTION);
    traded(ui, store, grid, symbol);
    results(ui, cx, state, symbol);
    ui.add_space(SECTION);
    // Only Korea tells who buys.
    let flows = store.flows.get(symbol).filter(|f| !f.is_empty());
    match flows {
        Some(flows) if symbol.country() == Country::Kr => {
            page::columns(ui, grid, [1, 1], |[left, right]| {
                self::flows(left, flows);
                stock_news(right, cx, symbol, 4);
            });
        }
        _ => stock_news(ui, cx, symbol, 8),
    }
}

/// What the user has of it. Nothing stands here if that is nothing.
fn held(ui: &mut Ui, store: &Store, grid: &Grid, symbol: &Symbol) {
    let Some(portfolio) = store.portfolio() else {
        return;
    };
    let holding = portfolio.holdings.iter().find(|h| h.symbol == *symbol);
    let Some(h) = holding else { return };
    let is_paper = portfolio.mode == TradeMode::Paper && portfolio.origin == Origin::Live;
    let title = if is_paper {
        "모의 보유"
    } else {
        "내 보유"
    };
    let currency = symbol.country().currency();
    let fact = |name: &str, value: String| Fact {
        name: name.into(),
        value,
    };
    let trend = Trend::of(h.profit_rate.round_dp(4));
    let profit = own::sum(currency, h.profit.abs());
    let rate = format::percent_fine(h.profit_rate.abs());
    page::columns(ui, grid, [1, 1], |[left, right]| {
        let [first, second] = figures::halves(left);
        let shares = fact(title, own::shares(h.quantity));
        figures::fact(left, first, &shares, theme::text());
        let average = fact("평균 단가", own::price(currency, h.average_price));
        figures::fact(left, second, &average, theme::text());
        let [first, second] = figures::halves(right);
        let value = fact("평가금액", own::sum(currency, h.value));
        figures::fact(right, first, &value, theme::text());
        // The rate is enough as long as the sum is hidden.
        let profit = match own::is_hidden() {
            true => rate,
            false => format!("{profit} · {rate}"),
        };
        figures::change(right, second, "수익", &profit, trend);
    });
    ui.add_space(SECTION - 18.0);
}

/// How much is traded today, and the lowest and the highest price of the last year.
fn traded(ui: &mut Ui, store: &Store, grid: &Grid, symbol: &Symbol) {
    let currency = symbol.country().currency();
    let quote = store.quotes.get(symbol);
    let volume = quote.and_then(|q| q.volume);
    let turnover = quote.and_then(|q| q.turnover);
    let key = (symbol.clone(), Interval::Day);
    let candles = store.candles.get(&key).map_or(&[][..], |(c, _)| c);
    let last = &candles[candles.len().saturating_sub(252)..];
    let low = last.iter().map(|c| c.low).min();
    let high = last.iter().map(|c| c.high).max();
    let time = match last.len() {
        YEAR.. | 0 => "52주".into(),
        days => format!("{days}일"),
    };
    let unknown = || format::UNKNOWN.to_owned();
    let price = |value: Option<Decimal>| value.map_or(unknown(), |v| format::money(currency, v));
    let fact = |name: String, value: String| Fact { name, value };
    let today = [
        fact(
            "오늘 거래량".into(),
            volume.map_or(unknown(), |v| format::count(v) + "주"),
        ),
        fact(
            "거래대금".into(),
            turnover.map_or(unknown(), |v| format::amount(currency, v)),
        ),
    ];
    let year = [
        fact(format!("{time} 최저"), price(low)),
        fact(format!("{time} 최고"), price(high)),
    ];
    page::columns(ui, grid, [1, 1], |sides| {
        for (ui, facts) in sides.into_iter().zip([today, year]) {
            for (cell, fact) in figures::halves(ui).into_iter().zip(&facts) {
                figures::fact(ui, cell, fact, theme::text());
            }
        }
    });
}

// --- What the company earns ---------------------------------------------------

fn results(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol) {
    const HEIGHT: f32 = 168.0;
    const LEAST: f32 = 180.0;
    const SPACE: f32 = 48.0;
    const BELOW: f32 = 30.0;
    let Some(Ok(f)) = cx.store.fundamentals.get(symbol) else {
        return;
    };
    ui.add_space(SECTION);
    page::section(ui, "실적", |ui| {
        let choices = [
            Choice::new(By::Quarters, "분기"),
            Choice::new(By::Years, "연간"),
        ];
        let place = (ui.max_rect(), Align::Max);
        words(ui, "by", place, &mut state.by, &choices);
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
        page::empty(ui, text, None);
        return;
    }
    type Part = fn(&Figures) -> Option<Decimal>;
    let mut figures: Vec<(&str, Part)> = vec![
        ("매출", |f| f.revenue),
        ("영업이익", |f| f.operating_income),
        ("EBITDA", |f| f.ebitda),
        ("순이익", |f| f.net_income),
        ("영업활동 현금흐름", |f| f.operating_cash_flow),
        ("잉여현금흐름", |f| f.free_cash_flow),
    ];
    // Banks don't tell all of them, and a chart without a value only takes room.
    let is_known = |(_, part): &(&str, Part)| list.iter().any(|f| part(f).is_some());
    let missing: Vec<&str> = figures
        .iter()
        .filter(|f| !is_known(f))
        .map(|f| f.0)
        .collect();
    figures.retain(is_known);
    let room = ui.available_width();
    let most = (((room + SPACE) / (LEAST + SPACE)).floor() as usize).clamp(1, 3);
    // No row is left half empty if that can be.
    let even = (2..=most).rev().find(|n| figures.len().is_multiple_of(*n));
    let columns = even.unwrap_or(most);
    let rows = figures.len().div_ceil(columns);
    let size = vec2(room, (rows as f32 * (HEIGHT + BELOW) - BELOW).max(0.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (room - (columns - 1) as f32 * SPACE) / columns as f32;
    for (i, (name, part)) in figures.iter().enumerate() {
        let at = vec2(
            (i % columns) as f32 * (width + SPACE),
            (i / columns) as f32 * (HEIGHT + BELOW),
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
    if !missing.is_empty() {
        ui.add_space(14.0);
        let text = format!("공시 자료에 없는 항목: {}", missing.join(", "));
        text::paragraph(ui, &text, 13.0, theme::muted());
    }
}

// --- Who buys -----------------------------------------------------------------

/// Three kinds of investors over the last weeks, newest at the end.
fn flows(ui: &mut Ui, flows: &[Flow]) {
    const DAYS: usize = 20;
    const FLOW: f32 = 92.0;
    page::section_about(ui, "투자자별 순매수", "최근 20거래일", false, |_| {});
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
        let values: Vec<_> = days.iter().map(|f| part(f)).collect();
        let plot = Rect::from_min_max(
            pos2(rect.left(), rect.top() + 26.0),
            pos2(rect.right(), rect.bottom() - 18.0),
        );
        let id = ui.id().with(("flow", name));
        let pointed = bars::balance(ui, id, plot, &values);
        let y = rect.top() + 10.0;
        let left = Align2::LEFT_CENTER;
        let font = theme::semibold(14.0);
        text::paint(ui, pos2(rect.left(), y), left, name, font, theme::text());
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
        let right = Align2::RIGHT_CENTER;
        let text = sum.map_or(format::UNKNOWN.into(), |v| {
            format!("{}주", format::count(v.abs()))
        });
        let trend = sum.map_or(Trend::Flat, Trend::of);
        let place = paint_change(ui, pos2(rect.right(), y), right, &text, trend, 14.0);
        let at = pos2(place.left() - 10.0, y);
        let font = theme::regular(13.5);
        text::paint_number(ui, at, right, &when, font, theme::muted());
    }
}

// --- News ---------------------------------------------------------------------

fn stock_news(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, most: usize) {
    let store = cx.store;
    let mut list: Vec<&News> = store
        .news
        .iter()
        .filter(|n| n.symbols.contains(symbol))
        .collect();
    list.sort_by_key(|n| std::cmp::Reverse(n.at));
    list.truncate(most);
    page::section(ui, "이 종목의 뉴스", |ui| {
        if more(ui, "전체 뉴스", "전체 뉴스 보기").clicked() {
            cx.act(Act::Go(super::Page::News));
        }
    });
    if list.is_empty() {
        let text = news::why_empty(store, "최근 이 종목을 다룬 뉴스가 없습니다.");
        page::empty(ui, &text, None);
        return;
    }
    for item in list {
        news::cell(ui, cx, item, false);
    }
}
