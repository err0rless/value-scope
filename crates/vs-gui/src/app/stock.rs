//! Everything about one stock, understandable at a glance: what it costs, how it got there,
//! what has been announced and what the company earns. Beside that stands the company in numbers.

use std::collections::HashMap;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Id, Layout, Pos2, Rect, RectAlign, Sense, Ui, WidgetInfo,
    WidgetType, pos2, vec2,
};
use vs_core::{
    AiJob, AiTask, Command, Country, Decimal, Figures, Flow, Fundamentals, Interval, MarketHours,
    News, OrderPrice, Origin, Phrase, Quote, RuleState, Session, Side, Store, Symbol, TradeMode,
    Trigger, phrase, tr, trf,
};

use super::ai::{self, Ask, Place};
use super::detail;
use super::figures::{self, Beside};
use super::fund;
use super::order::session_name;
use super::{Act, Cx, Page, is_cut_off, news, timeline};
use crate::chart::bars::{self, Figure, Unit};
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
    Button, Choice, Touch, Trend, focus_ring, icon_button, more, paint_change, paint_fitted_change,
    star_button, strong_change, words, words_width,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum By {
    #[default]
    Quarters,
    Years,
}

#[derive(Default)]
pub(super) struct State {
    /// What the user reads about a stock in the place of its overview.
    reading: HashMap<Symbol, AiTask>,
    /// All filings take that place.
    has_filings: bool,
    /// One of them has just been opened, and may be out of sight.
    is_opened: bool,
    chart: Chart,
    /// The chart takes the height of the window.
    is_large: bool,
    by: By,
    figures: figures::State,
    fund: fund::State,
    filings: timeline::Shown,
    /// Candles that the engine has been asked for.
    asked: Option<(Symbol, Interval)>,
}

impl State {
    /// For another stock. What the user wants to see of it stays.
    pub fn start_over(&mut self) {
        self.filings = timeline::Shown::default();
        self.has_filings = false;
        self.asked = None;
    }

    pub fn read(&mut self, symbol: Symbol, task: AiTask) {
        self.reading.insert(symbol, task);
        self.is_opened = true;
    }

    pub fn reads(&self, symbol: &Symbol, task: &AiTask) -> bool {
        self.reading.get(symbol) == Some(task)
    }

    /// The answer that is shown. If it was canceled the overview is back.
    fn answer<'a>(&self, store: &'a Store, symbol: &Symbol) -> Option<&'a AiJob> {
        let task = self.reading.get(symbol).filter(|_| ai::is_on(store))?;
        ai::find(store, task)
    }
}

/// The button for the assistant.
const ASK: Phrase = phrase("AI 정리", "AI summary");
/// Between the three lines at the top and the chart, which has its own free line.
pub(super) const BELOW_TOP: f32 = 6.0;
/// The line of dates ends the chart, and takes a part of the usual space.
pub(super) const BELOW_CHART: f32 = 28.0;

pub(super) fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    symbol: Option<&Symbol>,
    window: Rect,
) {
    let Some(symbol) = symbol else {
        page::scroll(ui, "no stock", window, 0..3, |ui, grid| {
            let title = tr!("살펴볼 종목을 찾아 주세요.", "Find a stock to look at.");
            let text = tr!(
                "이름이나 코드로 찾으면 시세와 지표, 공시와 뉴스를 한 화면에서 볼 수 있습니다.",
                "Search by name or code to see its price, figures, filings and news \
                     on one screen."
            );
            if page::invitation(
                ui,
                grid,
                tr!("종목", "Stock"),
                [title, text],
                tr!("종목 찾기", "Find a stock"),
            ) {
                cx.act(Act::Search);
            }
        });
        return;
    };
    let capsule = page::scroll(ui, ("stock", symbol), window, 0..3, |ui, grid| {
        page::columns(ui, grid, [2, 1], |[main, side]| {
            let capsule = top(main, cx, state, grid, symbol);
            main.add_space(BELOW_TOP);
            chart(
                main,
                cx,
                state,
                symbol,
                height(grid, window, state.is_large),
            );
            main.add_space(BELOW_CHART);
            below(main, cx, state, grid, symbol);
            let beside = Beside {
                top: page::hero_height(grid),
                chart: height(grid, window, false),
            };
            company(side, cx, state, symbol, &beside);
            capsule
        })
    });
    if let Some(rect) = capsule {
        glass::capture(ui.painter());
        explain(ui, cx, state, symbol, rect);
    }
}

/// The company in numbers, or why there are none and what there is to read instead.
fn company(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol, beside: &Beside) {
    let store = cx.store;
    if let Some(known) = store.funds.get(symbol) {
        let today = cx.now.date_naive();
        return fund::column(ui, store, &mut state.fund, known, beside, today);
    }
    match figures_of(store, symbol) {
        Some(Err(why)) => {
            page::section(ui, tr!("기업 지표", "Figures"), |_| {});
            page::empty(ui, why, None);
            ui.add_space(SECTION);
            stock_news(ui, cx, symbol, 6);
        }
        known => {
            let known = known.and_then(|f| f.ok());
            figures::column(ui, store, &mut state.figures, symbol, known, beside);
        }
    }
}

/// What is known of the company, why that is nothing, or `None` as long as it is on its way.
pub(super) fn figures_of<'a>(
    store: &'a Store,
    symbol: &Symbol,
) -> Option<Result<&'a Fundamentals, &'a str>> {
    let known = store
        .fundamentals
        .get(symbol)
        .map(|f| f.as_ref().map_err(|why| &**why));
    // They are computed from the price.
    let broken = Err(tr!(
        "시세를 받지 못해 지표를 계산할 수 없습니다.",
        "Without a price the figures can't be calculated."
    ));
    known.or(is_cut_off(store).then_some(broken))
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
        text: &ASK,
        name: tr!("AI로 이 회사 정리", "Summarize this company with AI"),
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

/// The three lines at the top, with the ways to the deeper page and to an order. Returns the
/// place of the button for the assistant.
fn top(ui: &mut Ui, cx: &mut Cx, state: &mut State, grid: &Grid, symbol: &Symbol) -> Option<Rect> {
    const STAR: f32 = 40.0;
    const SPACE: f32 = 8.0;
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
        true => chrome::capsule_width(ui, &ASK),
        false => 0.0,
    };
    let name = trf!("{title} 상세 화면 열기", "Open details of {title}");
    let deeper = Button::new(tr!("상세", "Details")).small().named(&name);
    let deeper = detail::has_more(store, symbol).then_some(deeper);
    let name = trf!("{title} 매매 화면 열기", "Open trading of {title}");
    let trade = Button::new(tr!("매매", "Trade")).small().named(&name);
    let trade = cx.trades.then_some(trade);
    let wide = trade.as_ref().map_or(0.0, |button| button.wanted(ui));
    let front = deeper.as_ref().map_or(0.0, |button| {
        button.wanted(ui) + if wide > 0.0 { SPACE } else { 0.0 }
    });
    let taken = STAR + front + wide + if capsule > 0.0 { SPACE + capsule } else { 0.0 };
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
        let label = match is_watched {
            true => tr!("관심 종목에서 빼기", "Remove from watchlist"),
            false => tr!("관심 종목에 넣기", "Add to watchlist"),
        };
        // Another stock has a star of its own.
        let star = ui.push_id(symbol, |ui| {
            star_button(ui, label, is_watched, theme::muted())
        });
        if star.inner.clicked() {
            cx.send(Command::Watch(symbol.clone(), !is_watched));
        }
    });
    let right = around.above.right_center();
    let capsule =
        (capsule > 0.0).then(|| Align2::RIGHT_CENTER.anchor_size(right, vec2(capsule, 36.0)));
    let at = capsule.map_or(right, |place| place.left_center() - vec2(SPACE, 0.0));
    let place = Align2::RIGHT_CENTER.anchor_size(at, vec2(wide, 30.0));
    let mut at = at;
    if let Some(trade) = trade {
        let is_wanted = inside(ui, "trade", place, Layout::default(), |ui| {
            trade.show(ui).clicked()
        });
        if is_wanted {
            cx.act(Act::Go(Page::Trade));
        }
        at = place.left_center() - vec2(SPACE, 0.0);
    }
    if let Some(deeper) = deeper {
        let size = vec2(deeper.wanted(ui), 30.0);
        let place = Align2::RIGHT_CENTER.anchor_size(at, size);
        let is_wanted = inside(ui, "deeper", place, Layout::default(), |ui| {
            deeper.show(ui).clicked()
        });
        if is_wanted {
            cx.act(Act::Go(Page::Detail));
        }
    }

    let known = store.candles.get(&(symbol.clone(), Interval::Day));
    let days = known.map_or(&[][..], |(candles, _)| candles);
    let mut ranges = vec![
        Choice::new(Some(Range::Day), tr!("1일", "1D"))
            .named(tr!("1일, 1분봉", "1 day, 1-minute candles")),
        Choice::new(Some(Range::Month), tr!("1개월", "1M"))
            .named(tr!("1개월, 일봉", "1 month, daily candles")),
        Choice::new(Some(Range::Quarter), tr!("3개월", "3M"))
            .named(tr!("3개월, 일봉", "3 months, daily candles")),
        Choice::new(Some(Range::Half), tr!("6개월", "6M"))
            .named(tr!("6개월, 일봉", "6 months, daily candles")),
    ];
    if days.len() >= YEAR {
        ranges.push(
            Choice::new(Some(Range::Year), tr!("1년", "1Y"))
                .named(tr!("1년, 일봉", "1 year, daily candles")),
        );
    }
    // Only as much as there is.
    let years = candles::years(days);
    let [text, name] = [
        trf!("{years}년", "{years}Y"),
        trf!("{years}년, 종가", "{years} years, closing prices"),
    ];
    if years > 1 {
        ranges.push(Choice::new(Some(Range::Years), &text).named(&name));
    }
    let mut range = state.chart.range();
    if range == Some(Range::Years) && years < 2 {
        // That is all there is of a younger one.
        range = Some(Range::Year);
    }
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
        None if is_cut_off(store) => tr!(
            "토스증권에 연결하지 못했습니다.",
            "Couldn't connect to Toss Securities."
        )
        .into(),
        None => tr!("시세를 기다리고 있습니다.", "Waiting for a price.").into(),
    };
    let room = around.below.right() - words_width(ui, &ranges) - 24.0 - at.x;
    if room > 40.0 {
        let font = theme::regular(16.0);
        text::paint_elided(ui, at, room, &text, font, theme::muted());
    }
    capsule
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
        Some(trf!("{day}{} 기준", "as of {day}{}", format::clock(at)))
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
        1 => tr!("내일 ", "tomorrow ").into(),
        _ => format!("{} ", format::day(now.date_naive(), until.date_naive())),
    };
    let time = format::clock(until);
    match hours.session {
        Session::Closed => trf!("{name} · {day}{time}에 열림", "{name} · opens {day}{time}"),
        _ => trf!("{name} {day}{time}까지", "{name} until {day}{time}"),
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
            Some(_) => tr!(
                "이 종목의 차트 자료가 없습니다.",
                "There is no chart data for this stock."
            ),
            None if is_cut_off(store) => tr!("차트를 받지 못했습니다.", "Couldn't get the chart."),
            None => tr!("차트를 기다리고 있습니다.", "Waiting for the chart."),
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
        (Icon::Shrink, tr!("차트 작게 보기", "Make chart smaller"))
    } else {
        (Icon::Expand, tr!("차트 크게 보기", "Make chart larger"))
    };
    let size = vec2(32.0, 32.0);
    let place = Align2::RIGHT_CENTER.anchor_size(foot + vec2(8.0, 0.0), size);
    let is_clicked = inside(ui, "size", place, Layout::default(), |ui| {
        icon_button(ui, icon, name, true).clicked()
    });
    if is_clicked {
        state.is_large = !state.is_large;
    }
    // With some space between them and the last date.
    let taken = averages(ui, &mut state.chart, foot - vec2(28.0, 0.0)) + 40.0;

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
        lines: &lines(cx, symbol),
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
        Interval::Day => tr!("일", "d"),
        Interval::Minute => tr!("분", "m"),
    };
    let names = candles::AVERAGES.map(|length| format!("{length}{unit}"));
    let shown: Vec<usize> = (0..names.len()).filter(|i| chart.averages[*i]).collect();
    let font = || theme::regular(13.0);
    let words = match shown.as_slice() {
        [] => vec![(
            None,
            text::line(ui, tr!("이동평균선", "Moving averages"), font()),
        )],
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
        let name = trf!(
            "이동평균선 고르기, 지금 {shown}",
            "Choose moving averages, now {shown}"
        );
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
    menus::menu(
        &response,
        tr!("이동평균선", "Moving averages"),
        RectAlign::TOP_END,
        |ui| {
            for (i, name) in names.iter().enumerate() {
                let name = trf!("{name} 이동평균선", "{name} moving average");
                if menus::choice(ui, &name, "", chart.averages[i]).clicked() {
                    chart.averages[i] = !chart.averages[i];
                }
            }
        },
    );
    width
}

/// What the user has to do with prices of this stock.
fn lines(cx: &Cx, symbol: &Symbol) -> Vec<Line> {
    let store = cx.store;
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
        add(average, tr!("내 평균", "My average"), theme::text());
    }
    if !cx.trades {
        return lines;
    }
    let is_ours = |mode: TradeMode, other: &Symbol| mode == store.mode && other == symbol;
    for order in &store.orders {
        if let (true, true, OrderPrice::Limit(price)) = (
            order.state.is_open(),
            is_ours(order.mode, &order.symbol),
            order.price,
        ) {
            let (name, color) = match order.side {
                Side::Buy => (tr!("매수 주문", "Buy order"), theme::up()),
                Side::Sell => (tr!("매도 주문", "Sell order"), theme::down()),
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
                add(price, tr!("자동매매", "Rule"), theme::muted());
            }
            Trigger::Bracket {
                stop_loss,
                take_profit,
            } => {
                add(stop_loss, tr!("손절", "Stop-loss"), theme::muted());
                add(take_profit, tr!("익절", "Take-profit"), theme::muted());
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
    if !state.has_filings {
        overview(ui, cx, state, grid, symbol);
        return;
    }
    match timeline::all(ui, cx, symbol, &mut state.filings) {
        Some(timeline::Wanted::Summary(task)) => state.read(symbol.clone(), task),
        Some(_) => state.has_filings = false,
        None => {}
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
        title: &ASK,
        leave: tr!("정리 닫기", "Close summary"),
        is_sample,
        is_wide: true,
        ..Place::default()
    };
    ai::section(ui, cx, job, &place)
}

fn overview(ui: &mut Ui, cx: &mut Cx, state: &mut State, grid: &Grid, symbol: &Symbol) {
    /// As high as as many articles.
    const FILINGS: usize = 6;
    const NEWS: usize = 5;
    let store = cx.store;
    held(ui, store, grid, symbol);
    traded(ui, store, grid, symbol);
    ui.add_space(SECTION - 18.0);
    let figures = match store.funds.contains_key(symbol) {
        true => None,
        false => figures_of(store, symbol),
    };
    let wanted = match figures {
        // The news stand beside them, where the figures would be.
        Some(Err(_)) => timeline::overview(ui, cx, symbol, FILINGS),
        _ => page::columns(ui, grid, [1, 1], |[left, right]| {
            let wanted = timeline::overview(left, cx, symbol, FILINGS);
            stock_news(right, cx, symbol, NEWS);
            wanted
        }),
    };
    match wanted {
        Some(timeline::Wanted::Summary(task)) => state.read(symbol.clone(), task),
        Some(_) => {
            state.has_filings = true;
            state.is_opened = true;
        }
        None => {}
    }
    results(ui, cx, state, symbol);
    // Only Korea tells who buys.
    let flows = store.flows.get(symbol).filter(|f| !f.is_empty());
    if let Some(flows) = flows.filter(|_| symbol.country() == Country::Kr) {
        ui.add_space(SECTION);
        self::flows(ui, flows);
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
        tr!("모의 보유", "Paper shares")
    } else {
        tr!("내 보유", "My shares")
    };
    let currency = symbol.country().currency();
    let named = |name: &str, value: String| Fact {
        name: name.into(),
        value,
    };
    let trend = Trend::of(h.profit_rate.round_dp(4));
    let profit = own::sum(currency, h.profit.abs());
    let rate = format::percent_fine(h.profit_rate.abs());
    page::columns(ui, grid, [1, 1], |[left, right]| {
        let [first, second] = halves(left);
        fact(left, first, &named(title, own::shares(h.quantity)));
        let average = named(
            tr!("평균 단가", "Average cost"),
            own::price(currency, h.average_price),
        );
        fact(left, second, &average);
        let [first, second] = halves(right);
        let value = named(tr!("평가금액", "Value"), own::sum(currency, h.value));
        fact(right, first, &value);
        // The rate is enough as long as the sum is hidden.
        let profit = match own::is_hidden() {
            true => rate,
            false => format!("{profit} · {rate}"),
        };
        change(right, second, tr!("수익", "P/L"), &profit, trend);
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
        YEAR.. | 0 => tr!("52주", "52-week").into(),
        days => trf!("{days}일", "{days}-day"),
    };
    let unknown = || format::UNKNOWN.to_owned();
    let price = |value: Option<Decimal>| value.map_or(unknown(), |v| format::money(currency, v));
    let named = |name: String, value: String| Fact { name, value };
    // The broker only tells it for the stocks that are traded the most.
    let about = || {
        let about = quote.and_then(|q| q.price.checked_mul(volume?));
        about.map_or(unknown(), |v| {
            trf!("약 {}", "about {}", format::amount(currency, v))
        })
    };
    let today = [
        named(
            tr!("오늘 거래량", "Volume today").into(),
            volume.map_or(unknown(), |v| format::count(v) + tr!("주", "")),
        ),
        named(
            tr!("거래대금", "Turnover").into(),
            turnover.map_or_else(about, |v| format::amount(currency, v)),
        ),
    ];
    let year = [
        named(trf!("{time} 최저", "{time} low"), price(low)),
        named(trf!("{time} 최고", "{time} high"), price(high)),
    ];
    page::columns(ui, grid, [1, 1], |sides| {
        for (ui, facts) in sides.into_iter().zip([today, year]) {
            for (cell, known) in halves(ui).into_iter().zip(&facts) {
                fact(ui, cell, known);
            }
        }
    });
}

/// Something with its name above it.
struct Fact {
    name: String,
    value: String,
}

/// Places for two of them next to each other.
fn halves(ui: &mut Ui) -> [Rect; 2] {
    const HEIGHT: f32 = 54.0;
    const GAP: f32 = 32.0;
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (rect.width() - GAP) / 2.0;
    [0.0, width + GAP]
        .map(|x| Rect::from_min_size(pos2(rect.left() + x, rect.top()), vec2(width, HEIGHT)))
}

fn fact(ui: &mut Ui, cell: Rect, fact: &Fact) {
    let id = ui.id().with(("fact", &fact.name));
    let response = ui.interact(cell, id, Sense::hover());
    response.widget_info(|| {
        let text = format!("{} {}", fact.name, fact.value);
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    paint_fact(ui, cell, &fact.name, &fact.value);
}

/// The same for what goes up and down.
fn change(ui: &mut Ui, cell: Rect, name: &str, text: &str, trend: Trend) {
    let response = ui.interact(cell, ui.id().with(("fact", name)), Sense::hover());
    response.widget_info(|| {
        let sign = match trend {
            Trend::Up => "+",
            Trend::Down => format::MINUS,
            Trend::Flat => "",
        };
        WidgetInfo::labeled(WidgetType::Label, true, format!("{name} {sign}{text}"))
    });
    paint_fact(ui, cell, name, "");
    let at = pos2(cell.left(), cell.top() + 31.0);
    let left = Align2::LEFT_CENTER;
    paint_fitted_change(ui, at, left, text, trend, [17.0, 10.0], cell.width());
}

/// The name is small above the value, whose unit is smaller than its digits.
fn paint_fact(ui: &Ui, cell: Rect, name: &str, value: &str) {
    let at = pos2(cell.left(), cell.top() + 9.0);
    let font = theme::regular(13.5);
    text::paint_elided(ui, at, cell.width(), name, font, theme::muted());
    let at = pos2(cell.left(), cell.top() + 31.0);
    text::paint_with_unit(ui, at, value, [20.0, 14.0], cell.width(), theme::text());
}

// --- What the company earns ---------------------------------------------------

type Part = fn(&Figures) -> Option<Decimal>;

fn spoken<const N: usize>(parts: [(Phrase, Part); N]) -> [(&'static str, Part); N] {
    parts.map(|(name, part)| (name.get(), part))
}

fn results(ui: &mut Ui, cx: &mut Cx, state: &mut State, symbol: &Symbol) {
    const SUMS: [(Phrase, Part); 6] = [
        (phrase("매출", "Revenue"), |f| f.revenue),
        (phrase("영업이익", "Operating income"), |f| {
            f.operating_income
        }),
        (phrase("EBITDA", "EBITDA"), |f| f.ebitda),
        (phrase("순이익", "Net income"), |f| f.net_income),
        (
            phrase("영업활동 현금흐름", "Operating cash flow"),
            |f| f.operating_cash_flow,
        ),
        (phrase("잉여현금흐름", "Free cash flow"), |f| {
            f.free_cash_flow
        }),
    ];
    const MARGINS: [(Phrase, Part); 3] = [
        (phrase("매출총이익률", "Gross margin"), |f| {
            f.margin(|f| f.gross_profit)
        }),
        (phrase("영업이익률", "Operating margin"), |f| {
            f.margin(|f| f.operating_income)
        }),
        (phrase("순이익률", "Net margin"), |f| {
            f.margin(|f| f.net_income)
        }),
    ];
    let Some(Ok(f)) = cx.store.fundamentals.get(symbol) else {
        return;
    };
    ui.add_space(SECTION);
    page::section(ui, tr!("실적", "Earnings"), |ui| {
        let choices = [
            Choice::new(By::Quarters, tr!("분기", "Quarterly")),
            Choice::new(By::Years, tr!("연간", "Annual")),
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
            By::Quarters => tr!(
                "분기 실적 자료가 없습니다.",
                "There are no quarterly results."
            ),
            By::Years => tr!("연간 실적 자료가 없습니다.", "There are no annual results."),
        };
        page::empty(ui, text, None);
        return;
    }
    let id = ui.id().with(("result", symbol, state.by == By::Years));
    // Banks don't tell all of them, and a chart without a value only takes room.
    let is_known = |(_, part): &(&str, Part)| list.iter().any(|f| part(f).is_some());
    let (sums, missing): (Vec<_>, Vec<_>) = spoken(SUMS).into_iter().partition(is_known);
    let margins: Vec<_> = spoken(MARGINS).into_iter().filter(is_known).collect();
    charts(ui, id, list, &sums, Unit::Money(f.currency));
    if !margins.is_empty() {
        ui.add_space(30.0);
        charts(ui, id, list, &margins, Unit::Share);
    }
    if !missing.is_empty() {
        ui.add_space(14.0);
        let names: Vec<&str> = missing.iter().map(|(name, _)| *name).collect();
        let text = trf!(
            "공시 자료에 없는 항목: {}",
            "Not in the filings: {}",
            names.join(", ")
        );
        text::paragraph(ui, &text, 13.0, theme::muted());
    }
}

/// One chart for each of them, as many next to each other as there is room for.
fn charts(ui: &mut Ui, id: Id, list: &[Figures], figures: &[(&str, Part)], unit: Unit) {
    const HEIGHT: f32 = 168.0;
    const LEAST: f32 = 180.0;
    const SPACE: f32 = 48.0;
    const BELOW: f32 = 30.0;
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
        let figure = Figure::new(name, unit, &values);
        bars::figure(ui, id.with(name), place, &figure);
    }
}

// --- Who buys -----------------------------------------------------------------

/// Three kinds of investors over the last weeks, newest at the end.
fn flows(ui: &mut Ui, flows: &[Flow]) {
    const DAYS: usize = 20;
    const FLOW: f32 = 104.0;
    const SPACE: f32 = 48.0;
    page::section_about(
        ui,
        tr!("투자자별 순매수", "Net buying by investor"),
        tr!("최근 20거래일", "last 20 trading days"),
        false,
        |_| {},
    );
    let mut days: Vec<&Flow> = flows.iter().take(DAYS).collect();
    days.reverse();
    type Part = fn(&Flow) -> Option<Decimal>;
    let kinds: [(&str, Part); 3] = [
        (tr!("외국인", "Foreign"), |f| f.foreigner),
        (tr!("기관", "Institutions"), |f| f.institution),
        (tr!("개인", "Retail"), |f| f.individual),
    ];
    let size = vec2(ui.available_width(), FLOW);
    let (whole, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (whole.width() - 2.0 * SPACE) / 3.0;
    for (i, (name, part)) in kinds.into_iter().enumerate() {
        let left = whole.left() + i as f32 * (width + SPACE);
        let rect = Rect::from_min_size(pos2(left, whole.top()), vec2(width, FLOW));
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
                (format::month_day(day), values[i])
            }
            None => {
                let latest = values.iter().rev().take(5).flatten();
                (
                    tr!("최근 5일", "Last 5 days").into(),
                    latest.copied().reduce(|a, b| a + b),
                )
            }
        };
        let right = Align2::RIGHT_CENTER;
        let text = sum.map_or(format::UNKNOWN.into(), |v| {
            trf!("{}주", "{} shares", format::count(v.abs()))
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
    let count = list.len();
    list.truncate(most);
    page::section(ui, tr!("이 종목의 뉴스", "News on this stock"), |ui| {
        let (stock, text, name) = if count > most {
            let name = trf!(
                "{} 뉴스 모두 보기",
                "See all news on {}",
                store.name(symbol)
            );
            (
                Some(symbol.clone()),
                trf!("{count}건 모두 보기", "See all {count}"),
                name,
            )
        } else {
            (
                None,
                tr!("전체 뉴스", "All news").into(),
                tr!("전체 뉴스 보기", "See all news").into(),
            )
        };
        if more(ui, &text, &name).clicked() {
            cx.act(Act::News(stock));
        }
    });
    if list.is_empty() {
        let text = news::why_empty(
            store,
            tr!(
                "최근 이 종목을 다룬 뉴스가 없습니다.",
                "There is no recent news on this stock."
            ),
        );
        page::empty(ui, &text, None);
        return;
    }
    for item in list {
        news::cell(ui, cx, item, false);
    }
}
