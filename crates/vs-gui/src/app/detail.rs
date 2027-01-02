//! A stock one level deeper. What its figures say stands there in plain sentences, and beside
//! them are the charts behind the chosen one. Below that is what its owners get. Then it is
//! compared with others in the same business, and a Korean one with what is borrowed to bet on it.

mod dividends;
mod everything;
mod evidence;
pub(super) mod find;
mod findings;
mod movement;
mod peers;
mod pressure;
mod rivals;

use eframe::egui::{
    Align2, Context, Id, Layout, Pos2, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{
    Candle, Command, Country, Fundamentals, Interval, Link, Origin, Source, Store, Symbol, tr, trf,
};

use self::find::{Turn, Way};
use self::findings::{Figure, Finding, Subject};
use super::figures::{self, course::Courses};
use super::stock::figures_of;
use super::{Act, Cx, Page, ai, is_cut_off};
use crate::format;
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, Grid, SECTION};
use crate::ui::spot;
use crate::ui::text;
use crate::ui::widgets::{Button, focus_ring, icon_button, skeleton};

#[derive(Default)]
pub(super) struct State {
    /// The one whose charts are shown.
    subject: Subject,
    /// Another one that somebody looks for, which is like a click on it.
    wanted: Option<Subject>,
    evidence: evidence::State,
    dividends: dividends::State,
    rivals: rivals::State,
    everything: everything::State,
    courses: Courses,
    seen: Option<Seen>,
    /// The place of what leads to the search for figures, as long as it can be seen.
    control: Option<Rect>,
}

/// When the page was there last, and what for.
#[derive(Clone, PartialEq)]
struct Seen {
    symbol: Symbol,
    /// Whether the broker could be reached.
    is_connected: bool,
    frame: u64,
}

impl State {
    /// For somebody who wants everything again, as if the page had just been opened.
    pub(super) fn ask_again(&mut self) {
        if let Some(seen) = &mut self.seen {
            seen.frame = 0;
        }
    }

    /// For when nobody looks any more at what may not be kept.
    pub(super) fn forget(&mut self) {
        self.dividends.forget();
    }

    /// Goes to a line of the page, and shows what it belongs to before.
    fn go(&mut self, ctx: &Context, Way { line, turn }: Way) {
        match turn {
            Turn::Nothing => {}
            Turn::Subject(subject) => self.wanted = Some(subject),
            Turn::Metric(metric) => self.rivals.turn_to(metric),
            Turn::By(by) => self.everything.turn_to(by),
            Turn::Parts => self.dividends.show_parts(),
        }
        spot::find(ctx, line);
    }

    /// Asks for what no other page shows: whenever this one is opened, and again as soon as the
    /// broker can be reached. The engine sees to it that nothing is loaded for nothing.
    fn ask(&mut self, ui: &Ui, cx: &mut Cx, symbol: &Symbol) {
        let now = Seen {
            symbol: symbol.clone(),
            is_connected: cx.store.link(Source::Toss) == &Link::Connected,
            frame: ui.ctx().cumulative_frame_nr(),
        };
        let last = self.seen.replace(now.clone());
        if last.as_ref().is_none_or(|last| last.symbol != *symbol) {
            self.subject = Subject::default();
            self.evidence = evidence::State::default();
            self.dividends.start_over();
            self.rivals.start_over();
            spot::forget(ui.ctx());
        }
        let is_open = last.is_some_and(|last| {
            let frame = now.frame;
            last.frame + 1 >= frame && Seen { frame, ..last } == now
        });
        if is_open {
            return;
        }
        cx.send(Command::LoadDetail(symbol.clone()));
        cx.send(Command::LoadScreening);
        if !cx
            .store
            .candles
            .contains_key(&(symbol.clone(), Interval::Day))
        {
            cx.send(Command::LoadCandles(symbol.clone(), Interval::Day));
        }
    }
}

/// Whether there is more to say about it. A fund has no business of its own, and the page of it
/// shows all that is known.
pub(super) fn has_more(store: &Store, symbol: &Symbol) -> bool {
    let is_fund = store.stocks.get(symbol).is_some_and(|stock| stock.is_etf);
    !is_fund && !store.funds.contains_key(symbol)
}

pub(super) fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    symbol: Option<&Symbol>,
    window: Rect,
) {
    let Some(symbol) = symbol else {
        // That page tells how to find one.
        return cx.act(Act::Go(Page::Stock));
    };
    let has_more = has_more(cx.store, symbol);
    if has_more {
        state.ask(ui, cx, symbol);
    }
    state.control = None;
    page::scroll(ui, ("detail", symbol), window, 0..3, |ui, grid| {
        if !has_more {
            top(ui, cx, grid, symbol, None);
            return nothing(ui, cx, grid);
        }
        summary(ui, cx, grid, state, symbol);
        ui.add_space(SECTION);
        ui.push_id("dividends", |ui| {
            dividends::show(ui, cx, grid, &mut state.dividends, symbol);
        });
        ui.add_space(SECTION);
        // Each list of rows has a mark of its own for the chosen one.
        ui.push_id("rivals", |ui| {
            rivals::show(ui, cx, grid, &mut state.rivals, symbol);
        });
        if symbol.country() == Country::Kr {
            ui.add_space(SECTION);
            pressure::show(ui, cx.store, grid, symbol);
        }
        everything::show(ui, cx.store, grid, &mut state.everything, symbol);
    });
}

/// For a fund, which only the history of the app leads to.
fn nothing(ui: &mut Ui, cx: &mut Cx, grid: &Grid) {
    let words = tr!(
        "여러 종목을 담은 상품이라 매출이나 빚처럼 살펴볼 실적이 없습니다. \
                 지급한 분배금은 종목 화면에서 볼 수 있습니다.",
        "A fund holds many stocks, so it has no revenue or debt of its own to look at. Its distributions are on the stock page."
    );
    page::statement(
        ui,
        grid,
        tr!(
            "ETF는 한 회사의 주식이 아닙니다.",
            "An ETF is not the stock of one company."
        ),
        words,
    );
    ui.add_space(18.0);
    if Button::new(tr!("종목 화면 보기", "Open stock page"))
        .show(ui)
        .clicked()
    {
        cx.act(Act::Go(Page::Stock));
    }
}

/// The first line: the way back, which stock this is, and where there is more than a screen of it,
/// the way to a single figure.
fn top(ui: &mut Ui, cx: &mut Cx, grid: &Grid, symbol: &Symbol, control: Option<&mut Option<Rect>>) {
    let store = cx.store;
    let line = page::first_line(ui, grid);
    let title = store.name(symbol);
    let name = trf!(
        "{title} 종목 화면으로 돌아가기",
        "Back to the stock page of {title}"
    );
    let is_left = page::way_back(
        ui,
        line.min,
        &name,
        tr!("종목 화면으로 · Esc", "Back to stock · Esc"),
    );
    if is_left {
        cx.act(Act::Go(Page::Stock));
    }
    let market = store.stocks.get(symbol).map_or("", |s| s.market.as_str());
    let about = match market {
        "" if title == symbol.as_str() => String::new(),
        "" => symbol.to_string(),
        market => format!("{symbol} · {}", format::exchange(market)),
    };
    let quote = store.quotes.get(symbol);
    let figures = store.fundamentals.get(symbol).and_then(|f| f.as_ref().ok());
    let is_sample = quote.is_some_and(|q| q.origin == Origin::Sample)
        || figures.is_some_and(|f| f.origin == Origin::Sample);
    let mut line = line.with_min_x(line.left() + page::WAY_BACK);
    if let Some(place) = control {
        let find = find::control(ui, line);
        if find.clicked() {
            cx.act(Act::Find);
        }
        *place = ui.is_rect_visible(find.rect).then_some(find.rect);
        line.max.x = find.rect.left() - 20.0;
    }
    page::label(
        ui,
        line,
        &trf!("{title} 상세", "{title} details"),
        &about,
        is_sample,
    );
}

/// What is known of the company, and its price on earlier days. What it costs can only be told
/// together with what it has cost before.
fn known<'a>(
    store: &'a Store,
    symbol: &Symbol,
) -> (
    Option<Result<&'a Fundamentals, &'a str>>,
    Option<&'a [Candle]>,
) {
    let days = store.candles.get(&(symbol.clone(), Interval::Day));
    let days = days.map(|(days, _)| days.as_slice());
    let known = figures_of(store, symbol);
    let known = known.filter(|f| f.is_err() || days.is_some() || is_cut_off(store));
    (known, days)
}

/// What the figures say about five subjects, and the evidence for one of them beside that.
fn summary(ui: &mut Ui, cx: &mut Cx, grid: &Grid, state: &mut State, symbol: &Symbol) {
    let (known, days) = known(cx.store, symbol);
    let f = match known {
        Some(Ok(f)) => Some(f),
        Some(Err(why)) => {
            top(ui, cx, grid, symbol, Some(&mut state.control));
            return page::statement(
                ui,
                grid,
                tr!(
                    "이 회사의 실적은 알 수 없습니다.",
                    "The results of this company are unknown."
                ),
                why,
            );
        }
        None => None,
    };
    let has_days = days.is_some_and(|days| !days.is_empty());
    if let (Some(f), Some(days)) = (f, days) {
        state.courses.update(f, days);
    }
    let courses = has_days.then_some(&state.courses);
    page::columns(ui, grid, [2, 1], |[main, side]| {
        top(main, cx, grid, symbol, Some(&mut state.control));
        let Some(f) = f else {
            return waiting(main, grid);
        };
        page::statement(main, grid, &findings::headline(f, courses), "");
        main.add_space(26.0);
        let now = state.subject;
        state.subject = state.wanted.take().unwrap_or(now);
        let has_ai = ai::is_on(cx.store);
        for subject in Subject::ALL {
            let row = row(main, f, courses, subject, (now == subject, has_ai));
            if row.is_chosen {
                state.subject = subject;
            }
            if let Some(seen) = row.question {
                cx.act(Act::Point(seen));
            }
        }
        let way = [now as usize, state.subject as usize];
        motion::swap(side, side.id().with("evidence"), way, |ui| {
            evidence::show(ui, &mut state.evidence, f, courses, now);
        });
    });
}

/// Between the start of a row and its sentence.
const NAME: f32 = 156.0;
/// Above and below the contents of a row.
const PAD: f32 = 11.0;
/// Of the figures below a sentence.
const SMALL: f32 = 13.5;

/// The places of the words in a row, whose lines stand side by side.
fn lines(rect: Rect) -> [f32; 2] {
    [rect.top() + PAD + 9.0, rect.top() + PAD + 32.0]
}

/// What the row about a subject goes by for who looks for it.
fn line_of(symbol: &Symbol, subject: Subject) -> Id {
    spot::name((symbol, subject))
}

/// What somebody does with a row.
struct Clicked {
    is_chosen: bool,
    /// What the row says, for a question about it.
    question: Option<String>,
}

/// The answer, the sentence that it is short for, and what that is made from.
fn row(
    ui: &mut Ui,
    f: &Fundamentals,
    courses: Option<&Courses>,
    subject: Subject,
    (is_chosen, has_ai): (bool, bool),
) -> Clicked {
    /// Of the button at the end.
    const ASK: f32 = 30.0;
    let finding = findings::of(subject, f, courses);
    let end = if has_ai { ASK + 12.0 } else { 0.0 };
    let width = ui.available_width() - NAME - end;
    let words = text::prose(ui, &finding.words, theme::regular(16.0), width);
    let height = (words.size().y + 26.0).max(46.0) + 2.0 * PAD;
    let name = spoken(subject, &finding);
    let id = (&f.symbol, subject);
    let response = page::choice_row(ui, id, height, &name, is_chosen, |ui, rect, on| {
        let left = Align2::LEFT_CENTER;
        let [first, second] = lines(rect);
        let at = pos2(rect.left(), first);
        let color = theme::muted().lerp_to_gamma(theme::text(), on);
        text::paint(ui, at, left, subject.name(), theme::regular(14.0), color);
        let (word, color) = match &finding.verdict {
            Some(word) => (word.as_str(), theme::text()),
            None => (format::UNKNOWN, theme::muted()),
        };
        let at = pos2(rect.left(), second);
        let font = theme::semibold(17.0);
        text::paint_elided(ui, at, NAME - 12.0, word, font, color);
        let at = pos2(rect.left() + NAME, rect.top() + PAD);
        let below = at.y + words.size().y + 15.0;
        ui.painter().galley(at, words, theme::text());
        let all = &finding.figures;
        figures(ui, subject, pos2(at.x, below), width, all, f, courses);
    });
    let mut question = None;
    if has_ai && finding.verdict.is_some() {
        let row = response.rect;
        let at = pos2(row.right() - page::ROW_INSET, row.center().y);
        let place = Align2::RIGHT_CENTER.anchor_size(at, vec2(ASK, ASK));
        let name = trf!("{} AI에 물어보기", "{}: ask AI", subject.name());
        // Five of them at once would only be in the way.
        let (ctx, last) = (ui.ctx().clone(), response.id.with("asks"));
        let button: Option<Id> = ctx.data(|data| data.get_temp(last));
        let is_near = ui.rect_contains_pointer(row) || response.has_focus();
        let is_near = is_near || button.is_some_and(|id| ctx.memory(|m| m.has_focus(id)));
        let shown = motion::on(&ctx, last, is_near || is_chosen, Spring::QUICK);
        let button = ui.push_id(id, |ui| {
            inside(ui, "ask", place, Layout::default(), |ui| {
                ui.multiply_opacity(shown.clamp(0.0, 1.0));
                icon_button(ui, Icon::Sparkle, &name, true)
            })
        });
        let button = button.inner;
        ctx.data_mut(|data| data.insert_temp(last, button.id));
        question = button.clicked().then(|| quoted(subject, &finding));
    }
    Clicked {
        is_chosen: response.clicked(),
        question,
    }
}

/// The row as it is given to the assistant, like [`vs_core::AiTask::Ask`] wants it.
fn quoted(subject: Subject, finding: &Finding) -> String {
    let verdict = finding.verdict.as_deref().unwrap_or(format::UNKNOWN);
    let figures = finding.figures.iter().map(said);
    let figures = figures.collect::<Vec<_>>().join(", ");
    format!("{} {verdict}\n{} {figures}", subject.name(), finding.words)
}

/// A few figures in a line. Who points at one, or goes there with the keyboard, learns what it
/// means.
fn figures(
    ui: &mut Ui,
    subject: Subject,
    at: Pos2,
    width: f32,
    all: &[Figure],
    f: &Fundamentals,
    courses: Option<&Courses>,
) {
    const SPACE: f32 = 22.0;
    let left = Align2::LEFT_CENTER;
    let mut x = at.x;
    for figure in all {
        let name = text::line(ui, &figure.name, theme::regular(SMALL));
        let value = text::number(ui, &figure.value, theme::semibold(SMALL));
        let wide = name.size().x + 6.0 + value.size().x;
        if x + wide > at.x + width {
            break;
        }
        let place = left.anchor_size(pos2(x, at.y), vec2(wide, 20.0));
        let color = match figure.value.as_str() {
            format::UNKNOWN => theme::muted(),
            _ => theme::text(),
        };
        text::put(
            ui.painter(),
            place.left_center(),
            left,
            name,
            theme::muted(),
        );
        let right = Align2::RIGHT_CENTER;
        text::put(ui.painter(), place.right_center(), right, value, color);
        if let Some(kind) = figure.kind {
            let id = ui.id().with(("figure", &f.symbol, subject, kind));
            let response = ui.interact(place, id, figures::read());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, said(figure)));
            focus_ring(ui, &response, place.expand2(vec2(2.0, -1.0)), 4.0);
            menus::explain(&response, 320.0, |ui| {
                figures::explain(ui, f, kind, courses.and_then(|all| all.of(kind)));
            });
        }
        x += wide + SPACE;
    }
}

/// The row as screen readers say it.
fn spoken(subject: Subject, finding: &Finding) -> String {
    let verdict = finding
        .verdict
        .as_deref()
        .unwrap_or(tr!("알 수 없음", "unknown"));
    let figures = finding.figures.iter().map(said);
    let figures = figures.collect::<Vec<_>>().join(", ");
    let words = format!("{}, {verdict}. {} {figures}", subject.name(), finding.words);
    words.trim_end().into()
}

fn said(figure: &Figure) -> String {
    match figure.value.as_str() {
        format::UNKNOWN => trf!("{} 알 수 없음", "{} unknown", figure.name),
        value => format!("{} {value}", figure.name),
    }
}

/// The same rows while the figures are on their way.
fn waiting(ui: &mut Ui, grid: &Grid) {
    let size = grid.headline();
    let line = text::leading(size);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0 * line), Sense::hover());
    for (i, share) in [0.44, 0.6].into_iter().enumerate() {
        let y = rect.top() + (i as f32 + 0.5) * line;
        skeleton(ui, pos2(rect.left(), y), share * rect.width(), 0.6 * size);
    }
    ui.add_space(26.0);
    for (i, subject) in Subject::ALL.into_iter().enumerate() {
        let size = vec2(ui.available_width(), 50.0 + 2.0 * PAD);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let [first, second] = lines(rect);
        let at = pos2(rect.left(), first);
        let font = theme::regular(14.0);
        text::paint(
            ui,
            at,
            Align2::LEFT_CENTER,
            subject.name(),
            font,
            theme::muted(),
        );
        skeleton(ui, pos2(rect.left(), second), 78.0, 12.0);
        let room = rect.width() - NAME;
        let share = 0.62 + 0.06 * ((i * 2) % 5) as f32;
        skeleton(ui, pos2(rect.left() + NAME, first), share * room, 12.0);
        skeleton(
            ui,
            pos2(rect.left() + NAME, second + 5.0),
            0.55 * share * room,
            10.0,
        );
    }
}
