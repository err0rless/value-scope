//! Orders and the rules that trade by themselves, next to the panel that makes orders.

use std::hash::Hash;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, Id, Layout, Rect, Sense, Ui, WidgetInfo, WidgetType,
    pos2, vec2,
};
use vs_core::{
    Command, Country, Currency, Decimal, Elsewhere, Holding, Order, OrderSize, OrderState, Origin,
    Phrase, Rule, RuleState, Side, Store, Symbol, TradeMode, Trigger, is_english, phrase, tr, trf,
};

use super::{Act, Cx, Dialog, Page, is_cut_off, order, rules};
use crate::format::{self, own};
use crate::theme;
use crate::ui::chrome;
use crate::ui::glass;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, Grid, Hero, SECTION};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Trend, icon_button, more, named_value, paint_fitted_change, put_tag, tag_width,
    whole_on_hover, words,
};
use crate::ui::{inside, within};

#[derive(Default)]
pub(super) struct State {
    /// The lists are about the other kind of money for once.
    is_other: bool,
    /// The rule whose history is open.
    opened: Option<String>,
    shows_all: bool,
    /// The stocks to order are the watched ones, not those that the user owns.
    lists_watched: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    order: &mut order::State,
    symbol: Option<&Symbol>,
    window: Rect,
) {
    page::scroll(ui, "trade", window, 0..2, |ui, grid| {
        cash(ui, cx, grid, symbol);
        let is_told = others(ui, cx, state);
        other_accounts(ui, cx, !is_told);
        ui.add_space(SECTION);
        let mode = shown_mode(cx.store, state);
        page::columns(ui, grid, [1, 1], |[left, right]| {
            open_orders(left, cx, mode);
            left.add_space(SECTION);
            if mode == cx.store.mode {
                automatic(left, cx, state, symbol, mode);
                left.add_space(SECTION);
                // Next to the panel that it goes to.
                stocks(right, cx, state, order, symbol);
            } else {
                // The panel only trades with the money of the present mode.
                automatic(right, cx, state, symbol, mode);
            }
            past_orders(left, cx, state, mode);
        });
    });
    glass::capture(ui.painter());
    order::panel(ui, cx, order, symbol, window);
}

fn shown_mode(store: &Store, state: &State) -> TradeMode {
    match (store.mode, state.is_other) {
        (TradeMode::Paper, false) | (TradeMode::Live, true) => TradeMode::Paper,
        _ => TradeMode::Live,
    }
}

/// What the orders of this mode work with: large the money that the chosen stock costs, and
/// the other one below it. They are never added up.
fn cash(ui: &mut Ui, cx: &Cx, grid: &Grid, symbol: Option<&Symbol>) {
    const LABEL: Phrase = phrase("주문 가능", "Buying power");
    let store = cx.store;
    let about = match store.mode {
        TradeMode::Paper => tr!("모의 계좌", "paper account"),
        TradeMode::Live => tr!("실제 계좌", "live account"),
    };
    let Some(portfolio) = store.portfolio_of(store.mode) else {
        if is_cut_off(store) {
            let hero = Hero {
                label: &LABEL,
                about,
                is_sample: false,
                number: format::UNKNOWN.to_owned().into(),
                taken: 0.0,
            };
            let around = page::hero(ui, grid, &hero);
            let (at, room) = (around.below.left_center(), around.below.width());
            let text = tr!(
                "토스증권에 연결하지 못했습니다.",
                "Couldn't connect to Toss Securities."
            );
            text::paint_elided(ui, at, room, text, theme::regular(16.0), theme::muted());
        } else {
            page::waiting(ui, grid, &LABEL, about, 0.0);
        }
        return;
    };
    let currency = symbol.map_or(Currency::Usd, |s| s.country().currency());
    let (other, name) = match currency {
        Currency::Usd => (Currency::Krw, tr!("원화", "Won")),
        Currency::Krw => (Currency::Usd, tr!("달러", "Dollars")),
    };
    let sum = |currency| match portfolio.cash {
        Some(cash) => own::sum(currency, cash.of(currency)),
        None => tr!("알 수 없음", "Unknown").into(),
    };
    let hero = Hero {
        label: &LABEL,
        about,
        is_sample: portfolio.origin == Origin::Sample,
        number: sum(currency).into(),
        taken: 0.0,
    };
    let around = page::hero(ui, grid, &hero);
    if portfolio.cash.is_some() {
        named_value(ui, around.below.min, name, &sum(other).into(), None);
    }
}

/// Orders and rules of the other kind of money go on while this one is used. Returns whether
/// there are any.
fn others(ui: &mut Ui, cx: &Cx, state: &mut State) -> bool {
    let store = cx.store;
    let other = match store.mode {
        TradeMode::Paper => TradeMode::Live,
        TradeMode::Live => TradeMode::Paper,
    };
    let is_open = |o: &&Order| o.mode == other && o.state.is_open();
    // One that the broker still has may order, whatever the app wants.
    let is_on = |r: &&Rule| r.mode == other && (r.state == RuleState::Watching || r.is_registered);
    let orders = store.orders.iter().filter(is_open).count();
    let rules = store.rules.iter().filter(is_on).count();
    if orders + rules == 0 {
        state.is_other = false;
        return false;
    }
    let is_live = other == TradeMode::Live;
    let name = chrome::mode_name(is_live);
    let [said, kept] = [counted(orders, "open order"), counted(rules, "rule")];
    let text = match (orders, rules) {
        (0, rules) if is_live => trf!(
            "실거래 규칙 {rules}개가 토스증권에 등록돼 있습니다.",
            "Live mode has {kept} registered at Toss Securities."
        ),
        (0, rules) => trf!(
            "모의투자 규칙 {rules}개가 계속 실행 중입니다.",
            "Paper mode has {kept} still running."
        ),
        (orders, 0) => trf!(
            "{name} 미체결 주문이 {orders}건 있습니다.",
            "{name} mode has {said}."
        ),
        (orders, rules) => {
            let what = match is_live {
                true => "등록된",
                false => "실행 중인",
            };
            trf!(
                "{name} 미체결 주문 {orders}건과 {what} 규칙 {rules}개가 있습니다.",
                "{name} mode has {said} and {kept}."
            )
        }
    };
    let action = if state.is_other {
        (
            tr!("돌아가기", "Back"),
            tr!(
                "지금 거래 방식의 주문과 규칙 보기",
                "Show orders and rules of the current mode"
            ),
        )
    } else {
        (
            tr!("보기", "Show"),
            tr!(
                "다른 거래 방식의 주문과 규칙 보기",
                "Show orders and rules of the other mode"
            ),
        )
    };
    if aside(ui, "other mode", (is_live, true), &text, Some(action)) {
        state.is_other = !state.is_other;
    }
    true
}

/// They go on in the accounts that aren't on screen as well, and nothing below shows them.
fn other_accounts(ui: &mut Ui, cx: &mut Cx, is_first: bool) {
    let store = cx.store;
    for (i, left) in store.elsewhere.iter().enumerate() {
        // One that these keys don't know can't be chosen.
        let action = left.account.as_ref();
        let action = action.map(|_| {
            (
                tr!("계좌 바꾸기", "Switch account"),
                tr!("설정에서 계좌 바꾸기", "Switch account in Settings"),
            )
        });
        let (salt, kind) = (("other account", i), (true, is_first && i == 0));
        if aside(ui, salt, kind, &elsewhere(left), action) {
            cx.act(Act::Go(Page::Settings));
        }
    }
}

/// `1 rule`, `2 rules`, for English texts only.
fn counted(count: usize, what: &str) -> String {
    format!("{count} {what}{}", format::plural(count))
}

/// What goes on in an account that isn't on screen.
pub(super) fn elsewhere(left: &Elsewhere) -> String {
    let orders = counted(left.orders, "open order");
    let rules = counted(left.rules, "rule");
    let said = match (left.orders, left.rules) {
        (0, _) => rules,
        (_, 0) => orders,
        _ => format!("{orders} and {rules}"),
    };
    let what = match (left.orders, left.rules) {
        (0, rules) => trf!("규칙 {rules}개가", "{said}"),
        (orders, 0) => trf!("미체결 주문 {orders}건이", "{said}"),
        (orders, rules) => trf!("미체결 주문 {orders}건과 규칙 {rules}개가", "{said}"),
    };
    match &left.account {
        Some(account) => trf!(
            "화면에 없는 계좌 {account}에 실거래 {what} 있습니다.",
            "Account {account}, which isn't on screen, has live {what}."
        ),
        None => trf!(
            "지금 키로 볼 수 없는 계좌에 실거래 {what} 있습니다. 토스증권 앱에서만 취소할 수 있습니다.",
            "An account that this key can't see has live {what}. They can only be \
                 canceled in the Toss Securities app."
        ),
    }
}

/// A line about what the lists below leave out, and what can be done about it. Returns whether
/// the user wants that.
fn aside(
    ui: &mut Ui,
    salt: impl Hash,
    (is_live, is_first): (bool, bool),
    text: &str,
    action: Option<(&str, &str)>,
) -> bool {
    ui.add_space(if is_first { 20.0 } else { 2.0 });
    let size = vec2(ui.available_width(), 32.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    let y = rect.center().y;
    chrome::paint_sign(ui.painter(), pos2(rect.left() + 10.0, y), 20.0, is_live);
    let at = pos2(rect.left() + 30.0, y);
    // Without something to press the text has the whole line.
    let room = rect.width() - if action.is_some() { 130.0 } else { 30.0 };
    let font = theme::semibold(15.0);
    let (end, is_cut) = text::paint_elided(ui, at, room, text, font, theme::text());
    whole_on_hover(response, is_cut, text);
    let Some((action, name)) = action else {
        return false;
    };
    let place = rect.with_min_x(end.right() + 16.0);
    let layout = Layout::left_to_right(Align::Center);
    inside(ui, salt, place, layout, |ui| {
        more(ui, action, name).clicked()
    })
}

// --- Orders -------------------------------------------------------------------

/// Whether what belongs to that kind of money is made up.
fn is_sample(store: &Store, mode: TradeMode) -> bool {
    let portfolio = store.portfolio_of(mode);
    mode == TradeMode::Paper && portfolio.is_some_and(|p| p.origin == Origin::Sample)
}

/// The name of a list, with how many there are and of which kind of money. Only the account of
/// the present one is at the top of the page, with its mark.
fn heading(
    ui: &mut Ui,
    store: &Store,
    name: &str,
    count: String,
    mode: TradeMode,
    add: impl FnOnce(&mut Ui),
) {
    let is_present = mode == store.mode;
    let is_live = mode == TradeMode::Live;
    let count = if is_live || !is_present {
        format!("{} {count}", chrome::mode_name(is_live))
    } else {
        count
    };
    let is_sample = !is_present && is_sample(store, mode);
    page::section_about(ui, name, &count, is_sample, add);
}

fn open_orders(ui: &mut Ui, cx: &mut Cx, mode: TradeMode) {
    let store = cx.store;
    let of_mode = store.orders.iter().filter(|o| o.mode == mode);
    let open: Vec<&Order> = of_mode.filter(|o| o.state.is_open()).collect();
    let count = trf!("{}건", "{}", open.len());
    heading(
        ui,
        store,
        tr!("미체결 주문", "Open orders"),
        count,
        mode,
        |_| {},
    );
    if open.is_empty() {
        page::empty(
            ui,
            tr!(
                "체결을 기다리는 주문이 없습니다.",
                "No orders are waiting to be filled."
            ),
            None,
        );
    }
    for order in open {
        order_row(ui, cx, order);
    }
}

fn past_orders(ui: &mut Ui, cx: &mut Cx, state: &mut State, mode: TradeMode) {
    const FEW: usize = 12;
    let store = cx.store;
    let of_mode = store.orders.iter().filter(|o| o.mode == mode);
    let past: Vec<&Order> = of_mode.filter(|o| !o.state.is_open()).collect();
    let count = trf!("{}건", "{}", past.len());
    heading(
        ui,
        store,
        tr!("지난 주문", "Past orders"),
        count,
        mode,
        |_| {},
    );
    if past.is_empty() {
        page::empty(
            ui,
            tr!("지난 주문이 없습니다.", "There are no past orders."),
            None,
        );
        return;
    }
    let shown = if state.shows_all {
        past.len()
    } else {
        past.len().min(FEW)
    };
    for order in &past[..shown] {
        order_row(ui, cx, order);
    }
    if shown < past.len() {
        let text = trf!("{}건 더 보기", "See {} more", past.len() - shown);
        ui.add_space(4.0);
        if more(ui, &text, &text).clicked() {
            state.shows_all = true;
        }
    }
}

/// Brings a stock into the panel with one click, and with a side as well.
fn stocks(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    order: &mut order::State,
    chosen: Option<&Symbol>,
) {
    let (store, mode) = (cx.store, cx.store.mode);
    let held = store.portfolio_of(mode).map_or(&[][..], |p| &p.holdings);
    let lists_watched = state.lists_watched;
    let mut list: Vec<&Symbol> = if lists_watched {
        store.watched.iter().collect()
    } else {
        held.iter().map(|h| &h.symbol).collect()
    };
    list.sort_by_key(|s| s.country() == Country::Kr);
    page::section(ui, tr!("주문할 종목", "Stocks to order"), |ui| {
        let names = [
            trf!("보유 {}", "Holdings {}", held.len()),
            trf!("관심 {}", "Watchlist {}", store.watched.len()),
        ];
        let choices = [
            Choice::new(false, &names[0])
                .named(tr!("보유 종목에서 고르기", "Choose from holdings")),
            Choice::new(true, &names[1])
                .named(tr!("관심 종목에서 고르기", "Choose from watchlist")),
        ];
        let place = (ui.max_rect(), Align::Max);
        words(ui, "stocks", place, &mut state.lists_watched, &choices);
    });
    let lists = [lists_watched, state.lists_watched].map(usize::from);
    motion::swap(ui, ui.id().with("stocks"), lists, |ui| {
        if list.is_empty() {
            let text = if lists_watched {
                tr!(
                    "관심 종목이 없습니다. 종목의 별을 누르면 여기에 나옵니다.",
                    "The watchlist is empty. Press the star of a stock to add it."
                )
            } else {
                tr!("보유한 종목이 없습니다.", "You don't hold any stocks.")
            };
            page::empty(ui, text, None);
            return;
        }
        page::rows(ui, list.len(), ROW, |ui, i| {
            let symbol = list[i];
            let is_chosen = chosen == Some(symbol);
            let held = held.iter().find(|h| h.symbol == *symbol);
            if let Some(side) = stock_row(ui, store, symbol, held, is_chosen) {
                if let Some(side) = side {
                    order.turn_to(side);
                }
                cx.act(Act::Choose(symbol.clone()));
            }
        });
    });
}

/// Returns whether the stock was clicked, and the side if it was one of the buttons. They show
/// up on the row that the user is at.
fn stock_row(
    ui: &mut Ui,
    store: &Store,
    symbol: &Symbol,
    held: Option<&Holding>,
    is_chosen: bool,
) -> Option<Option<Side>> {
    const BUTTON: f32 = 48.0;
    const BUTTONS: f32 = 2.0 * BUTTON + 4.0;
    let name = store.name(symbol);
    let label = trf!("{name} 주문하기", "Order {name}");
    let mut side = None;
    let response = page::choice_row(ui, symbol, ROW, &label, is_chosen, |ui, rect, _| {
        let (first, second) = (rect.center().y - 10.0, rect.center().y + 10.0);
        let end = rect.right();
        let currency = symbol.country().currency();
        let quote = store.quotes.get(symbol);
        let price = quote.map_or(format::UNKNOWN.into(), |q| format::money(currency, q.price));
        let room = rect.width() * 0.3;
        let galley = text::fitted_number(ui, &price, theme::semibold, 15.0, 10.0, room);
        let right = Align2::RIGHT_CENTER;
        let place = text::put(ui.painter(), pos2(end, first), right, galley, theme::text());
        if let Some(rate) = quote.and_then(|q| q.change_rate()) {
            let text = format::percent_fine(rate.abs());
            let (at, trend) = (pos2(end, second), Trend::of(rate.round_dp(4)));
            paint_fitted_change(ui, at, right, &text, trend, [13.5, 10.0], room);
        }
        let buttons = place.left().min(end - 76.0) - 14.0;
        let id = Id::new(("order sides", symbol));
        let shown = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
        let shown = motion::on(ui.ctx(), id.with("shown"), shown, Spring::QUICK);
        let free = if shown > 0.01 { BUTTONS + 12.0 } else { 0.0 };
        let room = buttons - free - rect.left();
        let font = theme::semibold(15.0);
        text::paint_elided(
            ui,
            pos2(rect.left(), first),
            room,
            name,
            font,
            theme::text(),
        );
        let about = match held {
            Some(held) => format!("{symbol} · {}", own::shares(held.quantity)),
            None => symbol.to_string(),
        };
        let at = pos2(rect.left(), second);
        text::paint_elided(ui, at, room, &about, theme::regular(13.5), theme::muted());
        let middle = pos2(buttons, rect.center().y);
        let has_focus = page::at_end(ui, id, middle, BUTTONS, |ui| {
            ui.multiply_opacity(shown.clamp(0.0, 1.0));
            let mut has_focus = false;
            for (way, can) in [(Side::Sell, held.is_some()), (Side::Buy, true)] {
                let word = format::side(way);
                let label = trf!("{name} {word} 준비", "Prepare: {word} {name}");
                let button = Button::new(word).named(&label).small().enabled(can);
                let response = button.width(BUTTON).show(ui);
                if response.clicked() {
                    side = Some(way);
                }
                has_focus |= response.has_focus();
            }
            has_focus
        });
        let is_here = ui.rect_contains_pointer(rect.expand2(vec2(12.0, 0.0)));
        ui.data_mut(|d| d.insert_temp(id, is_chosen || is_here || has_focus));
    });
    if response.has_focus() {
        let id = Id::new(("order sides", symbol));
        ui.data_mut(|d| d.insert_temp(id, true));
    }
    if side.is_some() {
        return Some(side);
    }
    response.clicked().then_some(None)
}

/// A stock or an order, in two lines.
const ROW: f32 = 54.0;

/// What has become of an order, and whether somebody has to look after it.
fn order_state(order: &Order) -> (&'static str, bool) {
    match order.state {
        OrderState::Pending => (tr!("대기 중", "Waiting"), false),
        OrderState::Partial => (tr!("일부 체결", "Partly filled"), false),
        OrderState::Filled => (tr!("체결됨", "Filled"), false),
        OrderState::Canceling => (tr!("취소하는 중", "Canceling"), false),
        OrderState::Canceled => (tr!("취소됨", "Canceled"), false),
        OrderState::Replacing => (tr!("정정하는 중", "Changing"), false),
        OrderState::Replaced => (tr!("정정됨", "Changed"), false),
        OrderState::Rejected => (tr!("거절됨", "Rejected"), true),
        OrderState::Unknown => (tr!("접수 확인 필요", "Not confirmed"), true),
    }
}

fn order_row(ui: &mut Ui, cx: &mut Cx, order: &Order) {
    // As wide as the button and a little room before it.
    let cancel = if is_english() { 84.0 } else { 66.0 };
    let (state, is_problem) = order_state(order);
    let about = about_order(cx, order);
    // What is wrong is never cut off.
    let words = is_problem.then(|| {
        let font = theme::regular(13.5);
        text::wrapped(ui, &about, font, ui.available_width(), 6)
    });
    let height = words.as_ref().map_or(ROW, |words| 36.0 + words.size().y);
    if !page::is_near(ui, height) {
        ui.add_space(height);
        return;
    }
    let name = trf!(
        "{} {} 주문",
        "{}: {} order",
        order.name,
        format::side(order.side)
    );
    let can_cancel = matches!(order.state, OrderState::Pending | OrderState::Partial);
    let mut is_canceled = false;
    let mut is_cut = false;
    let response = page::row(ui, &order.id, height, &name, |ui, rect, _| {
        let (first, second) = (rect.top() + 17.0, rect.top() + 37.0);
        let end = rect.right() - if can_cancel { cancel } else { 0.0 };
        let right = Align2::RIGHT_CENTER;
        let (font, color) = if is_problem {
            (theme::semibold(14.0), theme::text())
        } else {
            (theme::regular(14.0), theme::muted())
        };
        let mut place = text::paint(ui, pos2(end, first), right, state, font, color);
        if is_problem {
            let at = pos2(place.left() - 12.0, first);
            paint_icon(ui.painter(), at, 14.0, Icon::Warning, theme::text());
            place = place.with_min_x(at.x - 7.0);
        }
        let font = theme::semibold(15.0);
        let side = format::side(order.side);
        let left = rect.left();
        let room = place.left() - left - 12.0;
        let (title, _) = text::paint_elided(
            ui,
            pos2(left, first),
            room,
            &order.name,
            font,
            theme::text(),
        );
        if order.rule.is_some() {
            let at = pos2(title.right() + 7.0, first);
            if at.x + tag_width(ui, tr!("자동", "Rule")) < place.left() {
                put_tag(ui, at, tr!("자동", "Rule"));
            }
        }
        if let Some(words) = words {
            let at = pos2(left, rect.top() + 28.0);
            ui.painter().galley(at, words, theme::text());
            return;
        }
        let at = pos2(end, second);
        let font = theme::regular(13.5);
        let room = 0.45 * rect.width();
        let galley = text::fitted_number(ui, &filled(order), theme::regular, 13.5, 10.0, room);
        let filled = text::put(ui.painter(), at, right, galley, theme::muted());
        let at = pos2(left, second);
        let bold = theme::semibold(13.5);
        let word = text::paint(
            ui,
            at,
            Align2::LEFT_CENTER,
            side,
            bold,
            side_color(order.side),
        );
        let at = pos2(word.right() + 6.0, second);
        let room = filled.left() - at.x - 10.0;
        (_, is_cut) = text::paint_elided(ui, at, room, &about, font, theme::muted());
        if can_cancel {
            let id = Id::new(("cancel", &order.id));
            page::at_end(ui, id, rect.right_center(), cancel - 8.0, |ui| {
                let label = trf!("{name} 취소", "Cancel {name}");
                let button = Button::new(tr!("취소", "Cancel")).named(&label).small();
                is_canceled = button.show(ui).clicked();
            });
        }
    });
    if is_canceled {
        cx.send(Command::CancelOrder(order.id.clone()));
        return;
    }
    let rule = order.rule.as_ref();
    let rule = rule.map(|rule| trf!("규칙: {}", "Rule: {}", own::told(rule)));
    let note = order.note.as_ref();
    let note = note.map(|note| own::told(note).into_owned());
    let note = note.filter(|note| !about.contains(note));
    let more: Vec<String> = rule.into_iter().chain(note).collect();
    let is_more = is_cut || !more.is_empty();
    let text = [vec![about], more].concat().join("\n");
    let response = whole_on_hover(response, is_more, &text);
    if response.clicked() {
        cx.act(Act::Open(order.symbol.clone()));
    }
}

/// What the order asks for and since when, or what is wrong with it.
fn about_order(cx: &Cx, order: &Order) -> String {
    if order.state == OrderState::Unknown {
        return tr!(
            "주문이 들어갔을 수 있습니다. 토스증권에서 확인하고, 다시 주문하지 마세요.",
            "The order may have been accepted. Check at Toss Securities, and don't order \
             again."
        )
        .into();
    }
    let note = order.note.as_deref().map(own::told);
    if let (OrderState::Rejected, Some(note)) = (order.state, &note) {
        return note.to_string();
    }
    let what = format!(
        "{} · {} · {}",
        format::order_price(order.currency, order.price),
        own::order_size(order.size),
        format::ago(cx.now, order.at)
    );
    match note {
        // Such as that somebody has made it elsewhere.
        Some(note) if order.state.is_open() => format!("{note} · {what}"),
        _ => what,
    }
}

fn filled(order: &Order) -> String {
    if order.filled.is_zero() {
        return String::new();
    }
    own::text(|| {
        let count = match order.size {
            OrderSize::Shares(all) if order.filled < all => {
                format!("{}/{}", format::quantity(order.filled), own::shares(all))
            }
            _ => own::shares(order.filled),
        };
        match order.average_fill {
            Some(price) => format!("{count} {}", own::price(order.currency, price)),
            None => count,
        }
    })
}

/// Buying and selling have the colors of the market.
pub(super) fn side_color(side: Side) -> Color32 {
    match side {
        Side::Buy => theme::up(),
        Side::Sell => theme::down(),
    }
}

// --- Rules --------------------------------------------------------------------

fn automatic(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    symbol: Option<&Symbol>,
    mode: TradeMode,
) {
    let store = cx.store;
    let list: Vec<&Rule> = store.rules.iter().filter(|r| r.mode == mode).collect();
    let count = trf!("{}개", "{}", list.len());
    heading(ui, store, tr!("자동매매", "Rules"), count, mode, |ui| {
        if mode == store.mode
            && more(
                ui,
                tr!("규칙 만들기", "New rule"),
                tr!("규칙 만들기", "New rule"),
            )
            .clicked()
        {
            make_rule(cx, symbol);
        }
    });
    if list.is_empty() {
        let text = tr!(
            "정한 가격이나 지표에 닿으면 대신 주문하는 규칙을 만들 수 있습니다.",
            "A rule orders for you once a price or an indicator reaches what you set."
        );
        page::empty(ui, text, None);
        return;
    }
    for (i, rule) in list.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(18.0);
        }
        self::rule(ui, cx, state, rule);
    }
}

fn make_rule(cx: &mut Cx, symbol: Option<&Symbol>) {
    match symbol {
        Some(symbol) => {
            let editor = rules::Editor::new(cx.store, symbol);
            cx.act(Act::Ask(Dialog::Rule(Box::new(editor))));
        }
        None => cx.act(Act::Search),
    }
}

/// What a rule is doing, and whether somebody has to look after it.
fn rule_state(state: RuleState) -> (&'static str, bool) {
    match state {
        RuleState::Watching => (tr!("감시 중", "Watching"), false),
        RuleState::Paused => (tr!("일시 정지", "Paused"), false),
        RuleState::Done => (tr!("실행됨", "Done"), false),
        RuleState::Expired => (tr!("기간 끝남", "Expired"), false),
        RuleState::Failed => (tr!("실패", "Failed"), true),
    }
}

/// The line with the name of a rule, and the one with its controls.
const RULE_NAME: f32 = 30.0;
const RULE_END: f32 = 34.0;

fn rule(ui: &mut Ui, cx: &mut Cx, state: &mut State, rule: &Rule) {
    let store = cx.store;
    let is_open = state.opened.as_deref() == Some(&rule.id);
    let width = ui.available_width();
    let sentence = rules::sentence(&rule.draft, store.name(&rule.draft.symbol));
    let words = text::wrapped(ui, &sentence, theme::regular(14.0), width, 4);
    let gauge = match rule.draft.trigger {
        Trigger::PriceAtMost(_) | Trigger::PriceAtLeast(_) | Trigger::Bracket { .. } => 48.0,
        _ => 6.0,
    };
    let height = RULE_NAME + words.size().y + gauge + RULE_END;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let name = own::told(&rule.draft.name);
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Label, true, trf!("규칙 {name}", "Rule {name}"))
    });
    let y = rect.top() + 14.0;
    let (word, is_problem) = rule_state(rule.state);
    let is_on = rule.state == RuleState::Watching;
    let (font, color) = if is_problem || is_on {
        (theme::semibold(14.0), theme::text())
    } else {
        (theme::regular(14.0), theme::muted())
    };
    let at = pos2(rect.right(), y);
    let end = text::paint(ui, at, Align2::RIGHT_CENTER, word, font, color);
    let at = pos2(end.left() - 11.0, y);
    if is_on {
        let painter = ui.painter();
        painter.circle_filled(at, 3.5, theme::text());
    } else if is_problem {
        paint_icon(ui.painter(), at, 14.0, Icon::Warning, theme::text());
    }
    let room = end.left() - 26.0 - rect.left();
    let at = pos2(rect.left(), y);
    let font = theme::semibold(15.0);
    text::paint_elided(ui, at, room, &name, font, theme::text());
    let at = pos2(rect.left(), rect.top() + RULE_NAME);
    let below = at.y + words.size().y;
    ui.painter().galley(at, words, theme::muted());
    if gauge > 20.0 {
        let place = Rect::from_x_y_ranges(rect.x_range(), below + 4.0..=below + gauge);
        self::gauge(ui, store, rule, place);
    }
    controls(
        ui,
        cx,
        state,
        rule,
        rect.with_min_y(rect.bottom() - RULE_END),
    );
    if is_open {
        history(ui, cx, rule);
    }
}

/// How far the price is from what the rule waits for.
fn gauge(ui: &Ui, store: &Store, rule: &Rule, rect: Rect) {
    let currency = rule.draft.symbol.country().currency();
    let now = store.quotes.get(&rule.draft.symbol).map(|q| q.price);
    let marks: Vec<(Decimal, &str)> = match rule.draft.trigger {
        Trigger::PriceAtMost(price) => vec![(price, tr!("이하", "or lower"))],
        Trigger::PriceAtLeast(price) => vec![(price, tr!("이상", "or higher"))],
        Trigger::Bracket {
            stop_loss,
            take_profit,
        } => vec![
            (stop_loss, tr!("손절", "Stop-loss")),
            (take_profit, tr!("익절", "Take-profit")),
        ],
        _ => return,
    };
    let known = marks.iter().map(|(price, _)| *price).chain(now);
    let values: Vec<f64> = known.map(format::float).collect();
    let low = values.iter().copied().fold(f64::MAX, f64::min);
    let high = values.iter().copied().fold(f64::MIN, f64::max);
    let room = (high - low).max(high.abs() * 0.01).max(1e-9) * 0.16;
    let (low, high) = (low - room, high + room);
    let line = Rect::from_x_y_ranges(rect.x_range(), rect.top() + 14.0..=rect.top() + 18.0);
    let x = |price: Decimal| {
        let share = (format::float(price) - low) / (high - low);
        line.left() + line.width() * share as f32
    };
    let painter = ui.painter();
    let round = CornerRadius::from(2.0);
    painter.rect_filled(line, round, theme::track());
    let is_on = rule.state == RuleState::Watching;
    // Where it would act.
    for (price, _) in &marks {
        let at = x(*price);
        let is_below = match rule.draft.trigger {
            Trigger::PriceAtMost(_) => true,
            Trigger::Bracket { stop_loss, .. } => *price == stop_loss,
            _ => false,
        };
        let part = if is_below {
            line.with_max_x(at)
        } else {
            line.with_min_x(at)
        };
        let strength = if is_on { 0.55 } else { 0.25 };
        painter.rect_filled(part, round, theme::data().gamma_multiply(strength));
        let tick = Rect::from_center_size(pos2(at, line.center().y), vec2(2.0, 12.0));
        painter.rect_filled(
            tick,
            1.0,
            if is_on { theme::data() } else { theme::faint() },
        );
    }
    let y = rect.top() + 34.0;
    let mut taken: Vec<Rect> = Vec::new();
    let mut label = |text: &str, at: f32, color: Color32| {
        let galley = text::number(ui, text, theme::regular(13.0));
        let half = galley.size().x / 2.0;
        let at = within(at, line.left() + half, line.right() - half);
        let place = Align2::CENTER_CENTER.anchor_size(pos2(at, y), galley.size());
        if taken.iter().all(|t| !t.expand(5.0).intersects(place)) {
            taken.push(place);
            painter.galley(place.min, galley, color);
        }
    };
    if let Some(now) = now {
        let at = x(now);
        painter.circle_filled(pos2(at, line.center().y), 7.0, theme::canvas()[1]);
        painter.circle_filled(pos2(at, line.center().y), 5.0, theme::text());
        let text = trf!("지금 {}", "Now {}", format::price(currency, now));
        label(&text, at, theme::text());
    }
    for (price, name) in marks {
        let text = format!("{name} {}", format::price(currency, price));
        label(&text, x(price), theme::muted());
    }
}

fn controls(ui: &mut Ui, cx: &mut Cx, state: &mut State, rule: &Rule, rect: Rect) {
    let now = cx.now;
    let latest = rule.history.first();
    let about = match latest {
        Some(entry) => {
            let text = own::told(&entry.text);
            trf!("{} {text}", "{}: {text}", format::ago(now, entry.at))
        }
        None => trf!("{}에 만듦", "created {}", format::ago(now, rule.created)),
    };
    let until = format::day(now.date_naive(), rule.draft.until);
    let until = trf!("{until}까지", "Until {until}");
    let text = match rule.state {
        // It may order until the broker has forgotten it.
        state if rule.is_registered && state != RuleState::Watching => {
            trf!(
                "토스증권에 아직 등록돼 있습니다 · {about}",
                "Still registered at Toss Securities · {about}"
            )
        }
        RuleState::Watching | RuleState::Paused => format!("{until} · {about}"),
        _ => about,
    };
    let y = rect.center().y;
    let font = theme::regular(13.5);
    let at = pos2(rect.left(), y);
    let room = rect.width() - 110.0;
    let (place, is_cut) = text::paint_elided(ui, at, room, &text, font, theme::muted());
    let id = ui.id().with(("about", &rule.id));
    let response = ui.interact(place.expand(4.0), id, Sense::hover());
    whole_on_hover(response, is_cut, &text);
    let id = Id::new(("rule controls", &rule.id));
    // The icons are as far from the edge as the text, and their grounds go beyond it.
    let end = pos2(rect.right() + 8.0, y);
    page::at_end(ui, id, end, 112.0, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let name = own::told(&rule.draft.name);
        let label = trf!("{name} 삭제", "Delete {name}");
        if icon_button(ui, Icon::Trash, &label, true).clicked() {
            let (id, name) = (rule.id.clone(), rule.draft.name.clone());
            cx.act(Act::Ask(Dialog::DeleteRule { id, name }));
        }
        match rule.state {
            RuleState::Watching => {
                let label = trf!("{name} 일시 정지", "Pause {name}");
                if icon_button(ui, Icon::Pause, &label, true).clicked() {
                    cx.send(Command::SetRuleActive(rule.id.clone(), false));
                }
            }
            // The broker only takes one for real money while that is used.
            RuleState::Paused | RuleState::Failed if rule.mode == cx.store.mode => {
                let label = trf!("{name} 다시 시작", "Start {name} again");
                if icon_button(ui, Icon::Play, &label, true).clicked() {
                    resume(cx, rule);
                }
            }
            _ => {}
        }
        if !rule.history.is_empty() {
            let is_open = state.opened.as_deref() == Some(&rule.id);
            let label = trf!("{name} 기록", "History of {name}");
            if icon_button(ui, Icon::Clock, &label, true).clicked() {
                state.opened = (!is_open).then(|| rule.id.clone());
            }
        }
    });
}

/// With real money it is as serious as a new rule.
fn resume(cx: &mut Cx, rule: &Rule) {
    if rule.mode == TradeMode::Paper {
        cx.send(Command::SetRuleActive(rule.id.clone(), true));
        return;
    }
    cx.act(Act::Ask(Dialog::ResumeRule {
        id: rule.id.clone(),
        proposal: Box::new(rules::Proposal::new(rule.draft.clone())),
    }));
}

fn history(ui: &mut Ui, cx: &Cx, rule: &Rule) {
    const MOST: usize = 20;
    /// The column with the time.
    const WHEN: f32 = 92.0;
    let id = ui.id().with(("history", &rule.id));
    let t = motion::appear(ui.ctx(), id, Spring::SMOOTH);
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        let width = ui.available_width() - WHEN;
        ui.add_space(4.0);
        for entry in rule.history.iter().take(MOST) {
            let font = theme::regular(13.5);
            let text = own::told(&entry.text);
            let words = text::wrapped(ui, &text, font.clone(), width, 3);
            let size = vec2(ui.available_width(), words.size().y + 8.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let at = pos2(rect.left(), rect.top() + 4.0 + 8.5);
            let when = format::ago(cx.now, entry.at);
            text::paint_number(ui, at, Align2::LEFT_CENTER, &when, font, theme::muted());
            let at = pos2(rect.left() + WHEN, rect.top() + 4.0);
            ui.painter().galley(at, words, theme::text());
        }
    });
}
