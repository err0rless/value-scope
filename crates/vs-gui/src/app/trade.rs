//! Orders and the rules that trade by themselves, next to the panel that makes orders.

use eframe::egui::{
    Align2, Color32, CornerRadius, Id, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{
    Command, Country, Currency, Decimal, Holding, Order, OrderSize, OrderState, Origin, Rule,
    RuleState, Side, Store, Symbol, TradeMode, Trigger,
};

use super::stock::Places;
use super::{Act, Cx, Dialog, order, rules, stock};
use crate::format;
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, GAP, INSET};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Emphasis, Trend, icon_button, named_value, paint_change, put_tag, sample_tag,
    segmented, tag, tag_width, whole_on_hover,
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
    const WIDE: f32 = 860.0;
    let Places {
        area,
        column,
        panel,
    } = stock::places(window);
    page::scroll(ui, "trade", area, column, |ui| {
        let width = ui.available_width();
        header(ui, cx);
        others(ui, cx, state);
        let mode = shown_mode(cx.store, state);
        if width >= WIDE {
            let half = ((width - GAP) / 2.0).floor();
            page::columns(ui, &[half, width - GAP - half], |columns| {
                let [left, right] = columns else { return };
                automatic(left, cx, state, symbol, mode);
                past_orders(left, cx, state, mode);
                // Next to the panel is what it is about.
                open_orders(right, cx, mode);
                stocks(right, cx, state, order, symbol, mode);
            });
        } else {
            open_orders(ui, cx, mode);
            stocks(ui, cx, state, order, symbol, mode);
            automatic(ui, cx, state, symbol, mode);
            past_orders(ui, cx, state, mode);
        }
    });
    order::panel(ui, cx, order, symbol, panel, true);
}

fn shown_mode(store: &Store, state: &State) -> TradeMode {
    match (store.mode, state.is_other) {
        (TradeMode::Paper, false) | (TradeMode::Live, true) => TradeMode::Paper,
        _ => TradeMode::Live,
    }
}

/// What the orders of this mode work with.
fn header(ui: &mut Ui, cx: &mut Cx) {
    const HEIGHT: f32 = 46.0;
    let store = cx.store;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let at = pos2(rect.left() + 4.0, rect.center().y);
    let font = theme::semibold(26.0);
    let title = text::paint(ui, at, Align2::LEFT_CENTER, "매매", font, theme::TEXT);
    let place = Rect::from_min_max(pos2(title.right() + 14.0, rect.top()), rect.max);
    let layout = eframe::egui::Layout::left_to_right(eframe::egui::Align::Center);
    inside(ui, "trade header", place, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let Some(portfolio) = store.portfolio_of(store.mode) else {
            return;
        };
        let name = match store.mode {
            TradeMode::Paper => "모의 계좌 · 주문 가능",
            TradeMode::Live => "실제 계좌 · 주문 가능",
        };
        let cash = portfolio.cash.map_or("알 수 없음".into(), |cash| {
            let dollars = format::sum(Currency::Usd, cash.usd);
            format!("{dollars} · {}", format::sum(Currency::Krw, cash.krw))
        });
        named_value(ui, name, &cash, None);
        if portfolio.origin == Origin::Sample {
            sample_tag(ui);
        }
    });
}

/// Orders and rules of the other kind of money go on while this one is used.
fn others(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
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
        return;
    }
    let is_live = other == TradeMode::Live;
    let size = vec2(ui.available_width(), 44.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().add(page::tray_shape(rect));
    let name = if is_live { "실거래" } else { "모의투자" };
    let text = match (orders, rules) {
        (0, rules) if is_live => {
            format!("실거래 규칙 {rules}개가 토스증권에 등록돼 있습니다.")
        }
        (0, rules) => format!("모의투자 규칙 {rules}개가 계속 실행 중입니다."),
        (orders, 0) => format!("{name} 미체결 주문이 {orders}건 있습니다."),
        (orders, rules) => {
            let what = if is_live {
                "등록된"
            } else {
                "실행 중인"
            };
            format!("{name} 미체결 주문 {orders}건과 {what} 규칙 {rules}개가 있습니다.")
        }
    };
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &text));
    let at = pos2(rect.left() + 18.0, rect.center().y);
    let font = theme::semibold(13.5);
    text::paint_elided(ui, at, rect.width() - 150.0, &text, font, theme::TEXT);
    let label = if state.is_other {
        "돌아가기"
    } else {
        "보기"
    };
    let end = rect.right_center() - vec2(8.0, 0.0);
    let id = Id::new("other mode");
    page::at_end(ui, id, end, 110.0, |ui| {
        if Button::new(label).small().show(ui).clicked() {
            state.is_other = !state.is_other;
        }
    });
}

// --- Orders -------------------------------------------------------------------

/// Whether what belongs to that kind of money is made up.
fn is_sample(store: &Store, mode: TradeMode) -> bool {
    let portfolio = store.portfolio_of(mode);
    mode == TradeMode::Paper && portfolio.is_some_and(|p| p.origin == Origin::Sample)
}

fn open_orders(ui: &mut Ui, cx: &mut Cx, mode: TradeMode) {
    let store = cx.store;
    let of_mode = store.orders.iter().filter(|o| o.mode == mode);
    let open: Vec<&Order> = of_mode.filter(|o| o.state.is_open()).collect();
    page::tray(ui, 150.0, |ui| {
        let title = format!("미체결 주문 {}", open.len());
        page::heading(ui, &title, is_sample(store, mode), |ui| mode_mark(ui, mode));
        if open.is_empty() {
            let text = "체결을 기다리는 주문이 없습니다.";
            page::empty(ui, 92.0, Icon::Check, text, None);
            return;
        }
        page::rows(ui, open.len(), ORDER, |ui, i| order_row(ui, cx, open[i]));
        ui.add_space(8.0);
    });
}

fn past_orders(ui: &mut Ui, cx: &mut Cx, state: &mut State, mode: TradeMode) {
    const FEW: usize = 12;
    let store = cx.store;
    let of_mode = store.orders.iter().filter(|o| o.mode == mode);
    let past: Vec<&Order> = of_mode.filter(|o| !o.state.is_open()).collect();
    page::tray(ui, 150.0, |ui| {
        let title = format!("지난 주문 {}", past.len());
        page::heading(ui, &title, is_sample(store, mode), |ui| mode_mark(ui, mode));
        if past.is_empty() {
            let text = "지난 주문이 없습니다.";
            page::empty(ui, 92.0, Icon::Clock, text, None);
            return;
        }
        let shown = if state.shows_all {
            past.len()
        } else {
            past.len().min(FEW)
        };
        page::rows(ui, shown, ORDER, |ui, i| order_row(ui, cx, past[i]));
        if shown < past.len() {
            let text = format!("{}건 더 보기", past.len() - shown);
            ui.add_space(4.0);
            ui.vertical_centered(|ui| {
                let more = Button::new(&text).emphasis(Emphasis::Quiet).small();
                if more.show(ui).clicked() {
                    state.shows_all = true;
                }
            });
        }
        ui.add_space(8.0);
    });
}

/// Brings a stock into the panel with one click, and with a side as well.
fn stocks(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    order: &mut order::State,
    chosen: Option<&Symbol>,
    mode: TradeMode,
) {
    const ROW: f32 = 50.0;
    let store = cx.store;
    // The panel only trades with the money of the present mode.
    if mode != store.mode {
        return;
    }
    let held = store.portfolio_of(mode).map_or(&[][..], |p| &p.holdings);
    let mut list: Vec<&Symbol> = if state.lists_watched {
        store.watched.iter().collect()
    } else {
        held.iter().map(|h| &h.symbol).collect()
    };
    list.sort_by_key(|s| s.country() == Country::Kr);
    page::tray(ui, 150.0, |ui| {
        page::heading(ui, "주문할 종목", is_sample(store, mode), |ui| {
            let names = [
                format!("보유 {}", held.len()),
                format!("관심 {}", store.watched.len()),
            ];
            let choices = [
                Choice::new(false, &names[0]).named("보유 종목에서 고르기"),
                Choice::new(true, &names[1]).named("관심 종목에서 고르기"),
            ];
            segmented(ui, &mut state.lists_watched, &choices, 30.0, None);
        });
        if list.is_empty() {
            let text = if state.lists_watched {
                "관심 종목이 없습니다. 종목의 별을 누르면 여기에 나옵니다."
            } else {
                "보유한 종목이 없습니다."
            };
            page::empty(ui, 92.0, Icon::Stock, text, None);
            return;
        }
        page::rows(ui, list.len(), ROW, |ui, i| {
            let symbol = list[i];
            let is_chosen = chosen == Some(symbol);
            let held = held.iter().find(|h| h.symbol == *symbol);
            if let Some(side) = stock_row(ui, store, symbol, held, is_chosen, ROW) {
                if let Some(side) = side {
                    order.turn_to(side);
                }
                cx.act(Act::Choose(symbol.clone()));
            }
        });
        ui.add_space(8.0);
    });
}

/// Returns whether the stock was clicked, and the side if it was one of the buttons.
fn stock_row(
    ui: &mut Ui,
    store: &Store,
    symbol: &Symbol,
    held: Option<&Holding>,
    is_chosen: bool,
    height: f32,
) -> Option<Option<Side>> {
    const BUTTONS: f32 = 104.0;
    let name = store.name(symbol);
    let label = format!("{name} 주문하기");
    let mut side = None;
    let response = page::row(ui, symbol, height, &label, |ui, rect, _| {
        let (first, second) = (rect.center().y - 9.5, rect.center().y + 9.5);
        if is_chosen {
            let mark =
                Rect::from_center_size(pos2(rect.left() - 9.0, rect.center().y), vec2(3.0, 24.0));
            ui.painter().rect_filled(mark, 1.5, theme::TEXT);
        }
        let small = || theme::regular(12.5);
        let end = rect.right() - BUTTONS - 14.0;
        let currency = symbol.country().currency();
        let quote = store.quotes.get(symbol);
        let price = quote.map_or(format::UNKNOWN.into(), |q| format::money(currency, q.price));
        let room = rect.width() * 0.28;
        let galley = text::fitted_number(ui, &price, theme::semibold, 14.0, 10.0, room);
        let right = Align2::RIGHT_CENTER;
        let place = text::put(ui.painter(), pos2(end, first), right, galley, theme::TEXT);
        if let Some(rate) = quote.and_then(|q| q.change_rate()) {
            let text = format::signed_percent(rate);
            let trend = Trend::of(rate.round_dp(4));
            paint_change(ui, pos2(end, second), right, &text, trend, 12.5);
        }
        let room = place.left().min(end - 74.0) - rect.left() - 12.0;
        let font = theme::semibold(14.0);
        text::paint_elided(ui, pos2(rect.left(), first), room, name, font, theme::TEXT);
        let about = match held {
            Some(held) => format!("{symbol} · {}", format::shares(held.quantity)),
            None => symbol.to_string(),
        };
        let at = pos2(rect.left(), second);
        text::paint_elided(ui, at, room, &about, small(), theme::QUIET);
        let id = Id::new(("order sides", symbol));
        let end = rect.right_center();
        page::at_end(ui, id, end, BUTTONS, |ui| {
            for (way, can) in [(Side::Sell, held.is_some()), (Side::Buy, true)] {
                let word = format::side(way);
                let label = format!("{name} {word} 준비");
                let button = Button::new(word).named(&label).small().enabled(can);
                if button.width(50.0).show(ui).clicked() {
                    side = Some(way);
                }
            }
        });
    });
    if side.is_some() {
        return Some(side);
    }
    response.clicked().then_some(None)
}

/// Lists of real orders and rules say so.
fn mode_mark(ui: &mut Ui, mode: TradeMode) {
    if mode == TradeMode::Live {
        tag(ui, "실거래", theme::TEXT);
    }
}

const ORDER: f32 = 58.0;

fn order_state(order: &Order) -> (String, Color32) {
    match order.state {
        OrderState::Pending => ("대기 중".into(), theme::MUTED),
        OrderState::Partial => ("일부 체결".into(), theme::TEXT),
        OrderState::Filled => ("체결됨".into(), theme::TEXT),
        OrderState::Canceling => ("취소하는 중".into(), theme::MUTED),
        OrderState::Canceled => ("취소됨".into(), theme::QUIET),
        OrderState::Replacing => ("정정하는 중".into(), theme::MUTED),
        OrderState::Replaced => ("정정됨".into(), theme::QUIET),
        OrderState::Rejected => ("거절됨".into(), theme::CAUTION),
        OrderState::Unknown => ("접수 확인 필요".into(), theme::CAUTION),
    }
}

fn order_row(ui: &mut Ui, cx: &mut Cx, order: &Order) {
    let name = format!("{} {} 주문", order.name, format::side(order.side));
    let can_cancel = matches!(order.state, OrderState::Pending | OrderState::Partial);
    let mut is_canceled = false;
    let mut is_cut = false;
    let mut about = String::new();
    let response = page::row(ui, &order.id, ORDER, &name, |ui, rect, _| {
        let (first, second) = (rect.center().y - 10.5, rect.center().y + 10.5);
        side_tag(ui, pos2(rect.left(), rect.center().y), order.side);
        let left = rect.left() + 50.0;
        let end = rect.right() - if can_cancel { 70.0 } else { 0.0 };
        let (state, color) = order_state(order);
        let right = Align2::RIGHT_CENTER;
        let font = theme::semibold(13.0);
        let place = text::paint(ui, pos2(end, first), right, &state, font, color);
        let fill = filled(order);
        let font = theme::regular(12.5);
        let at = pos2(end, second);
        let filled = text::paint_number(ui, at, right, &fill, font, theme::QUIET);

        let font = theme::semibold(14.0);
        let room = place.left() - left - 12.0;
        let (title, _) =
            text::paint_elided(ui, pos2(left, first), room, &order.name, font, theme::TEXT);
        if order.rule.is_some() {
            let at = pos2(title.right() + 7.0, first);
            if at.x + tag_width(ui, "자동") < place.left() {
                put_tag(ui, at, "자동");
            }
        }
        about = about_order(cx, order);
        let color = match order.state {
            OrderState::Rejected | OrderState::Unknown => theme::TEXT,
            _ => theme::QUIET,
        };
        let font = theme::regular(12.5);
        let room = filled.left() - left - 12.0;
        (_, is_cut) = text::paint_elided(ui, pos2(left, second), room, &about, font, color);
        if can_cancel {
            let id = Id::new(("cancel", &order.id));
            page::at_end(ui, id, rect.right_center(), 62.0, |ui| {
                let label = format!("{name} 취소");
                let button = Button::new("취소").named(&label).small();
                is_canceled = button.show(ui).clicked();
            });
        }
    });
    if is_canceled {
        cx.send(Command::CancelOrder(order.id.clone()));
        return;
    }
    let rule = order.rule.as_ref().map(|rule| format!("규칙: {rule}"));
    let note = order.note.clone().filter(|note| !about.contains(note));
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
        return "주문이 들어갔을 수 있습니다. 토스증권에서 확인하고, 다시 주문하지 마세요.".into();
    }
    if let (OrderState::Rejected, Some(note)) = (order.state, &order.note) {
        return note.clone();
    }
    let what = format!(
        "{} · {} · {}",
        format::order_price(order.currency, order.price),
        format::order_size(order.size),
        format::ago(cx.now, order.at)
    );
    match &order.note {
        // Such as that somebody has made it elsewhere.
        Some(note) if order.state.is_open() => format!("{note} · {what}"),
        _ => what,
    }
}

fn filled(order: &Order) -> String {
    if order.filled.is_zero() {
        return String::new();
    }
    let price = order
        .average_fill
        .map(|price| format::money(order.currency, price));
    let count = match order.size {
        OrderSize::Shares(all) if order.filled < all => {
            format!("{}/{}", format::quantity(order.filled), format::shares(all))
        }
        _ => format::shares(order.filled),
    };
    match price {
        Some(price) => format!("{count} {price}"),
        None => count,
    }
}

fn side_tag(ui: &Ui, left: eframe::egui::Pos2, side: Side) {
    let rect = Align2::LEFT_CENTER.anchor_size(left, vec2(38.0, 24.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::from(8.0), theme::SUNK);
    let font = theme::semibold(12.5);
    let center = Align2::CENTER_CENTER;
    let text = format::side(side);
    text::paint(ui, rect.center(), center, text, font, side_color(side));
}

/// Buying and selling have the colors of the market, in text on trays and sheets.
pub(super) fn side_color(side: Side) -> Color32 {
    match side {
        Side::Buy => theme::UP,
        Side::Sell => theme::DOWN,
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
    // Without any it is as high as the two empty trays next to it.
    let least = if list.is_empty() { 314.0 } else { 150.0 };
    page::tray(ui, least, |ui| {
        let title = format!("자동매매 {}", list.len());
        page::heading(ui, &title, is_sample(store, mode), |ui| {
            if mode == store.mode {
                let button = Button::new("규칙 만들기")
                    .icon(Icon::Plus)
                    .emphasis(Emphasis::Primary)
                    .small();
                if button.show(ui).clicked() {
                    make_rule(cx, symbol);
                }
            }
            mode_mark(ui, mode);
        });
        if list.is_empty() {
            let text = "정한 가격이나 지표에 닿으면 대신 주문하는 규칙을 만들 수 있습니다.";
            page::empty(ui, 250.0, Icon::Bolt, text, None);
            return;
        }
        for (i, rule) in list.into_iter().enumerate() {
            if i > 0 {
                page::separator(ui);
            }
            self::rule(ui, cx, state, rule);
        }
        ui.add_space(6.0);
    });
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

fn rule_state(state: RuleState) -> (&'static str, Color32) {
    match state {
        RuleState::Watching => ("감시 중", theme::TEXT),
        RuleState::Paused => ("일시 정지", theme::MUTED),
        RuleState::Done => ("실행됨", theme::TEXT),
        RuleState::Expired => ("기간 끝남", theme::QUIET),
        RuleState::Failed => ("실패", theme::CAUTION),
    }
}

fn rule(ui: &mut Ui, cx: &mut Cx, state: &mut State, rule: &Rule) {
    let store = cx.store;
    let is_open = state.opened.as_deref() == Some(&rule.id);
    let width = ui.available_width() - 2.0 * INSET;
    let sentence = rules::sentence(&rule.draft, store.name(&rule.draft.symbol));
    let words = text::wrapped(ui, &sentence, theme::regular(13.0), width, 3);
    let gauge = match rule.draft.trigger {
        Trigger::PriceAtMost(_) | Trigger::PriceAtLeast(_) | Trigger::Bracket { .. } => 44.0,
        _ => 0.0,
    };
    let height = 44.0 + words.size().y + gauge + 42.0;
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        let text = format!("규칙 {}", rule.draft.name);
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    let inner = rect.shrink2(vec2(INSET, 0.0));
    let first = rect.top() + 24.0;
    let (word, color) = rule_state(rule.state);
    // The dot breathes as little as anything else: it only says that it is on.
    let font = theme::semibold(12.5);
    let at = pos2(inner.right(), first);
    let end = text::paint(ui, at, Align2::RIGHT_CENTER, word, font, color);
    if rule.state == RuleState::Watching {
        let at = pos2(end.left() - 9.0, first);
        ui.painter()
            .circle_filled(at, 5.5, theme::TEXT.gamma_multiply(0.22));
        ui.painter().circle_filled(at, 3.0, theme::TEXT);
    }
    let font = theme::semibold(14.5);
    let room = end.left() - 26.0 - inner.left();
    let at = pos2(inner.left(), first);
    text::paint_elided(ui, at, room, &rule.draft.name, font, theme::TEXT);
    let at = pos2(inner.left(), rect.top() + 40.0);
    let below = at.y + words.size().y;
    ui.painter().galley(at, words, theme::MUTED);
    if gauge > 0.0 {
        let place = Rect::from_x_y_ranges(inner.x_range(), below..=below + gauge);
        self::gauge(ui, store, rule, place);
    }
    controls(ui, cx, state, rule, inner.with_min_y(rect.bottom() - 42.0));
    if is_open {
        history(ui, cx, rule);
    }
}

/// How far the price is from what the rule waits for.
fn gauge(ui: &Ui, store: &Store, rule: &Rule, rect: Rect) {
    let currency = rule.draft.symbol.country().currency();
    let now = store.quotes.get(&rule.draft.symbol).map(|q| q.price);
    let marks: Vec<(Decimal, &str)> = match rule.draft.trigger {
        Trigger::PriceAtMost(price) => vec![(price, "이하")],
        Trigger::PriceAtLeast(price) => vec![(price, "이상")],
        Trigger::Bracket {
            stop_loss,
            take_profit,
        } => vec![(stop_loss, "손절"), (take_profit, "익절")],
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
    painter.rect_filled(line, round, theme::TRACK);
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
        painter.rect_filled(part, round, theme::DATA.gamma_multiply(strength));
        let tick = Rect::from_center_size(pos2(at, line.center().y), vec2(2.0, 12.0));
        painter.rect_filled(tick, 1.0, if is_on { theme::DATA } else { theme::FAINT });
    }
    let y = rect.top() + 33.0;
    let mut taken: Vec<Rect> = Vec::new();
    let mut label = |text: &str, at: f32, color: Color32| {
        let galley = text::number(ui, text, theme::regular(12.0));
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
        painter.circle_filled(pos2(at, line.center().y), 6.5, theme::TRAY);
        painter.circle_filled(pos2(at, line.center().y), 5.0, theme::TEXT);
        let text = format!("지금 {}", format::price(currency, now));
        label(&text, at, theme::TEXT);
    }
    for (price, name) in marks {
        let text = format!("{name} {}", format::price(currency, price));
        label(&text, x(price), theme::MUTED);
    }
}

fn controls(ui: &mut Ui, cx: &mut Cx, state: &mut State, rule: &Rule, rect: Rect) {
    let now = cx.now;
    let latest = rule.history.first();
    let about = match latest {
        Some(entry) => format!("{} {}", format::ago(now, entry.at), entry.text),
        None => format!("{}에 만듦", format::ago(now, rule.created)),
    };
    let until = format!("{}까지", format::short_day(rule.draft.until));
    let text = match rule.state {
        // It may order until the broker has forgotten it.
        state if rule.is_registered && state != RuleState::Watching => {
            format!("토스증권에 아직 등록돼 있습니다 · {about}")
        }
        RuleState::Watching | RuleState::Paused => format!("{until} · {about}"),
        _ => about,
    };
    let y = rect.top() + 17.0;
    let font = theme::regular(12.5);
    let at = pos2(rect.left(), y);
    let room = rect.width() - 116.0;
    let (place, is_cut) = text::paint_elided(ui, at, room, &text, font, theme::QUIET);
    let id = ui.id().with(("about", &rule.id));
    let response = ui.interact(place.expand(4.0), id, Sense::hover());
    whole_on_hover(response, is_cut, &text);
    let id = Id::new(("rule controls", &rule.id));
    let end = pos2(rect.right() + 8.0, y);
    page::at_end(ui, id, end, 112.0, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let name = &rule.draft.name;
        let label = format!("{name} 삭제");
        if icon_button(ui, Icon::Trash, &label, true).clicked() {
            let (id, name) = (rule.id.clone(), name.clone());
            cx.act(Act::Ask(Dialog::DeleteRule { id, name }));
        }
        match rule.state {
            RuleState::Watching => {
                let label = format!("{name} 일시 정지");
                if icon_button(ui, Icon::Pause, &label, true).clicked() {
                    cx.send(Command::SetRuleActive(rule.id.clone(), false));
                }
            }
            // The broker only takes one for real money while that is used.
            RuleState::Paused | RuleState::Failed if rule.mode == cx.store.mode => {
                let label = format!("{name} 다시 시작");
                if icon_button(ui, Icon::Play, &label, true).clicked() {
                    resume(cx, rule);
                }
            }
            _ => {}
        }
        if !rule.history.is_empty() {
            let is_open = state.opened.as_deref() == Some(&rule.id);
            let label = format!("{name} 기록");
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
    let t = motion::appear(
        ui.ctx(),
        ui.id().with(("history", &rule.id)),
        Spring::SMOOTH,
    );
    ui.scope(|ui| {
        ui.multiply_opacity(t);
        let width = ui.available_width() - 2.0 * INSET - 92.0;
        for entry in rule.history.iter().take(MOST) {
            let words = text::wrapped(ui, &entry.text, theme::regular(12.5), width, 3);
            let size = vec2(ui.available_width(), words.size().y + 8.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let at = pos2(rect.left() + INSET, rect.top() + 4.0 + 8.0);
            let when = format::ago(cx.now, entry.at);
            let font = theme::regular(12.5);
            text::paint_number(ui, at, Align2::LEFT_CENTER, &when, font, theme::QUIET);
            let at = pos2(rect.left() + INSET + 92.0, rect.top() + 4.0);
            ui.painter().galley(at, words, theme::MUTED);
        }
        ui.add_space(10.0);
    });
}
