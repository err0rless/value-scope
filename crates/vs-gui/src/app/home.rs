//! The first page: the account, its stocks, and those that the user watches. Nothing else is
//! here. American stocks come first everywhere, as they are what the user trades most.

use std::collections::BTreeSet;

use eframe::egui::{
    Align, Align2, Context, Layout, Rangef, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::NaiveDate;
use vs_core::{
    Country, Currency, Decimal, Holding, Interval, Link, Money, Origin, Portfolio, Source, Store,
    Symbol, Time, TradeMode,
};

use super::{Act, Cx, Page, is_cut_off};
use crate::chart::curve::{self, Curve, curve};
use crate::chart::spark;
use crate::choices::Choices;
use crate::format::{self, own};
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, Grid, Hero};
use crate::ui::text;
use crate::ui::wheels::{Faces, Turn};
use crate::ui::widgets::{
    Choice, Trend, eye_button, icon_button, more, named_value, named_width, paint_fitted_change,
    refresh_button, skeleton, words,
};

/// Between the three lines at the top and what is below them.
const BELOW_HERO: f32 = 30.0;
/// The curve and what stands beside it.
const MIDDLE: f32 = 206.0;
const BELOW_MIDDLE: f32 = 50.0;

/// What sums can be in, in the order of the two words above them.
const BOTH: [Currency; 2] = [Currency::Krw, Currency::Usd];

pub(super) struct State {
    /// Sums are in dollars instead of won.
    in_dollars: bool,
    /// How many months the curve goes back.
    months: u32,
    past: Option<Past>,
    refresh: Option<Refresh>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            in_dollars: false,
            months: 6,
            past: None,
            refresh: None,
        }
    }
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    page::scroll(ui, "home", window, 0..3, |ui, grid| {
        // A higher window gives more room to the curve, but the lists need some, too.
        let middle = MIDDLE + (grid.spare * 0.4).clamp(-40.0, 200.0).round();
        page::columns(ui, grid, [2, 1], |[main, side]| {
            let Some(portfolio) = cx.store.portfolio() else {
                no_account(main, cx, grid);
                watched(side, cx);
                return;
            };
            let id = main.id().with("currency of sums");
            let turn = Turn::to(main.ctx(), id, state.in_dollars);
            account(main, cx, state, grid, portfolio, turn);
            main.add_space(BELOW_HERO);
            if past(cx.store, state, portfolio) {
                way(main, state, turn, middle);
                main.add_space(BELOW_MIDDLE);
            }
            holdings(main, cx, portfolio, turn);
            cash(side, portfolio, grid);
            side.add_space(BELOW_HERO);
            spread(side, portfolio, state.currency(), middle);
            side.add_space(BELOW_MIDDLE);
            watched(side, cx);
        });
    });
}

impl State {
    fn currency(&self) -> Currency {
        BOTH[usize::from(self.in_dollars)]
    }

    /// The user wants to have everything anew.
    pub(super) fn refresh(&mut self, ctx: &Context, store: &Store) {
        self.refresh = Some(Refresh {
            since: ctx.input(|i| i.time),
            at: store.portfolio().and_then(|portfolio| portfolio.at),
        });
    }
}

/// What the user has asked for, and waits for.
struct Refresh {
    since: f64,
    /// How new the amounts were that they saw.
    at: Option<Time>,
}

impl Refresh {
    /// Whether newer amounts may still come.
    fn is_open(&self, ctx: &Context, store: &Store, portfolio: &Portfolio) -> bool {
        /// An answer may be there before anybody has seen that there was a question.
        const LEAST: f64 = 0.2;
        const MOST: f64 = 8.0;
        let seconds = ctx.input(|i| i.time) - self.since;
        let is_older = portfolio.at <= self.at;
        // Samples stay as they are.
        let may_come = portfolio.origin != Origin::Sample && !is_cut_off(store);
        seconds < LEAST || (seconds < MOST && is_older && may_come)
    }
}

/// Everything in won. `None` if something is in dollars and nobody knows their price.
pub(super) fn in_krw(portfolio: &Portfolio, money: Money) -> Option<Decimal> {
    if money.usd.is_zero() {
        return Some(money.krw);
    }
    let dollars = money.usd.checked_mul(portfolio.usd_krw?)?;
    money.krw.checked_add(dollars)
}

/// Everything in one currency.
fn convert(portfolio: &Portfolio, money: Money, to: Currency) -> Option<Decimal> {
    match to {
        Currency::Krw => in_krw(portfolio, money).map(|won| won.round()),
        Currency::Usd if money.krw.is_zero() => Some(money.usd),
        Currency::Usd => {
            let won = money.krw.checked_div(portfolio.usd_krw?)?;
            money.usd.checked_add(won).map(|v| v.round_dp(2))
        }
    }
}

fn sum(a: Money, b: Money) -> Money {
    Money {
        krw: a.krw.saturating_add(b.krw),
        usd: a.usd.saturating_add(b.usd),
    }
}

/// The stocks and the cash, if anybody knows how much that is.
pub(super) fn total(portfolio: &Portfolio) -> Option<Money> {
    Some(sum(portfolio.value, portfolio.cash?))
}

/// In one currency if possible, otherwise both next to each other.
fn worth(
    portfolio: &Portfolio,
    money: Money,
    to: Currency,
    show: fn(Currency, Decimal) -> String,
) -> String {
    match convert(portfolio, money, to) {
        Some(value) => show(to, value),
        None if money.krw.is_zero() => show(Currency::Usd, money.usd),
        None => own::text(|| {
            let (dollars, won) = (
                show(Currency::Usd, money.usd),
                show(Currency::Krw, money.krw),
            );
            format!("{dollars} · {won}")
        }),
    }
}

/// What a change is relative to what was there before it.
fn rate(portfolio: &Portfolio, change: Money, value: Money) -> Option<Decimal> {
    let change = in_krw(portfolio, change)?;
    let before = in_krw(portfolio, value)?.checked_sub(change)?;
    (before > Decimal::ZERO)
        .then(|| change.checked_div(before))
        .flatten()
}

fn trend_of(portfolio: &Portfolio, money: Money) -> Trend {
    match in_krw(portfolio, money) {
        Some(krw) => Trend::of(krw.round()),
        None if money.krw.is_sign_positive() == money.usd.is_sign_positive() => {
            Trend::of(money.krw.saturating_add(money.usd))
        }
        None => Trend::Flat,
    }
}

/// Money in one currency.
fn money_in(currency: Currency, value: Decimal) -> Money {
    let none = Decimal::ZERO;
    match currency {
        Currency::Krw => Money {
            krw: value,
            usd: none,
        },
        Currency::Usd => Money {
            krw: none,
            usd: value,
        },
    }
}

/// How much there is, and how it has changed.
fn account(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    grid: &Grid,
    portfolio: &Portfolio,
    turn: Turn,
) {
    let is_sample = portfolio.origin == Origin::Sample;
    let (label, shown) = match total(portfolio) {
        Some(total) => ("총 자산", total),
        None => ("보유 주식 평가금액", portfolio.value),
    };
    let mut about = Vec::new();
    if !is_sample {
        if portfolio.mode == TradeMode::Paper {
            about.push("모의투자".to_owned());
        }
        let at = portfolio.at;
        about.extend(at.map(|at| format!("{} 기준", format::ago(cx.now, at))));
    }
    let sums = BOTH.map(|currency| worth(portfolio, shown, currency, own::sum));
    let around = page::hero(
        ui,
        grid,
        &Hero {
            label,
            about: &about.join(" · "),
            is_sample,
            number: turn.faces(sums),
            taken: 250.0,
        },
    );
    let layout = Layout::left_to_right(Align::Center);
    inside(ui, "refresh", around.above, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let refresh = state.refresh.as_ref();
        let waits = refresh.is_some_and(|refresh| refresh.is_open(ui.ctx(), cx.store, portfolio));
        let turn = motion::spin(ui.ctx(), ui.id().with("turn"), waits);
        if refresh_button(ui, "새로 고침 (F5)", turn).clicked() {
            cx.act(Act::Refresh);
        }
        let hides_money = cx.choices.hides_money;
        let label = match hides_money {
            true => "자산 보기 (Ctrl+H)",
            false => "자산 숨기기 (Ctrl+H)",
        };
        let id = ui.id().with("crossed");
        let crossed = motion::on(ui.ctx(), id, hides_money, Spring::QUICK);
        if eye_button(ui, label, crossed).clicked() {
            cx.act(Act::Arrange(Choices {
                hides_money: !hides_money,
                ..cx.choices
            }));
        }
    });
    let mut end = around.above;
    if portfolio.usd_krw.is_some() {
        let choices = [
            Choice::new(false, "원화").named("원화로 보기"),
            Choice::new(true, "달러").named("달러로 보기"),
        ];
        words(
            ui,
            "currency",
            (end, Align::Max),
            &mut state.in_dollars,
            &choices,
        );
        end.max.x -= 104.0;
    }
    if *cx.store.link(Source::Toss) == Link::Missing {
        let layout = Layout::right_to_left(Align::Center);
        inside(ui, "connect", end, layout, |ui| {
            if more(ui, "내 토스증권 연결", "내 토스증권 연결").clicked() {
                cx.act(Act::Go(Page::Settings));
            }
        });
    }
    let mut below = around.below;
    if state.past.is_some() {
        let choices = [(1, "1개월"), (3, "3개월"), (6, "6개월")]
            .map(|(months, name)| Choice::new(months, name));
        words(
            ui,
            "months",
            (below, Align::Max),
            &mut state.months,
            &choices,
        );
        below.max.x -= 190.0;
    }
    changes(ui, portfolio, turn, below);
}

/// What to do as long as nothing is known about the money of the user.
fn no_account(ui: &mut Ui, cx: &mut Cx, grid: &Grid) {
    let (title, text, action) = match cx.store.link(Source::Toss) {
        Link::Missing => (
            "내 토스증권을 연결해 주세요",
            "연결하면 내 자산과 실시간 시세가 이 화면에 모입니다. 뉴스와 미국 공시는 지금도 볼 수 있습니다.",
            "토스증권 연결",
        ),
        Link::Failed(why) => (
            "토스증권에 연결하지 못했습니다",
            why.as_str(),
            "연결 설정 보기",
        ),
        Link::Connecting | Link::Connected => {
            let waiting = page::waiting(ui, grid, "총 자산", "계좌 정보를 받고 있습니다.", 0.0);
            let y = waiting.below.center().y;
            skeleton(ui, pos2(waiting.below.left(), y), 180.0, 16.0);
            skeleton(ui, pos2(waiting.below.left() + 208.0, y), 220.0, 16.0);
            return;
        }
    };
    if page::invitation(ui, grid, "총 자산", [title, text], action) {
        cx.act(Act::Go(Page::Settings));
    }
}

/// How the value changes, as long as there is room.
fn changes(ui: &mut Ui, portfolio: &Portfolio, turn: Turn, rect: Rect) {
    const SPACE: f32 = 28.0;
    /// While one makes room for the other.
    const LEAST: f32 = 8.0;
    let all = [
        ("오늘", portfolio.day_profit),
        ("총 수익", portfolio.profit),
    ];
    let all = all.map(|(name, change)| (name, change, trend_of(portfolio, change)));
    let write = |currency: Currency, show: fn(Currency, Decimal) -> String| {
        all.map(|(name, change, trend)| {
            // The arrow says which way it goes.
            let size = match trend {
                Trend::Flat => change,
                _ => Money {
                    krw: change.krw.abs(),
                    usd: change.usd.abs(),
                },
            };
            let size = match convert(portfolio, change, currency) {
                Some(value) => show(currency, value.abs()),
                None => worth(portfolio, size, currency, show),
            };
            let rate = rate(portfolio, change, portfolio.value);
            let rate = rate.map(|rate| format::percent_fine(rate.abs()));
            // The rate is enough as long as the sum is hidden.
            let size = (!own::is_hidden() || rate.is_none()).then_some(size);
            let parts: Vec<String> = size.into_iter().chain(rate).collect();
            let text = parts.join(" · ");
            let width = named_width(ui, name, &text, Some(trend));
            (text, width)
        })
    };
    let texts = BOTH.map(|currency| {
        let texts = write(currency, own::sum);
        if texts[0].1 + SPACE + texts[1].1 > rect.width() {
            return write(currency, own::short_sum);
        }
        texts
    });
    let mut left = 0.0;
    for (i, (name, _, trend)) in all.into_iter().enumerate() {
        let shown = turn.faces(texts.each_ref().map(|texts| &texts[i]));
        let end = left + shown.front().1;
        if end > rect.width() {
            break;
        }
        // The second one goes to wherever the first one ends now, which may not run into it.
        let id = ui.id().with(("change", name));
        let way = motion::follow(ui.ctx(), id, left, Spring::WHEEL);
        let way = way.max(left - SPACE + LEAST);
        let start = rect.min + vec2(way, 0.0);
        let value = turn.faces(shown.both.map(|(text, _)| text.clone()));
        named_value(ui, start, name, &value, Some(trend));
        left = end + SPACE;
    }
}

// --- The curve ---------------------------------------------------------------

/// What the stocks and the cash of now were worth before, and what that was made from.
struct Past {
    key: Key,
    /// In both currencies. Nothing if somebody doesn't know enough about the past.
    values: [Vec<(NaiveDate, f64)>; 2],
    /// Whether the exchange rates of those days are known.
    has_rates: bool,
}

#[derive(Clone, PartialEq)]
struct Key {
    value: Money,
    cash: Option<Money>,
    rate: Option<Decimal>,
    /// The numbers of candles and of exchange rates.
    known: Vec<usize>,
}

/// Finds out how the value of what is there now has changed. Returns whether that is known for
/// every single stock.
fn past(store: &Store, state: &mut State, portfolio: &Portfolio) -> bool {
    let candles = portfolio.holdings.iter().map(|h| {
        let key = (h.symbol.clone(), Interval::Day);
        store
            .candles
            .get(&key)
            .map_or(0, |(candles, _)| candles.len())
    });
    let rates = store.indicators.iter().find(|i| i.id == "USDKRW");
    let rates = rates.map_or(&[][..], |i| &i.history);
    let key = Key {
        value: portfolio.value,
        cash: portfolio.cash,
        rate: portfolio.usd_krw,
        known: candles.chain([rates.len()]).collect(),
    };
    if state.past.as_ref().is_none_or(|past| past.key != key) {
        let values = values(store, portfolio, rates);
        let first = values.iter().flatten().next().map(|(day, _)| *day);
        state.past = Some(Past {
            has_rates: covers(rates, first),
            values,
            key,
        });
    }
    let has = state
        .past
        .as_ref()
        .is_some_and(|past| past.values[usize::from(state.in_dollars)].len() > 2);
    if !has {
        state.past = None;
    }
    has
}

/// Whether there is a rate for that day, or nearly.
fn covers(rates: &[(NaiveDate, f32)], day: Option<NaiveDate>) -> bool {
    const WEEK: i64 = 7;
    let first = rates.first().map(|(day, _)| *day);
    first
        .zip(day)
        .is_some_and(|(first, day)| (first - day).num_days() <= WEEK)
}

/// The value of today's stocks and cash by day, in both currencies. Empty if one of the stocks
/// has no candles, or where it takes a rate that nobody knows.
fn values(
    store: &Store,
    portfolio: &Portfolio,
    rates: &[(NaiveDate, f32)],
) -> [Vec<(NaiveDate, f64)>; 2] {
    let mut stocks = Vec::new();
    for holding in &portfolio.holdings {
        let key = (holding.symbol.clone(), Interval::Day);
        let candles = store
            .candles
            .get(&key)
            .map_or(&[][..], |(candles, _)| candles);
        let closes: Vec<(NaiveDate, f64)> = candles
            .iter()
            .map(|c| (c.at.date_naive(), format::float(c.close)))
            .collect();
        if closes.len() < 2 {
            return Default::default();
        }
        stocks.push((holding, closes));
    }
    // From the day on from which all of them are known.
    let starts = stocks.iter().map(|(_, closes)| closes[0].0);
    let Some(start) = starts.max() else {
        return Default::default();
    };
    let days: BTreeSet<NaiveDate> = stocks
        .iter()
        .flat_map(|(_, closes)| closes.iter().map(|(day, _)| *day))
        .filter(|day| *day >= start)
        .collect();
    let now = portfolio.usd_krw.map(format::float);
    let has_rates = covers(rates, Some(start));
    let rate = |day: NaiveDate| {
        let before = rates.partition_point(|(other, _)| *other <= day).max(1) - 1;
        let known = rates.get(before).map(|(_, rate)| f64::from(*rate));
        known.filter(|_| has_rates).or(now).unwrap_or(1.0)
    };
    let cash = portfolio.cash.unwrap_or_default();
    let cash = [cash.krw, cash.usd].map(format::float);
    let mut next = vec![0; stocks.len()];
    let mut all = [Vec::new(), Vec::new()];
    for day in days {
        let [mut won, mut dollars] = cash;
        for ((holding, closes), next) in stocks.iter().zip(&mut next) {
            // One market may rest while the other one trades.
            while *next + 1 < closes.len() && closes[*next + 1].0 <= day {
                *next += 1;
            }
            let value = format::float(holding.quantity) * closes[*next].1;
            match holding.currency {
                Currency::Krw => won += value,
                Currency::Usd => dollars += value,
            }
        }
        let rate = rate(day);
        let both = [won + dollars * rate, dollars + won / rate];
        for (all, value) in all.iter_mut().zip(both) {
            all.push((day, value));
        }
    }
    let whole = sum(portfolio.value, portfolio.cash.unwrap_or_default());
    for (all, currency) in all.iter_mut().zip(BOTH) {
        match (all.last_mut(), convert(portfolio, whole, currency)) {
            // It ends with the sum above it, whatever the last candle says.
            (Some(last), Some(value)) => last.1 = format::float(value),
            _ => all.clear(),
        }
    }
    all
}

/// The way of the value to the big number above.
fn way(ui: &mut Ui, state: &State, turn: Turn, height: f32) {
    let Some(past) = &state.past else { return };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let currency = state.currency();
    let both = past.values.each_ref().map(Vec::as_slice);
    let shown = both[usize::from(state.in_dollars)];
    let values = match both {
        [won, dollars] if won.len() == dollars.len() => turn.faces(both),
        _ => shown.into(),
    };
    let note = if past.has_rates {
        "지금 가진 수량 기준"
    } else {
        "지금 가진 수량과 환율 기준"
    };
    let name = match past.key.cash {
        Some(_) => "총 자산이 걸어온 길, 지금 가진 수량 기준",
        // Without the cash it is about the stocks alone, like the number above.
        None => "보유 주식 평가금액이 걸어온 길, 지금 가진 수량 기준",
    };
    let value = Curve {
        name,
        values,
        count: curve::since(shown, state.months),
        write: &|value| {
            own::sum(
                currency,
                Decimal::from_f64_retain(value).unwrap_or_default(),
            )
        },
        scale: None,
        note,
    };
    curve(ui, ui.id().with("way"), rect, &value);
}

// --- Beside it ---------------------------------------------------------------

/// What can be spent. Never added up: Toss doesn't change won into dollars for an order.
fn cash(ui: &mut Ui, portfolio: &Portfolio, grid: &Grid) {
    const ROW: f32 = 40.0;
    let top = ui.cursor().top();
    page::section(ui, "주문 가능", |_| {});
    let sums = [Currency::Usd, Currency::Krw];
    for (name, currency) in ["달러", "원화"].into_iter().zip(sums) {
        let size = vec2(ui.available_width(), ROW);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let cash = portfolio.cash.map(|cash| cash.of(currency));
        let text = cash.map_or("알 수 없음".into(), |cash| own::sum(currency, cash));
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Label, true, format!("주문 가능 {name} {text}"))
        });
        let at = rect.left_center() + vec2(0.0, 2.0);
        let left = Align2::LEFT_CENTER;
        let font = theme::regular(15.0);
        let end = text::paint(ui, at, left, name, font, theme::muted());
        let room = rect.right() - end.right() - 16.0;
        let size = if cash.is_some() { 26.0 } else { 16.0 };
        let galley = text::fitted_number(ui, &text, theme::semibold, size, 12.0, room);
        let at = rect.right_center();
        text::put(
            ui.painter(),
            at,
            Align2::RIGHT_CENTER,
            galley,
            theme::text(),
        );
    }
    // As high as the lines beside it.
    let missing = top + page::hero_height(grid) - ui.cursor().top();
    ui.add_space(missing.max(0.0));
}

/// How the assets are spread. Without the cash it is about the stocks alone, like the sum next
/// to it.
fn spread(ui: &mut Ui, portfolio: &Portfolio, currency: Currency, height: f32) {
    const ROW: f32 = 36.0;
    let top = ui.cursor().top();
    page::section(ui, "구성", |_| {});
    let none = Decimal::ZERO;
    let cash = portfolio.cash.unwrap_or_default();
    let parts = [
        ("미국 주식", none, portfolio.value.usd, Some(Country::Us)),
        ("국내 주식", portfolio.value.krw, none, Some(Country::Kr)),
        ("달러", none, cash.usd, None),
        ("원화", cash.krw, none, None),
    ];
    let parts = parts.map(|(name, krw, usd, country)| (name, Money { krw, usd }, country));
    let won = parts.map(|(_, money, _)| in_krw(portfolio, money));
    let known: Option<Vec<f32>> = won
        .into_iter()
        .map(|won| Some(format::float(won?).max(0.0) as f32))
        .collect();
    let whole = known
        .as_ref()
        .map_or(0.0, |known| known.iter().sum::<f32>());
    if whole <= 0.0 {
        let text = if known.is_some() {
            "아직 자산이 없습니다."
        } else {
            "환율을 몰라서 비중을 계산하지 못합니다."
        };
        page::empty(ui, text, None);
    }
    let shares: Vec<f32> = known.into_iter().flatten().map(|v| v / whole).collect();
    if whole > 0.0 {
        ui.add_space(8.0);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        ui.add_space(10.0);
        let mut left = bar.left();
        for (share, tint) in shares.iter().zip(theme::parts()) {
            let right = left + share * bar.width();
            // A gap between two parts, and the round ends of the bar.
            let part = Rect::from_x_y_ranges(left..=(right - 2.0).max(left), bar.y_range());
            let painter = ui.painter();
            let clipped = painter.with_clip_rect(part.intersect(painter.clip_rect()));
            clipped.rect_filled(bar.with_max_x(bar.right() - 2.0), 4.0, tint);
            left = right;
        }
        for (i, share) in shares.iter().enumerate() {
            if *share < 0.0005 {
                continue;
            }
            let (name, money, country) = parts[i];
            let size = vec2(ui.available_width(), ROW);
            let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
            let text = format!("{:.0}%", share * 100.0);
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Label, true, format!("{name} {text}"))
            });
            let y = rect.center().y;
            let dot = pos2(rect.left() + 4.0, y);
            ui.painter().circle_filled(dot, 4.0, theme::parts()[i]);
            let at = pos2(rect.left() + 18.0, y);
            let font = theme::regular(15.0);
            text::paint(ui, at, Align2::LEFT_CENTER, name, font, theme::text());
            let font = theme::semibold(15.0);
            let at = rect.right_center();
            text::paint_number(ui, at, Align2::RIGHT_CENTER, &text, font, theme::text());
            menus::explain(&response, 300.0, |ui| {
                part(ui, portfolio, currency, name, money, country);
            });
        }
    }
    let missing = top + height - ui.cursor().top();
    ui.add_space(missing.max(0.0));
}

/// What a part of the assets is worth, and how the stocks in it have changed.
fn part(
    ui: &mut Ui,
    portfolio: &Portfolio,
    currency: Currency,
    name: &str,
    money: Money,
    country: Option<Country>,
) {
    text::title(ui, name);
    let value = worth(portfolio, money, currency, own::sum);
    page::fact(ui, "금액", &value, theme::text());
    let Some(country) = country else { return };
    let holdings = || portfolio.holdings.iter().filter(|h| h.country == country);
    let add = |part: fn(&Holding) -> Decimal| {
        let all = holdings().map(part);
        money_in(
            country.currency(),
            all.fold(Decimal::ZERO, Decimal::saturating_add),
        )
    };
    page::fact(
        ui,
        "종목",
        &format!("{}개", holdings().count()),
        theme::text(),
    );
    for (name, change) in [
        ("오늘", add(|h| h.day_profit)),
        ("총 수익", add(|h| h.profit)),
    ] {
        let text = worth(portfolio, change, currency, own::signed_sum);
        let color = trend_of(portfolio, change).text();
        page::fact(ui, name, &text, color);
    }
}

// --- The stocks --------------------------------------------------------------

/// What a column of the table tells. They stand in this order.
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Quantity,
    Average,
    Price,
    Today,
    Value,
    Share,
    Profit,
    Rate,
}

/// Where the columns of the table are. Numbers stand at their right ends.
struct Table {
    name: Rangef,
    /// Right ends and widths.
    cells: Vec<(Cell, f32, f32)>,
    /// Whether the market stands in front of its first stock.
    has_country: bool,
}

impl Table {
    const COUNTRY: f32 = 52.0;

    fn of(rect: Rect) -> Self {
        use Cell::*;
        const SMALL: [(Cell, f32); 6] = [
            (Price, 92.0),
            (Today, 76.0),
            (Value, 116.0),
            (Profit, 110.0),
            (Rate, 72.0),
            (Quantity, 0.0),
        ];
        const USUAL: [(Cell, f32); 6] = [
            (Quantity, 60.0),
            (Price, 106.0),
            (Today, 84.0),
            (Value, 132.0),
            (Profit, 122.0),
            (Rate, 78.0),
        ];
        const WIDE: [(Cell, f32); 8] = [
            (Quantity, 72.0),
            (Average, 106.0),
            (Price, 106.0),
            (Today, 84.0),
            (Value, 138.0),
            (Share, 66.0),
            (Profit, 132.0),
            (Rate, 78.0),
        ];
        let width = rect.width();
        let (list, has_country): (&[(Cell, f32)], bool) = match width {
            w if w < 740.0 => (&SMALL[..5], false),
            w if w < 990.0 => (&USUAL, true),
            _ => (&WIDE, true),
        };
        let mut right = rect.right();
        let mut cells = Vec::new();
        for (cell, width) in list.iter().rev() {
            cells.push((*cell, right, *width));
            right -= width;
        }
        let left = rect.left() + if has_country { Self::COUNTRY } else { 0.0 };
        Self {
            name: Rangef::new(left, right),
            cells,
            has_country,
        }
    }
}

/// What the rows of the table are about.
struct About<'a> {
    portfolio: &'a Portfolio,
    turn: Turn,
    /// Everything there is, in won.
    whole: Option<Decimal>,
}

impl About<'_> {
    /// A sum in the currency that the user wants to see, if it can be told in that.
    fn sum(
        &self,
        currency: Currency,
        value: Decimal,
        show: fn(Currency, Decimal) -> String,
    ) -> Faces<String> {
        let own = show(currency, value);
        let won = match currency {
            Currency::Usd => in_krw(self.portfolio, money_in(currency, value)),
            Currency::Krw => None,
        };
        let in_won = won.map_or(own.clone(), |won| show(Currency::Krw, won.round()));
        self.turn.faces([in_won, own])
    }

    /// The share of a holding in all there is.
    fn share(&self, holding: &Holding) -> Option<Decimal> {
        let value = in_krw(self.portfolio, money_in(holding.currency, holding.value))?;
        let whole = self.whole.filter(|whole| *whole > Decimal::ZERO)?;
        value.checked_div(whole)
    }
}

fn holdings(ui: &mut Ui, cx: &mut Cx, portfolio: &Portfolio, turn: Turn) {
    const ROW: f32 = 46.0;
    let list = |country: Country| {
        let all = portfolio.holdings.iter();
        let mut list: Vec<&Holding> = all.filter(|h| h.country == country).collect();
        list.sort_by(|a, b| b.value.cmp(&a.value).then(a.symbol.cmp(&b.symbol)));
        list
    };
    let all = [list(Country::Us), list(Country::Kr)].concat();
    let count = all.len();
    let about = if count > 6 {
        format!("{count}개")
    } else {
        String::new()
    };
    let top = ui.cursor().top();
    page::section_about(ui, "내 종목", &about, false, |_| {});
    if all.is_empty() {
        let text = "아직 가진 종목이 없습니다.";
        if page::empty(ui, text, Some("종목 찾기")) {
            cx.act(Act::Search);
        }
        return;
    }
    let head = Rect::from_min_size(
        pos2(ui.cursor().left(), top),
        vec2(ui.available_width(), 20.0),
    );
    let table = Table::of(head);
    for (cell, right, _) in &table.cells {
        let name = match cell {
            Cell::Quantity | Cell::Profit => continue,
            Cell::Average => "평균 단가",
            Cell::Price => "현재가",
            Cell::Today => "오늘",
            Cell::Value => "평가금액",
            Cell::Share => "비중",
            Cell::Rate => "수익",
        };
        let at = pos2(*right, head.center().y);
        let font = theme::regular(13.5);
        text::paint(ui, at, Align2::RIGHT_CENTER, name, font, theme::muted());
    }
    let whole = sum(portfolio.value, portfolio.cash.unwrap_or_default());
    let about = About {
        portfolio,
        turn,
        whole: in_krw(portfolio, whole),
    };
    page::rows(ui, count, ROW, |ui, i| {
        let holding = all[i];
        let is_first = i == 0 || all[i - 1].country != holding.country;
        let name = format!("{} 상세 보기", holding.name);
        let response = page::row(ui, &holding.symbol, ROW, &name, |ui, rect, _| {
            holding_row(ui, rect, holding, &about, is_first);
        });
        if response.clicked() {
            cx.act(Act::Open(holding.symbol.clone()));
        }
        menus::explain(&response, 300.0, |ui| more_of(ui, holding, &about));
    });
}

fn holding_row(ui: &Ui, rect: Rect, h: &Holding, about: &About, is_first: bool) {
    const SIZE: f32 = 15.0;
    let table = Table::of(rect);
    let y = rect.center().y;
    let left = Align2::LEFT_CENTER;
    if table.has_country && is_first {
        let name = country_name(h.country);
        let font = theme::regular(13.5);
        text::paint(ui, rect.left_center(), left, name, font, theme::muted());
    }
    let quantity = own::shares(h.quantity);
    let at = pos2(table.name.min, y);
    let number = text::number(ui, &quantity, theme::regular(13.5));
    let mut cells = table.cells.iter();
    let own = cells.find(|(cell, ..)| *cell == Cell::Quantity);
    // A long name may use what a short quantity leaves of its column.
    let room = match own {
        Some((_, right, _)) => right - number.size().x - 16.0 - table.name.min,
        None => table.name.span() - 12.0 - number.size().x - 8.0,
    };
    let count = own.is_none().then_some(number);
    let font = theme::semibold(SIZE);
    let (name, _) = text::paint_elided(ui, at, room, &h.name, font, theme::text());
    if let Some(count) = count {
        let at = pos2(name.right() + 8.0, y);
        text::put(ui.painter(), at, left, count, theme::muted());
    }
    let day = Trend::of(h.day_rate.round_dp(4));
    let profit = Trend::of(h.profit_rate.round_dp(4));
    for (cell, right, width) in table.cells {
        let at = pos2(right, y);
        let (text, color, is_strong): (Faces<String>, _, _) = match cell {
            Cell::Today => {
                let text = format::percent_fine(h.day_rate.abs());
                let size = [SIZE, 10.0];
                let anchor = Align2::RIGHT_CENTER;
                paint_fitted_change(ui, at, anchor, &text, day, size, width - 8.0);
                continue;
            }
            Cell::Quantity => (quantity.clone().into(), theme::muted(), false),
            Cell::Average => {
                let text = own::price(h.currency, h.average_price);
                (text.into(), theme::muted(), false)
            }
            Cell::Price => {
                let text = format::money(h.currency, h.price);
                (text.into(), theme::text(), false)
            }
            Cell::Value => {
                let text = about.sum(h.currency, h.value, own::sum);
                (text, theme::text(), true)
            }
            Cell::Share => {
                let share = about.share(h);
                let text = share.map_or(format::UNKNOWN.into(), format::percent);
                (text.into(), theme::muted(), false)
            }
            Cell::Profit => {
                let text = about.sum(h.currency, h.profit, own::signed_sum);
                (text, profit.text(), false)
            }
            Cell::Rate => {
                let text = format::signed_percent(h.profit_rate);
                (text.into(), profit.text(), false)
            }
        };
        let font = if is_strong {
            theme::semibold
        } else {
            theme::regular
        };
        text.paint(ui.painter(), color, |text| {
            let galley = text::fitted_number(ui, text, font, SIZE, 10.0, width - 8.0);
            text::placed(at, Align2::RIGHT_CENTER, galley)
        });
    }
}

fn country_name(country: Country) -> &'static str {
    match country {
        Country::Us => "미국",
        Country::Kr => "국내",
    }
}

/// What the table has no room for.
fn more_of(ui: &mut Ui, h: &Holding, about: &About) {
    text::title(ui, &h.name);
    page::fact(ui, "수량", &own::shares(h.quantity), theme::text());
    let average = own::price(h.currency, h.average_price);
    page::fact(ui, "평균 단가", &average, theme::text());
    page::fact(
        ui,
        "현재가",
        &format::money(h.currency, h.price),
        theme::text(),
    );
    let value = own::sum(h.currency, h.value);
    page::fact(ui, "평가금액", &value, theme::text());
    if let Some(share) = about.share(h) {
        let name = if about.portfolio.cash.is_some() {
            "전체 자산 중 비중"
        } else {
            "보유 주식 중 비중"
        };
        page::fact(ui, name, &format::percent(share), theme::text());
    }
    let day = format!(
        "{} ({})",
        own::signed_sum(h.currency, h.day_profit),
        format::signed_percent(h.day_rate)
    );
    let trend = Trend::of(h.day_rate.round_dp(4));
    page::fact(ui, "오늘 손익", &day, trend.text());
}

// --- The watch list ----------------------------------------------------------

/// The closes of the last days for a small line.
pub(super) fn closes(store: &Store, symbol: &Symbol, count: usize) -> Vec<f32> {
    let key = (symbol.clone(), Interval::Day);
    let candles = store.candles.get(&key).map_or(&[][..], |(c, _)| c);
    let start = candles.len().saturating_sub(count);
    candles[start..]
        .iter()
        .map(|c| format::float(c.close) as f32)
        .collect()
}

fn watched(ui: &mut Ui, cx: &mut Cx) {
    const ROW: f32 = 68.0;
    let store = cx.store;
    let quotes = store.watched.iter().filter_map(|s| store.quotes.get(s));
    // The account says so as well, unless there is none.
    let is_sample = store.portfolio().is_none_or(|p| p.origin != Origin::Sample)
        && quotes.into_iter().any(|q| q.origin == Origin::Sample);
    page::section_about(ui, "관심 종목", "", is_sample, |ui| {
        ui.add_space(-8.0);
        if icon_button(ui, Icon::Plus, "관심 종목 찾기", true).clicked() {
            cx.act(Act::Search);
        }
    });
    if store.watched.is_empty() {
        let text = "관심 있는 종목의 별을 누르면 여기에 모입니다.";
        if page::empty(ui, text, Some("종목 찾기")) {
            cx.act(Act::Search);
        }
        return;
    }
    let mut list: Vec<&Symbol> = store.watched.iter().collect();
    list.sort_by_key(|s| s.country() == Country::Kr);
    // The first name stands as high as that of the first holding beside it.
    ui.add_space(-4.0);
    page::rows(ui, list.len(), ROW, |ui, i| {
        let symbol = list[i];
        let name = format!("{} 관심 종목", store.name(symbol));
        let response = page::row(ui, symbol, ROW, &name, |ui, rect, _| {
            stock_row(ui, store, rect, symbol);
        });
        if response.clicked() {
            cx.act(Act::Open(symbol.clone()));
        }
    });
}

/// A stock with its way of the last months and its price.
pub(super) fn stock_row(ui: &Ui, store: &Store, rect: Rect, symbol: &Symbol) {
    const NUMBERS: f32 = 122.0;
    const LINE: f32 = 92.0;
    let (first, second) = (rect.center().y - 9.5, rect.center().y + 10.0);
    let small = || theme::regular(13.5);
    let has_line = rect.width() > 2.6 * NUMBERS;
    let line = Rect::from_center_size(
        pos2(rect.right() - NUMBERS - LINE / 2.0, rect.center().y),
        vec2(LINE, 30.0),
    );
    let end = if has_line {
        line.left()
    } else {
        rect.right() - NUMBERS
    };
    let width = end - 14.0 - rect.left();
    let at = pos2(rect.left(), first);
    let font = theme::semibold(15.0);
    text::paint_elided(ui, at, width, store.name(symbol), font, theme::text());
    let at = pos2(rect.left(), second);
    text::paint_elided(ui, at, width, symbol.as_str(), small(), theme::muted());
    if has_line {
        spark::prices(ui.painter(), line, &closes(store, symbol, 60));
    }
    let right = Align2::RIGHT_CENTER;
    let Some(quote) = store.quotes.get(symbol) else {
        let at = rect.right_center();
        text::paint(ui, at, right, "시세 없음", small(), theme::muted());
        return;
    };
    let rate = quote.change_rate();
    let trend = rate.map_or(Trend::Flat, |rate| Trend::of(rate.round_dp(4)));
    let price = format::money(symbol.country().currency(), quote.price);
    let galley = text::fitted_number(ui, &price, theme::semibold, 15.0, 10.0, NUMBERS - 12.0);
    let at = pos2(rect.right(), first);
    text::put(ui.painter(), at, right, galley, theme::text());
    let text = rate.map_or(format::UNKNOWN.into(), |rate| {
        format::percent_fine(rate.abs())
    });
    let at = pos2(rect.right(), second);
    paint_fitted_change(ui, at, right, &text, trend, [13.5, 10.0], NUMBERS - 12.0);
}

#[cfg(test)]
mod tests {
    use vs_core::Service;
    use vs_core::sample::SampleService;

    use super::*;

    #[test]
    fn the_past_is_told_only_if_it_is_known_for_every_stock() {
        let mut store = Store::default();
        for event in SampleService::new().poll() {
            store.apply(event);
        }
        let portfolio = store.portfolio().unwrap().clone();
        let rates = store.indicators.iter().find(|i| i.id == "USDKRW");
        let rates = rates.unwrap().history.clone();
        let both = values(&store, &portfolio, &rates);
        let now = total(&portfolio).unwrap();
        for (all, currency) in both.iter().zip(BOTH) {
            assert!(all.len() > 120 && all.is_sorted_by_key(|(day, _)| *day));
            let now = convert(&portfolio, now, currency).unwrap();
            assert_eq!(all.last().unwrap().1, format::float(now));
        }
        let days = both.map(|all| all.into_iter().map(|(day, _)| day).collect::<Vec<_>>());
        assert_eq!(days[0], days[1]);
        // There are won and dollars, so without a rate nobody knows a sum.
        let mut lost = portfolio.clone();
        lost.usd_krw = None;
        assert!(values(&store, &lost, &rates).iter().all(Vec::is_empty));
        // Dollars alone are known in dollars.
        lost.holdings.retain(|h| h.currency == Currency::Usd);
        lost.value.krw = Decimal::ZERO;
        lost.cash = None;
        let [won, dollars] = values(&store, &lost, &rates);
        assert!(won.is_empty() && dollars.len() > 120);
        let symbol = portfolio.holdings[0].symbol.clone();
        store.candles.remove(&(symbol, Interval::Day));
        assert!(values(&store, &portfolio, &rates).iter().all(Vec::is_empty));
    }
}
