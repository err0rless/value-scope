//! What comes in from everything that the user owns: what it was month by month, which stocks it
//! came from, and what it would be in a year. It lies below the account, which only has a small
//! way to it, and has the same places for the same kinds of things.

mod payments;
mod stocks;
mod sums;

use std::hash::Hash;

use eframe::egui::{
    Align, Align2, Color32, FontId, Pos2, Rangef, Rect, Response, Sense, Ui, WidgetInfo,
    WidgetType, pos2, vec2,
};
use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{
    Currency, Decimal, Link, Origin, Phrase, Portfolio, Received, Source, Store, Symbol, TradeMode,
    is_english, phrase, tr, trf,
};

use self::sums::{Book, Both, Expected, Span, share};
use super::account::{self, BELOW_HERO, BOTH, money_in, worth};
use super::{Act, Cx, Page, figures};
use crate::chart::bars::{self, About, Figure, Unit};
use crate::format::{self, own};
use crate::theme;
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, Grid, Hero};
use crate::ui::text;
use crate::ui::wheels::{Faces, Turn};
use crate::ui::widgets::{
    Choice, focus_ring, more, named_value, named_width, skeleton, words, words_width,
};

const LABEL: Phrase = phrase("최근 1년 받은 배당", "Dividends, last 12 months");
/// Of a payment in a list.
const LINE: f32 = 34.0;
const SIZE: f32 = 14.5;
const SMALL: f32 = 13.5;

/// What a bar stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum By {
    #[default]
    Month,
    Year,
}

#[derive(Default)]
pub(super) struct State {
    by: By,
    /// Every payment takes the place of the stocks.
    has_all: bool,
    /// The user wants it the other way round from the next frame on.
    is_turning: bool,
    book: Option<Book>,
}

impl State {
    /// For when nobody looks any more.
    pub(super) fn forget(&mut self) {
        self.book = None;
    }
}

/// What is known of what has come.
enum Found<'a> {
    Known(&'a Book, &'a [Received]),
    /// Nobody can tell, and why.
    Unknown(&'a str),
    Waiting,
}

/// How the two currencies of a sum are shown.
struct Sums<'a> {
    portfolio: &'a Portfolio,
    turn: Turn,
}

impl Sums<'_> {
    /// In the one that the user wants to see. Without a rate there may only be the other one.
    fn both(&self, both: Both) -> Faces<String> {
        let [won, dollars] = [0, 1].map(|i| both[i].map(|value| own::sum(BOTH[i], value)));
        let any = won.clone().or(dollars.clone());
        let any = any.unwrap_or_else(|| format::UNKNOWN.to_owned());
        let faces = [won, dollars].map(|text| text.unwrap_or_else(|| any.clone()));
        self.turn.faces(faces)
    }

    /// What is in won stays in won, like on the page of the account.
    fn of(&self, currency: Currency, value: Decimal, won: Option<Decimal>) -> Faces<String> {
        let own = own::sum(currency, value);
        let won = won.filter(|_| currency == Currency::Usd);
        let won = won.map_or_else(|| own.clone(), |won| own::sum(Currency::Krw, won));
        self.turn.faces([won, own])
    }

    /// The same for what is worth as much as now.
    fn now(&self, currency: Currency, value: Decimal) -> Faces<String> {
        let won = account::in_krw(self.portfolio, money_in(currency, value));
        self.of(currency, value, won)
    }
}

pub(super) fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    in_dollars: &mut bool,
    window: Rect,
) {
    let store = cx.store;
    let Some(portfolio) = store.portfolio() else {
        let link = store.link(Source::Toss);
        if !matches!(link, Link::Connecting | Link::Connected) {
            // That page tells how to connect one.
            return cx.act(Act::Go(Page::Account));
        }
        return page::scroll(ui, "income", window, 0..3, |ui, grid| {
            page::columns(ui, grid, [2, 1], |[main, _]| {
                way_back(main, cx);
                let words = [
                    &*LABEL,
                    tr!("계좌 정보를 받고 있습니다.", "Loading your account."),
                ];
                page::waiting_behind(main, grid, page::WAY_BACK, words, 0.0);
            });
        });
    };
    let today = cx.now.date_naive();
    let State {
        by,
        has_all,
        is_turning,
        book,
    } = state;
    let found = match &store.received {
        Some(Ok(all)) => Found::Known(Book::keep(book, store, portfolio, all, today), all),
        Some(Err(why)) => Found::Unknown(why),
        None => Found::Waiting,
    };
    let now = *has_all;
    let next = now != std::mem::take(is_turning);
    *has_all = next;
    *is_turning = page::scroll(ui, "income", window, 0..3, |ui, grid| {
        let [middle, below] = account::heights(grid);
        let id = ui.id().with("currency of sums");
        let sums = Sums {
            portfolio,
            turn: Turn::to(ui.ctx(), id, *in_dollars),
        };
        let wants_all = page::columns(ui, grid, [2, 1], |[main, side]| {
            hero(main, cx, grid, &sums, &found, (by, &mut *in_dollars));
            expected(side, store, grid, &sums);
            if let Found::Unknown(_) = found {
                return false;
            }
            main.add_space(BELOW_HERO);
            bars_of(main, store, grid, &found, *by, *in_dollars, middle);
            side.add_space(BELOW_HERO);
            latest(side, cx, &sums, &found, !now, middle)
        });
        ui.add_space(below);
        let edge = grid.span(0..2).max;
        let id = ui.id().with("below");
        let is_enough = motion::swap(ui, id, [now, next].map(usize::from), |ui| {
            match (now, &found) {
                (true, Found::Known(book, all)) => payments::show(ui, cx, &sums, book, all, edge),
                _ => {
                    stocks::show(ui, cx, &sums, &found, edge);
                    false
                }
            }
        });
        wants_all || is_enough
    });
    if *is_turning {
        ui.ctx().request_repaint();
    }
}

fn way_back(ui: &mut Ui, cx: &mut Cx) {
    let start = ui.cursor().min;
    if page::way_back(
        ui,
        start,
        tr!("계좌 화면으로 돌아가기", "Back to account"),
        tr!("계좌 화면으로 · Esc", "Back to account · Esc"),
    ) {
        cx.act(Act::Go(Page::Account));
    }
}

fn name_of<'a>(store: &'a Store, symbol: Option<&'a Symbol>) -> &'a str {
    symbol.map_or(tr!("알 수 없는 종목", "Unknown stock"), |symbol| {
        store.name(symbol)
    })
}

// --- At the top ---------------------------------------------------------------

/// What has come in a year, and how this year goes.
fn hero(
    ui: &mut Ui,
    cx: &mut Cx,
    grid: &Grid,
    sums: &Sums,
    found: &Found,
    (by, in_dollars): (&mut By, &mut bool),
) {
    /// What the words at the right end take.
    const TAKEN: f32 = 120.0;
    let portfolio = sums.portfolio;
    let is_sample = portfolio.origin == Origin::Sample;
    way_back(ui, cx);
    let is_paper = portfolio.mode == TradeMode::Paper && portfolio.origin == Origin::Live;
    let about = match is_paper {
        true => tr!("모의투자", "Paper"),
        false => tr!("계좌에 들어온 금액", "Paid into your account"),
    };
    let mut currency = |ui: &mut Ui, place: Rect| {
        if portfolio.usd_krw.is_some() {
            let choices = [
                Choice::new(false, tr!("원화", "KRW")).named(tr!("원화로 보기", "Show in KRW")),
                Choice::new(true, tr!("달러", "USD")).named(tr!("달러로 보기", "Show in USD")),
            ];
            words(ui, "currency", (place, Align::Max), in_dollars, &choices);
        }
    };
    let around = match found {
        Found::Waiting => page::waiting_behind(ui, grid, page::WAY_BACK, [&*LABEL, about], 250.0),
        Found::Known(book, _) => {
            let hero = Hero {
                label: &LABEL,
                about,
                is_sample,
                number: sums.both(book.year),
                taken: TAKEN,
            };
            page::hero_behind(ui, grid, page::WAY_BACK, &hero)
        }
        Found::Unknown(why) => {
            let line = page::first_line(ui, grid);
            let ends = line.left() + page::WAY_BACK..=line.right() - TAKEN;
            let free = Rect::from_x_y_ranges(ends, line.y_range());
            let end = page::label(ui, free, &LABEL, about, is_sample);
            currency(ui, line.with_min_x(end + 6.0).expand2(vec2(0.0, 8.0)));
            return page::statement(
                ui,
                grid,
                tr!(
                    "받은 배당을 알 수 없습니다.",
                    "Dividends received are unknown"
                ),
                why,
            );
        }
    };
    currency(ui, around.above);
    let mut below = around.below;
    match found {
        Found::Known(book, all) if !all.is_empty() => {
            let choices = [
                Choice::new(By::Month, tr!("월별", "Monthly"))
                    .named(tr!("월별로 보기", "Show by month")),
                Choice::new(By::Year, tr!("연도별", "Yearly"))
                    .named(tr!("연도별로 보기", "Show by year")),
            ];
            words(ui, "by", (below, Align::Max), by, &choices);
            below.max.x -= words_width(ui, &choices) + 28.0;
            years(ui, sums, &so_far(book, cx.now.date_naive()), below);
        }
        Found::Waiting => {
            let y = below.center().y;
            skeleton(ui, pos2(below.left(), y), 150.0, 14.0);
            skeleton(ui, pos2(below.left() + 178.0, y), 200.0, 14.0);
        }
        _ => {}
    }
}

/// This year next to the same part of the last one, or the last two if it has hardly begun.
fn so_far(book: &Book, today: NaiveDate) -> Vec<(String, Both)> {
    let has_some = |both: &Both| both.iter().flatten().any(|sum| !sum.is_zero());
    if has_some(&book.now) || has_some(&book.before) {
        let same = tr!("지난해 같은 기간", "Same time last year").to_owned();
        return vec![
            (tr!("올해", "This year").to_owned(), book.now),
            (same, book.before),
        ];
    }
    let year = |ago: i32| {
        let year = (today.year() - ago).to_string();
        let span = book.years.iter().find(|span| span.name == year)?;
        has_some(&span.sums).then(|| (trf!("{year}년", "{year}"), span.sums))
    };
    [1, 2].into_iter().filter_map(year).collect()
}

fn years(ui: &mut Ui, sums: &Sums, all: &[(String, Both)], rect: Rect) {
    const SPACE: f32 = 28.0;
    /// While one makes room for the other.
    const LEAST: f32 = 8.0;
    let mut left = 0.0;
    for (name, both) in all {
        let texts = sums.both(*both);
        let end = left + named_width(ui, name, texts.front(), None);
        if end > rect.width() {
            break;
        }
        // The second one goes to wherever the first one ends now, which may not run into it.
        let id = ui.id().with(("sum of", name));
        let way = motion::follow(ui.ctx(), id, left, Spring::WHEEL);
        let start = rect.min + vec2(way.max(left - SPACE + LEAST), 0.0);
        named_value(ui, start, name, &texts, None);
        left = end + SPACE;
    }
}

// --- The bars -----------------------------------------------------------------

/// A column for each month or year.
fn bars_of(
    ui: &mut Ui,
    store: &Store,
    grid: &Grid,
    found: &Found,
    by: By,
    in_dollars: bool,
    height: f32,
) {
    let (book, all) = match found {
        Found::Known(book, all) => (book, all),
        Found::Unknown(_) => return,
        Found::Waiting => {
            let size = vec2(ui.available_width(), height);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            skeleton(ui, rect.left_top() + vec2(0.0, 9.0), 96.0, 11.0);
            return skeleton(ui, rect.left_top() + vec2(0.0, 30.0), 72.0, 14.0);
        }
    };
    if all.is_empty() {
        page::empty(
            ui,
            tr!("아직 받은 배당이 없습니다.", "No dividends received yet."),
            None,
        );
        return;
    }
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let (name, spans) = match by {
        By::Month => (tr!("월별 받은 배당", "Dividends by month"), &book.months),
        By::Year => (tr!("연도별 받은 배당", "Dividends by year"), &book.years),
    };
    let side = usize::from(in_dollars);
    let values = spans.iter();
    let values: Vec<_> = values.map(|s| (s.name.clone(), s.sums[side])).collect();
    let figure = Figure {
        about: &|i| about(store, by, spans.get(i)),
        head: grid.width(1),
        ..Figure::new(name, Unit::Own(BOTH[side]), &values)
    };
    response.widget_info(|| {
        let all = format!("{name}, {}", figure.said());
        WidgetInfo::labeled(WidgetType::Other, true, all)
    });
    bars::figure(ui, ui.id().with(("bars", by)), rect, &figure);
}

/// Whose dividends they were in a month. A year is set against the one before.
fn about(store: &Store, by: By, span: Option<&Span>) -> About {
    const MOST: usize = 2;
    let Some(span) = span else {
        return About::Words(String::new());
    };
    if by == By::Year {
        return match span.is_over {
            true => About::Change,
            false => About::Words(tr!("지금까지", "So far").into()),
        };
    }
    let names = span.stocks.iter().take(MOST);
    let names: Vec<&str> = names.map(|s| name_of(store, s.as_ref())).collect();
    let mut text = names.join(", ");
    if let Some(others @ 1..) = span.stocks.len().checked_sub(MOST) {
        text += &trf!(" 외 {others}", " +{others}");
    }
    About::Words(text)
}

// --- Beside them --------------------------------------------------------------

/// What would come in a year from what the user has now.
fn expected(ui: &mut Ui, store: &Store, grid: &Grid, sums: &Sums) {
    let portfolio = sums.portfolio;
    let top = ui.cursor().top();
    let about = tr!(
        "최근 1년만큼 나온다면, 세전",
        "as in the last 12, before tax"
    );
    page::section_about(
        ui,
        tr!("앞으로 1년 예상", "Next 12 months"),
        about,
        false,
        |_| {},
    );
    let bottom = top + page::hero_height(grid);
    // All of it is as high as the lines beside it.
    let room = bottom - ui.cursor().top();
    let [high, low] = [(0.4 * room).round(), (0.3 * room).floor()];
    let all = Expected::of(store, portfolio);
    let count = all.known + all.unknown.len() + all.waiting;
    if count == 0 {
        page::empty(ui, tr!("가진 주식이 없습니다.", "No stocks held."), None);
        return ui.add_space((bottom - ui.cursor().top()).max(0.0));
    }
    whole(ui, store, sums, &all, count, high);
    for (name, part, what) in [
        (
            tr!("평가금액 대비", "Yield on value"),
            all.value,
            tr!(
                "예상 금액을 그 종목들의 지금 평가금액으로 나눈 값입니다.",
                "The expected amount divided by the current value of those stocks."
            ),
        ),
        (
            tr!("산 금액 대비", "Yield on cost"),
            all.cost,
            tr!(
                "예상 금액을 그 종목들을 사는 데 쓴 금액으로 나눈 값입니다.",
                "The expected amount divided by what you paid for those stocks."
            ),
        ),
    ] {
        if all.known == 0 && all.waiting > 0 {
            let size = vec2(ui.available_width(), low);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let (left, font) = (Align2::LEFT_CENTER, theme::regular(SIZE));
            text::paint(ui, rect.left_center(), left, name, font, theme::muted());
            skeleton(ui, rect.right_center() - vec2(48.0, 0.0), 48.0, 11.0);
            continue;
        }
        let rate = share(portfolio, all.sum, part).filter(|_| all.known > 0);
        figures::fact(ui, low, name, rate.map(percent), what);
    }
    ui.add_space((bottom - ui.cursor().top()).max(0.0));
}

/// The sum, and of how many stocks it is.
fn whole(ui: &mut Ui, store: &Store, sums: &Sums, all: &Expected, count: usize, height: f32) {
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let name = match (all.waiting, all.unknown.len()) {
        (0, 0) => trf!("보유 종목 {count}개", "{count} holdings"),
        (0, _) => {
            let known = all.known;
            trf!("{count}개 중 {known}개 종목", "{known} of {count} stocks")
        }
        (waiting, _) => {
            let known = count - waiting;
            trf!("{count}개 중 {known}개 확인", "{known} of {count} checked")
        }
    };
    let value: Option<Faces<String>> = (all.known > 0).then(|| {
        let write = |currency| worth(sums.portfolio, all.sum, currency, own::sum);
        sums.turn.faces(BOTH.map(write))
    });
    let names: Vec<&str> = all
        .unknown
        .iter()
        .map(|symbol| store.name(symbol))
        .collect();
    let info = || {
        let value = value
            .as_ref()
            .map_or(tr!("알 수 없음", "unknown"), |value| value.front());
        WidgetInfo::labeled(
            WidgetType::Label,
            true,
            trf!(
                "1년 예상 배당, {name} {value}",
                "Expected dividends in a year, {name} {value}"
            ),
        )
    };
    let response = figures::place(ui, "expected", rect, figures::read(), info);
    menus::explain_beside(&response, |ui| {
        let what = tr!(
            "지금 가진 수량에 최근 1년의 주당 배당을 곱해 더했습니다. 회사가 배당을 바꾸면 \
                    달라지고, 원화로 보면 환율에 따라서도 달라집니다.",
            "The sum of the shares you hold now times the dividends per share of the last 12 months. It changes when a company changes its dividend and, in KRW, with the exchange rate."
        );
        text::paragraph(ui, what, SMALL, theme::text());
        if !names.is_empty() {
            let words = trf!(
                "배당을 알 수 없어 뺀 종목: {}",
                "Left out, as their dividends are unknown: {}",
                names.join(", ")
            );
            text::paragraph(ui, &words, 13.0, theme::muted());
        }
    });
    let left = Align2::LEFT_CENTER;
    let at = rect.left_center() + vec2(0.0, 2.0);
    let end = text::paint(ui, at, left, &name, theme::regular(SIZE), theme::muted());
    let at = rect.right_center();
    match value {
        Some(value) => {
            let room = at.x - end.right() - 16.0;
            paint(ui, at, &value, (theme::semibold, 26.0), room, theme::text());
        }
        None if all.waiting > 0 => skeleton(ui, at - vec2(110.0, 0.0), 110.0, 20.0),
        None => {
            let (right, font) = (Align2::RIGHT_CENTER, theme::semibold(16.0));
            text::paint(ui, at, right, format::UNKNOWN, font, theme::muted());
        }
    }
}

/// The last payments. Returns whether the user wants to see all of them.
fn latest(
    ui: &mut Ui,
    cx: &mut Cx,
    sums: &Sums,
    found: &Found,
    has_way: bool,
    height: f32,
) -> bool {
    let top = ui.cursor().top();
    let mut is_wanted = false;
    let count = |top: f32| (((top + height) - (top + 30.0)) / LINE).floor() as usize;
    match found {
        Found::Known(book, all) if !all.is_empty() => {
            page::section(ui, tr!("받은 내역", "Payments"), |ui| {
                if has_way {
                    is_wanted = more(
                        ui,
                        tr!("모두 보기", "See all"),
                        tr!("받은 내역 모두 보기", "See all payments"),
                    )
                    .clicked();
                }
            });
            for (i, (r, both)) in all.iter().zip(&book.each).take(count(top)).enumerate() {
                latest_row(ui, cx, sums, i, r, *both);
            }
        }
        Found::Waiting => {
            page::section(ui, tr!("받은 내역", "Payments"), |_| {});
            for i in 0..count(top) {
                let size = vec2(ui.available_width(), LINE);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let wide = 120.0 + ((i * 37) % 60) as f32;
                skeleton(ui, rect.left_center(), wide, 11.0);
                skeleton(ui, rect.right_center() - vec2(64.0, 0.0), 64.0, 11.0);
            }
        }
        // The words on the left say why there is nothing.
        _ => {}
    }
    is_wanted
}

/// The day, whose it was and how much.
fn latest_row(ui: &mut Ui, cx: &mut Cx, sums: &Sums, i: usize, r: &Received, both: Both) {
    // Hyphens are wider than dots.
    let before_name = if is_english() { 98.0 } else { 88.0 };
    let name = name_of(cx.store, r.symbol.as_ref());
    let sum = sums.of(r.currency, r.net, both[0]);
    let day = format::short_day(r.day);
    let spoken = format!("{day} {name} {}", sum.front());
    let is_way = r.symbol.is_some();
    let response = row(ui, ("latest", i), LINE, &spoken, is_way, |ui, rect| {
        let left = Align2::LEFT_CENTER;
        let at = rect.left_center();
        text::paint_number(ui, at, left, &day, theme::regular(SIZE), theme::muted());
        let size = (theme::semibold as fn(f32) -> FontId, SIZE);
        let start = at + vec2(before_name, 0.0);
        let room = rect.right() - start.x;
        let end = paint(
            ui,
            rect.right_center(),
            &sum,
            size,
            0.55 * room,
            theme::text(),
        );
        let room = end - start.x - 14.0;
        text::paint_elided(ui, start, room, name, theme::regular(SIZE), theme::text());
    });
    if let Some(symbol) = r.symbol.as_ref().filter(|_| response.clicked()) {
        cx.act(Act::Open(symbol.clone()));
    }
}

// --- Lists --------------------------------------------------------------------

/// A row that leads to its stock if that is known.
fn row(
    ui: &mut Ui,
    id: impl Hash,
    height: f32,
    name: &str,
    is_way: bool,
    add: impl FnOnce(&mut Ui, Rect),
) -> Response {
    if is_way {
        return page::row(ui, id, height, name, |ui, rect, _| add(ui, rect));
    }
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, name));
    add(ui, rect);
    response
}

/// A sum with its right end there, smaller where it doesn't fit. Returns where it begins.
fn paint(
    ui: &Ui,
    right: Pos2,
    sum: &Faces<String>,
    (font, size): (fn(f32) -> FontId, f32),
    room: f32,
    color: Color32,
) -> f32 {
    let lay_out = |text: &str| text::fitted_number(ui, text, font, size, 10.0, room);
    let width = lay_out(sum.front()).size().x;
    sum.paint(ui.painter(), color, |text| {
        text::placed(right, Align2::RIGHT_CENTER, lay_out(text))
    });
    right.x - width
}

/// Where the columns of a list are. What is true of every share ends with the second column of
/// the page, at the edge, and what has become of it for the user with the third.
struct Table<C> {
    name: Rangef,
    /// Right ends and widths.
    cells: Vec<(C, f32, f32)>,
}

impl<C: Copy> Table<C> {
    /// `before` is what stands in front of the names.
    fn of(rect: Rect, edge: f32, before: f32, left: &[(C, f32)], right: &[(C, f32)]) -> Self {
        let sum = |cells: &[(C, f32)]| cells.iter().map(|(_, width)| width).sum::<f32>();
        let start = rect.left() + before;
        // In a wide window everything moves apart, and not only the names from the numbers.
        let apart = (0.55 * (edge - start) / sum(left).max(1.0)).max(1.0);
        let mut cells = Vec::new();
        let mut add = |list: &[(C, f32)], mut end: f32, scale: f32| {
            for (cell, width) in list.iter().rev() {
                cells.push((*cell, end, width * scale));
                end -= width * scale;
            }
            end
        };
        add(
            right,
            rect.right(),
            (rect.right() - edge) / sum(right).max(1.0),
        );
        let end = add(left, edge, apart);
        Self {
            name: Rangef::new(start, end),
            cells,
        }
    }
}

/// The name of a column above its numbers, which explains itself.
fn head(ui: &mut Ui, right: Pos2, name: &str, what: &str) {
    let galley = text::line(ui, name, theme::regular(SMALL));
    let size = vec2(galley.size().x, 22.0);
    let place = Align2::RIGHT_CENTER.anchor_size(right, size);
    let response = ui.interact(place, ui.id().with(("head", name)), figures::read());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, name));
    focus_ring(ui, &response, place.expand2(vec2(4.0, 0.0)), 4.0);
    menus::explain(&response, 300.0, |ui| {
        text::paragraph(ui, what, SMALL, theme::text());
    });
    text::put(
        ui.painter(),
        right,
        Align2::RIGHT_CENTER,
        galley,
        theme::muted(),
    );
}

fn percent(rate: Decimal) -> String {
    match rate.is_zero() {
        true => "0%".into(),
        false => format::percent_fine(rate),
    }
}
