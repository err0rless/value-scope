//! The panel that makes orders: the book, whether to buy or sell, and how much. It only
//! asks for a check. The order itself leaves from the ticket.

use std::ops::RangeInclusive;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Key, Layout, Modifiers, Rect, Response, Sense,
    Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{
    Country, Currency, Decimal, Holding, Level, OrderBook, OrderDraft, OrderPrice, OrderSize,
    Portfolio, Session, Side, Store, Symbol, TradeMode,
};

use super::{Act, Cx, order_name};
use crate::format;
use crate::theme;
use crate::ui::chrome;
use crate::ui::glass::{self, Look};
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;

use crate::ui::page;
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Emphasis, Field, Touch, Trend, focus_ring, icon_button, paint_change, segmented,
};

pub(super) const WIDTH: f32 = 340.0;
const INSET: f32 = 14.0;
const GAP: f32 = 8.0;
const SLOT: f32 = 38.0;
/// What is left for fees when everything is spent.
const RESERVE: (i64, u32) = (3, 3);
/// Seconds after which an answer doesn't come any more.
const PATIENCE: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Limit,
    Market,
    /// For a sum in dollars, at the market price. That may buy less than a share.
    Amount,
}

pub(super) struct State {
    /// The engine has been asked and hasn't answered yet.
    pub is_checking: bool,
    asked_at: f64,
    /// What the user wants a ticket for. One for anything else comes too late.
    asked: Option<OrderDraft>,
    /// Where the button is, as the ticket grows out of it.
    pub button: Option<Rect>,
    side: Side,
    kind: Kind,
    price: String,
    shares: String,
    dollars: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            is_checking: false,
            asked_at: 0.0,
            asked: None,
            button: None,
            side: Side::Buy,
            kind: Kind::Limit,
            price: String::new(),
            shares: String::new(),
            dollars: String::new(),
        }
    }
}

/// What is known about the stock that the order is about.
struct Subject<'a> {
    store: &'a Store,
    symbol: &'a Symbol,
    currency: Currency,
    is_etf: bool,
    price: Option<Decimal>,
    portfolio: Option<&'a Portfolio>,
    held: Option<&'a Holding>,
}

impl<'a> Subject<'a> {
    fn new(store: &'a Store, symbol: &'a Symbol) -> Self {
        Self {
            store,
            symbol,
            currency: symbol.country().currency(),
            is_etf: store.stocks.get(symbol).is_some_and(|s| s.is_etf),
            price: store.quotes.get(symbol).map(|q| q.price),
            portfolio: store.portfolio_of(store.mode),
            held: store.holding(symbol, store.mode),
        }
    }

    fn cash(&self) -> Option<Decimal> {
        let cash = self.portfolio?.cash;
        Some(match self.currency {
            Currency::Krw => cash.krw,
            Currency::Usd => cash.usd,
        })
    }

    /// Only American stocks are bought for an amount.
    fn has_amounts(&self, side: Side) -> bool {
        self.symbol.country() == Country::Us && side == Side::Buy
    }
}

impl State {
    /// Another stock has other prices. What kind of order it is stays.
    pub fn start_over(&mut self, _symbol: &Symbol) {
        self.forget_question();
        self.price.clear();
        self.shares.clear();
        self.dollars.clear();
    }

    /// The engine is asked for a ticket, and no other one is waited for.
    pub fn ask(&mut self, draft: OrderDraft, time: f64) {
        self.is_checking = true;
        self.asked_at = time;
        self.asked = Some(draft);
    }

    /// Whether a ticket for this is the one that is waited for. It is so only once.
    pub fn takes(&mut self, draft: &OrderDraft) -> bool {
        let is_it = self.asked.as_ref() == Some(draft);
        if is_it {
            self.forget_question();
        }
        is_it
    }

    /// The user doesn't want a ticket any more.
    pub fn forget_question(&mut self) {
        self.is_checking = false;
        self.asked = None;
    }

    /// An order that is on its way must not be made again by mistake.
    pub fn forget_size(&mut self) {
        self.shares.clear();
        self.dollars.clear();
    }

    /// The panel buys or sells from now on.
    pub fn turn_to(&mut self, side: Side) {
        self.side = side;
    }

    fn kind(&self, subject: &Subject) -> Kind {
        if self.kind == Kind::Amount && !subject.has_amounts(self.side) {
            Kind::Market
        } else {
            self.kind
        }
    }

    fn set_price(&mut self, currency: Currency, price: Decimal) {
        self.price = format::price(currency, price);
    }

    /// What the form says, or what is missing.
    fn draft(&self, subject: &Subject) -> Result<OrderDraft, String> {
        let kind = self.kind(subject);
        let known = |text: &str| format::parse(text).filter(|v| *v > Decimal::ZERO);
        let price = match kind {
            Kind::Limit => OrderPrice::Limit(known(&self.price).ok_or("가격을 입력해 주세요")?),
            Kind::Market | Kind::Amount => OrderPrice::Market,
        };
        if self.side == Side::Sell && subject.held.is_none() {
            return Err("보유한 수량이 없습니다".into());
        }
        let size = if kind == Kind::Amount {
            OrderSize::Amount(known(&self.dollars).ok_or("금액을 입력해 주세요")?)
        } else {
            let shares = known(&self.shares).ok_or("수량을 입력해 주세요")?;
            self.check_shares(subject, kind, shares)?;
            OrderSize::Shares(shares)
        };
        Ok(OrderDraft {
            symbol: subject.symbol.clone(),
            side: self.side,
            price,
            size,
        })
    }

    /// Parts of a share are only sold at the market price, and only American ones.
    fn check_shares(&self, subject: &Subject, kind: Kind, shares: Decimal) -> Result<(), String> {
        if let Some(held) = subject.held.filter(|_| self.side == Side::Sell)
            && shares > held.quantity
        {
            return Err("보유한 수량보다 많습니다".into());
        }
        if shares.fract().is_zero() {
            return Ok(());
        }
        match (subject.symbol.country(), self.side, kind) {
            (Country::Us, Side::Sell, Kind::Market) => Ok(()),
            (Country::Us, Side::Sell, _) => Err("1주 미만은 시장가로 팝니다".into()),
            (Country::Us, Side::Buy, _) => Err("1주 미만은 금액으로 삽니다".into()),
            (Country::Kr, ..) => Err("1주 단위로 입력해 주세요".into()),
        }
    }

    /// A share of what the user can spend or owns.
    fn take(&mut self, subject: &Subject, percent: i64) {
        let share = Decimal::new(percent, 2);
        let is_all = percent == 100;
        let kind = self.kind(subject);
        if self.side == Side::Sell {
            let Some(held) = subject.held else { return };
            let part = held.quantity * share;
            let may_split = subject.symbol.country() == Country::Us && kind == Kind::Market;
            let shares = match (is_all, may_split) {
                (true, true) => part,
                (_, true) => part.round_dp(6),
                (_, false) => part.floor(),
            };
            self.shares = format::quantity(shares);
            return;
        }
        let Some(cash) = subject.cash() else { return };
        let (reserve, places) = RESERVE;
        let free = cash * share * (Decimal::ONE - Decimal::new(reserve, places));
        if kind == Kind::Amount {
            self.dollars = format::price(
                Currency::Usd,
                (free * Decimal::from(100)).floor() / Decimal::from(100),
            );
            return;
        }
        let limit = format::parse(&self.price).filter(|_| kind == Kind::Limit);
        let Some(price) = limit.or(subject.price).filter(|p| *p > Decimal::ZERO) else {
            return;
        };
        let shares = free.checked_div(price).unwrap_or_default().floor();
        self.shares = format::quantity(shares);
    }
}

/// What an order is about to cost or bring, before fees.
fn estimate(draft: &OrderDraft, now: Option<Decimal>) -> Option<Decimal> {
    match (draft.size, draft.price) {
        (OrderSize::Amount(amount), _) => Some(amount),
        (OrderSize::Shares(shares), OrderPrice::Limit(price)) => shares.checked_mul(price),
        (OrderSize::Shares(shares), OrderPrice::Market) => shares.checked_mul(now?),
    }
}

/// The panel in its place. `has_header` names the stock, where the page doesn't.
pub(super) fn panel(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    symbol: Option<&Symbol>,
    rect: Rect,
    has_header: bool,
) {
    let is_live = cx.store.mode == TradeMode::Live;
    let id = Id::new("order panel");
    let rect = rect.with_max_y(rect.bottom().min(rect.top() + tallest(has_header)));
    glass::capture(ui.painter());
    glass::panel(ui.painter(), rect, Look::PANEL);
    let inner = rect.shrink(INSET);
    inside(ui, id, inner, Layout::default(), |ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let about = if is_live {
            "실제 돈으로 주문합니다"
        } else {
            "실제 주문이 아닙니다"
        };
        chrome::mode_line(ui, is_live, about);
        let Some(symbol) = symbol else {
            let text = "주문할 종목을 먼저 골라 주세요.";
            let room = inner.bottom() - ui.cursor().top();
            if page::empty(ui, room, Icon::Search, text, Some("종목 찾기")) {
                cx.act(Act::Search);
            }
            return;
        };
        let subject = Subject::new(cx.store, symbol);
        if has_header {
            header(ui, cx, &subject);
        }
        let room = inner.bottom() - ui.cursor().top() - form_height() - GAP;
        let size = vec2(ui.available_width(), room.max(0.0));
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        book(ui, state, &subject, place);
        form(ui, cx, state, &subject);
    });
}

const HEADER: f32 = 42.0;
/// As many prices as the broker sends for each side.
const LEVELS: usize = 10;
/// The most and the least that a row of the book is high.
const ROW: RangeInclusive<f32> = 18.5..=30.0;
/// Between the two sides of the book.
const MIDDLE: f32 = 9.0;
const SIDE: f32 = 36.0;
const KIND: f32 = 32.0;
const QUICK: f32 = 28.0;
const SUMMARY: f32 = 46.0;
const BUTTON: f32 = 44.0;

const fn form_height() -> f32 {
    SIDE + KIND + 2.0 * SLOT + QUICK + SUMMARY + BUTTON + 6.0 * GAP
}

/// More room than that would only take the form away from the book.
fn tallest(has_header: bool) -> f32 {
    let header = if has_header { HEADER + GAP } else { 0.0 };
    let book = 2.0 * LEVELS as f32 * ROW.end() + MIDDLE;
    2.0 * INSET + chrome::MODE_LINE + GAP + header + book + GAP + form_height()
}

/// The stock, which a click changes.
fn header(ui: &mut Ui, cx: &mut Cx, subject: &Subject) {
    let size = vec2(ui.available_width(), HEADER);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = subject.store.name(subject.symbol);
    response.widget_info(|| {
        let text = format!("주문할 종목: {name}, 바꾸기");
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(theme::RADIUS);
    // The colors of the market are too dark for something that is raised.
    ui.painter().rect_filled(rect, round, theme::WELL);
    ui.painter().rect_filled(rect, round, touch.shade());
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let (first, second) = (rect.center().y - 9.0, rect.center().y + 9.0);
    let width = inner.width() * 0.5;
    let font = theme::semibold(14.0);
    let at = pos2(inner.left(), first);
    text::paint_elided(ui, at, width, name, font, theme::TEXT);
    let at = pos2(inner.left(), second);
    let (place, _) = text::paint_elided(
        ui,
        at,
        width - 16.0,
        subject.symbol.as_str(),
        theme::regular(12.5),
        theme::MUTED,
    );
    let at = pos2(place.right() + 11.0, second);
    paint_icon(ui.painter(), at, 10.0, Icon::Search, theme::MUTED);
    let right = Align2::RIGHT_CENTER;
    if let Some(quote) = subject.store.quotes.get(subject.symbol) {
        let price = format::money(subject.currency, quote.price);
        let galley = text::fitted_number(ui, &price, theme::semibold, 14.0, 10.0, width - 12.0);
        let at = pos2(inner.right(), first);
        text::put(ui.painter(), at, right, galley, theme::TEXT);
        if let Some(rate) = quote.change_rate() {
            let trend = Trend::of(rate.round_dp(4));
            let text = format::signed_percent(rate);
            paint_change(ui, pos2(inner.right(), second), right, &text, trend, 12.5);
        }
    }
    focus_ring(ui, &response, rect, theme::RADIUS);
    if response.clicked() {
        cx.act(Act::Search);
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("다른 종목 고르기 (Ctrl+K)");
}

// --- The book -----------------------------------------------------------------

/// Both sides with the best prices in the middle. A click takes the price over.
fn book(ui: &mut Ui, state: &mut State, subject: &Subject, rect: Rect) {
    let known = subject.store.books.get(subject.symbol);
    let Some(book) = known.filter(|b| !(b.asks.is_empty() && b.bids.is_empty())) else {
        let text = match known {
            Some(_) => "지금은 호가가 없습니다.",
            None => "호가를 기다리고 있습니다.",
        };
        inside(ui, "no book", rect, Layout::default(), |ui| {
            page::empty(ui, rect.height(), Icon::Clock, text, None);
        });
        return;
    };
    let half = (rect.height() - MIDDLE) / 2.0;
    let count = ((half / ROW.start()) as usize).clamp(1, LEVELS);
    let row = (half / count as f32).min(*ROW.end());
    let most = book
        .asks
        .iter()
        .take(count)
        .chain(book.bids.iter().take(count));
    let most = most.map(|l| l.volume).max().unwrap_or_default();
    let middle = rect.top() + row * count as f32 + MIDDLE / 2.0;
    let mut chosen = None;
    for (side, levels) in [(Side::Sell, &book.asks), (Side::Buy, &book.bids)] {
        for (i, level) in levels.iter().take(count).enumerate() {
            let top = match side {
                Side::Sell => middle - MIDDLE / 2.0 - row * (i + 1) as f32,
                Side::Buy => middle + MIDDLE / 2.0 + row * i as f32,
            };
            let place = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), row));
            if self::level(ui, subject, place, (side, i), level, most).clicked() {
                chosen = Some(level.price);
            }
        }
    }
    balance(ui, book, rect, middle);
    if let Some(price) = chosen {
        state.kind = Kind::Limit;
        state.set_price(subject.currency, price);
    }
}

fn level(
    ui: &mut Ui,
    subject: &Subject,
    rect: Rect,
    (side, index): (Side, usize),
    level: &Level,
    most: Decimal,
) -> Response {
    let id = ui.id().with(("level", format::side(side), index));
    let response = ui.interact(rect, id, Sense::click());
    let price = format::price(subject.currency, level.price);
    let volume = format::count(level.volume);
    response.widget_info(|| {
        let text = format!("{} 호가 {price}, 잔량 {volume}주", format::side(side));
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    let painter = ui.painter();
    let inner = rect.shrink2(vec2(0.0, 1.0));
    let round = CornerRadius::from(6.0);
    // The price that somebody has paid last.
    let is_current = subject.price == Some(level.price);
    if is_current {
        painter.rect_filled(inner, round, theme::WELL);
    }
    painter.rect_filled(inner, round, touch.shade());
    let share = level.volume.checked_div(most).map_or(0.0, format::float) as f32;
    let length = (rect.width() * 0.52 * share).max(2.0);
    let color = match side {
        Side::Sell => theme::DOWN_MARK,
        Side::Buy => theme::UP_MARK,
    };
    let bar = inner.with_min_x(inner.right() - length);
    painter.rect_filled(bar, round, color.gamma_multiply(0.13));
    let base = subject
        .store
        .quotes
        .get(subject.symbol)
        .and_then(|q| q.base);
    let rate = base
        .filter(|b| !b.is_zero())
        .and_then(|b| (level.price - b).checked_div(b));
    let y = rect.center().y;
    let inset = rect.shrink2(vec2(8.0, 0.0));
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let room = inset.width() * 0.5;
    let galley = text::fitted_number(ui, &price, theme::semibold, 13.5, 9.0, room);
    let at = pos2(inset.left(), y);
    // The sign of the rate says whether it is above the last close. In their colors twenty
    // prices would be louder than everything else.
    let price = text::put(ui.painter(), at, left, galley, theme::TEXT);
    let room = inset.right() - price.right() - 10.0;
    let galley = text::fitted_number(ui, &volume, theme::regular, 12.5, 9.0, room);
    let at = pos2(inset.right(), y);
    let volume = text::put(ui.painter(), at, right, galley, theme::MUTED);
    if let Some(rate) = rate {
        let galley = text::number(ui, &format::signed_percent(rate), theme::regular(12.0));
        let at = pos2(price.right().max(rect.left() + 74.0) + 8.0, y);
        // The price and how much there is of it are more important.
        if at.x + galley.size().x + 8.0 < volume.left() {
            text::put(ui.painter(), at, left, galley, theme::QUIET);
        }
    }
    if is_current {
        let size = vec2(3.0, inner.height() - 6.0);
        let mark = Align2::LEFT_CENTER.anchor_size(inner.left_center(), size);
        ui.painter().rect_filled(mark, 1.5, theme::TEXT);
    }
    focus_ring(ui, &response, inner.shrink(1.0), 5.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// How much waits on either side.
fn balance(ui: &mut Ui, book: &OrderBook, rect: Rect, y: f32) {
    let sum = |levels: &[Level]| levels.iter().map(|l| l.volume).sum::<Decimal>();
    let (asks, bids) = (sum(&book.asks), sum(&book.bids));
    let whole = asks + bids;
    let Some(share) = asks.checked_div(whole) else {
        return;
    };
    let line = Rect::from_center_size(pos2(rect.center().x, y), vec2(rect.width() - 16.0, 3.0));
    let split = line.left() + line.width() * format::float(share) as f32;
    let painter = ui.painter();
    let round = CornerRadius::from(1.5);
    let left = line.with_max_x((split - 1.0).max(line.left()));
    let right = line.with_min_x((split + 1.0).min(line.right()));
    painter.rect_filled(left, round, theme::DOWN_MARK.gamma_multiply(0.45));
    painter.rect_filled(right, round, theme::UP_MARK.gamma_multiply(0.45));
    let id = ui.id().with("balance");
    let response = ui.interact(line.expand(3.0), id, Sense::hover());
    response.on_hover_text(format!(
        "매도 잔량 {}주 · 매수 잔량 {}주",
        format::count(asks),
        format::count(bids)
    ));
}

// --- The form -----------------------------------------------------------------

fn form(ui: &mut Ui, cx: &mut Cx, state: &mut State, subject: &Subject) {
    let width = ui.available_width();
    let sides = [
        Choice::new(Side::Buy, "매수").fill(theme::UP_FILL),
        Choice::new(Side::Sell, "매도").fill(theme::DOWN_FILL),
    ];
    segmented(ui, &mut state.side, &sides, SIDE, Some(width));
    let mut kind = state.kind(subject);
    let mut kinds = vec![
        Choice::new(Kind::Limit, "지정가"),
        Choice::new(Kind::Market, "시장가"),
    ];
    if subject.has_amounts(state.side) {
        kinds.push(Choice::new(Kind::Amount, "금액($)").named("금액으로 주문"));
    }
    if segmented(ui, &mut kind, &kinds, KIND, Some(width)).changed() {
        state.kind = kind;
    }
    // The price of now is where somebody starts.
    if state.price.is_empty()
        && !ui.memory(|m| m.has_focus(Id::new("order price")))
        && let Some(price) = subject.price
    {
        state.set_price(subject.currency, price);
    }
    let mut is_entered = false;
    match kind {
        Kind::Limit => {
            is_entered |= price_slot(ui, state, subject);
            is_entered |= shares_slot(ui, state);
        }
        Kind::Market => {
            let now = subject.price.map_or(format::UNKNOWN.into(), |p| {
                format!("시장가 · 지금 {}", format::money(subject.currency, p))
            });
            still_slot(ui, "가격", &now);
            is_entered |= shares_slot(ui, state);
        }
        Kind::Amount => {
            is_entered |= dollars_slot(ui, state);
            let bought = format::parse(&state.dollars)
                .zip(subject.price)
                .and_then(|(amount, price)| amount.checked_div(price))
                .filter(|shares| !shares.is_zero());
            let text = bought.map_or("시장가로 살 수 있는 만큼".into(), |shares| {
                format!("시장가 · 약 {}", format::shares(shares.round_dp(4)))
            });
            still_slot(ui, "수량", &text);
        }
    }
    quick(ui, state, subject);
    let draft = state.draft(subject);
    summary(ui, state, subject, draft.as_ref().ok());
    submit(ui, cx, state, subject, draft, is_entered);
}

/// A label and the place for the field that belongs to it.
fn slot(ui: &mut Ui, label: &str) -> Rect {
    const LABEL: f32 = 46.0;
    let size = vec2(ui.available_width(), SLOT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.left_center() + vec2(2.0, 0.0);
    let font = theme::regular(13.0);
    text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::MUTED);
    rect.with_min_x(rect.left() + LABEL)
}

/// What the market decides, at the place where a field would be.
fn still_slot(ui: &mut Ui, label: &str, text: &str) {
    let rect = slot(ui, label);
    let round = CornerRadius::from(theme::RADIUS);
    ui.painter()
        .rect_filled(rect, round, theme::SUNK.gamma_multiply(0.5));
    let galley = text::fitted_number(ui, text, theme::regular, 13.5, 10.0, rect.width() - 24.0);
    let at = rect.right_center() - vec2(12.0, 0.0);
    text::put(ui.painter(), at, Align2::RIGHT_CENTER, galley, theme::MUTED);
}

/// A field for a number with a button on either side. Returns by how many steps it changes
/// and whether Enter was pressed in it.
fn stepper(ui: &mut Ui, id: Id, field: Field, rect: Rect, text: &mut String) -> (f32, bool) {
    const END: f32 = 36.0;
    let mut steps = 0.0;
    if ui.memory(|m| m.has_focus(id)) {
        steps = ui.input_mut(|i| {
            let mut count = |key| i.count_and_consume_key(Modifiers::NONE, key) as f32;
            count(Key::ArrowUp) - count(Key::ArrowDown)
        });
    }
    let name = field.name;
    let field = Field {
        inset: [END, END],
        ..field
    };
    let response = field.put(ui, id, rect, text);
    for (icon, what, way, place) in [
        (
            Icon::Minus,
            "줄이기",
            -1.0,
            rect.with_max_x(rect.left() + END),
        ),
        (
            Icon::Plus,
            "늘리기",
            1.0,
            rect.with_min_x(rect.right() - END),
        ),
    ] {
        let label = format!("{name} {what}");
        let place = Rect::from_center_size(place.center(), Vec2::splat(32.0));
        let button = inside(ui, (id, what), place, Layout::default(), |ui| {
            icon_button(ui, icon, &label, true)
        });
        if button.clicked() {
            steps += way;
        }
    }
    (steps, is_entered(ui, &response))
}

fn is_entered(ui: &Ui, response: &Response) -> bool {
    response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn price_slot(ui: &mut Ui, state: &mut State, subject: &Subject) -> bool {
    let id = Id::new("order price");
    let rect = slot(ui, "가격");
    let had_focus = ui.memory(|m| m.had_focus_last_frame(id));
    let field = Field {
        is_number: true,
        unit: unit(subject.currency),
        ..Field::new("주문 가격", rect.width())
    };
    let (steps, is_entered) = stepper(ui, id, field, rect, &mut state.price);
    let has_focus = ui.memory(|m| m.has_focus(id));
    let value = format::parse(&state.price);
    if steps != 0.0 {
        let value = value.or(subject.price).unwrap_or_default();
        // Going down, the step below a limit between two of them is the smaller one.
        let least = Decimal::new(1, 4);
        let near = if steps < 0.0 { value - least } else { value };
        let step = format::tick(subject.symbol, subject.is_etf, near.max(Decimal::ZERO));
        let moved = value + step * Decimal::from(steps as i64);
        let moved = format::on_tick(subject.symbol, subject.is_etf, moved.max(step));
        state.set_price(subject.currency, moved);
    } else if had_focus && !has_focus {
        // The exchange only takes some prices.
        if let Some(value) = value.filter(|v| !v.is_zero()) {
            let price = format::on_tick(subject.symbol, subject.is_etf, value);
            state.set_price(subject.currency, price);
        }
    }
    is_entered
}

fn unit(currency: Currency) -> &'static str {
    match currency {
        Currency::Krw => "원",
        Currency::Usd => "$",
    }
}

fn shares_slot(ui: &mut Ui, state: &mut State) -> bool {
    let id = Id::new("order shares");
    let rect = slot(ui, "수량");
    let field = Field {
        is_number: true,
        unit: "주",
        hint: "0",
        ..Field::new("주문 수량", rect.width())
    };
    let (steps, is_entered) = stepper(ui, id, field, rect, &mut state.shares);
    if steps != 0.0 {
        let value = format::parse(&state.shares).unwrap_or_default();
        let value = (value + Decimal::from(steps as i64)).max(Decimal::ZERO);
        state.shares = format::quantity(value);
    }
    is_entered
}

fn dollars_slot(ui: &mut Ui, state: &mut State) -> bool {
    let id = Id::new("order dollars");
    let rect = slot(ui, "금액");
    let field = Field {
        is_number: true,
        unit: "$",
        hint: "0.00",
        ..Field::new("주문 금액", rect.width())
    };
    let (steps, is_entered) = stepper(ui, id, field, rect, &mut state.dollars);
    if steps != 0.0 {
        const STEP: i64 = 10;
        let value = format::parse(&state.dollars).unwrap_or_default();
        let value = value + Decimal::from(steps as i64 * STEP);
        state.dollars = format::price(Currency::Usd, value.max(Decimal::ZERO));
    }
    is_entered
}

fn quick(ui: &mut Ui, state: &mut State, subject: &Subject) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), QUICK), Sense::hover());
    let width = (rect.width() - 3.0 * 6.0) / 4.0;
    for (i, percent) in [10, 25, 50, 100].into_iter().enumerate() {
        let left = rect.left() + i as f32 * (width + 6.0);
        let place = Rect::from_min_size(pos2(left, rect.top()), vec2(width, QUICK));
        let text = if percent == 100 {
            "최대".into()
        } else {
            format!("{percent}%")
        };
        let what = match state.side {
            Side::Buy => "주문 가능 금액의",
            Side::Sell => "보유 수량의",
        };
        let name = format!("{what} {text}");
        let button = Button::new(&text).named(&name).small().width(width);
        let salt = ("quick", i);
        let response = inside(ui, salt, place, Layout::default(), |ui| button.show(ui));
        if response.clicked() {
            state.take(subject, percent);
        }
        if percent == 100 && state.side == Side::Buy {
            response.on_hover_text("수수료로 0.3%를 남겨 둡니다.");
        }
    }
}

/// What can be used, and what it takes.
fn summary(ui: &mut Ui, state: &State, subject: &Subject, draft: Option<&OrderDraft>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), SUMMARY), Sense::hover());
    let (first, second) = (rect.top() + 12.0, rect.top() + 35.0);
    let currency = subject.currency;
    let (label, value) = match (state.side, subject.cash(), subject.held) {
        (Side::Buy, Some(cash), _) => ("주문 가능", format::sum(currency, cash)),
        (Side::Sell, _, Some(held)) => {
            let average = format::money(currency, held.average_price);
            let shares = format::shares(held.quantity);
            ("보유", format!("{shares} · 평균 {average}"))
        }
        (Side::Sell, _, None) => ("보유", "없음".into()),
        (Side::Buy, None, _) => ("주문 가능", "계좌 정보를 기다리는 중".into()),
    };
    line(ui, rect, first, label, &value, theme::MUTED, false);
    let amount = draft.and_then(|d| estimate(d, subject.price));
    let is_too_much = state.side == Side::Buy
        && matches!((amount, subject.cash()), (Some(amount), Some(cash)) if amount > cash);
    let value = amount.map_or(format::UNKNOWN.into(), |amount| {
        let own = format::sum(currency, amount);
        let rate = subject.portfolio.and_then(|p| p.usd_krw);
        match rate.and_then(|rate| amount.checked_mul(rate)) {
            Some(won) if currency == Currency::Usd => {
                format!("{own} · {}", format::sum(Currency::Krw, won.round()))
            }
            _ => own,
        }
    });
    let (label, color) = if is_too_much {
        ("가능 금액 초과", theme::CAUTION)
    } else {
        ("예상 금액", theme::TEXT)
    };
    line(ui, rect, second, label, &value, color, true);
}

fn line(ui: &Ui, rect: Rect, y: f32, label: &str, value: &str, color: Color32, is_strong: bool) {
    let at = pos2(rect.left() + 2.0, y);
    let font = theme::regular(13.0);
    let label = text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::MUTED);
    let font = if is_strong {
        theme::semibold
    } else {
        theme::regular
    };
    let room = rect.right() - label.right() - 14.0;
    let galley = text::fitted_number(ui, value, font, 13.5, 10.0, room);
    let at = pos2(rect.right() - 2.0, y);
    text::put(ui.painter(), at, Align2::RIGHT_CENTER, galley, color);
}

fn submit(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    subject: &Subject,
    draft: Result<OrderDraft, String>,
    is_entered: bool,
) {
    let now = ui.input(|i| i.time);
    if state.is_checking && now - state.asked_at > PATIENCE {
        state.is_checking = false;
    }
    let text = match &draft {
        _ if state.is_checking => "확인하는 중".into(),
        Ok(_) => format!("{} 주문 확인", order_name(cx.store.mode, state.side)),
        Err(missing) => missing.clone(),
    };
    let emphasis = match state.side {
        Side::Buy => Emphasis::Buy,
        Side::Sell => Emphasis::Sell,
    };
    let is_ready = draft.is_ok() && !state.is_checking;
    let button = Button::new(&text)
        .named("주문 확인")
        .emphasis(emphasis)
        .enabled(is_ready)
        .large()
        .width(ui.available_width());
    let response = button.show(ui);
    state.button = Some(response.rect);
    let is_wanted = response.clicked() || (is_entered && is_ready);
    if let (Ok(draft), true) = (&draft, is_wanted) {
        cx.act(Act::Check(draft.clone()));
    }
    let session = session(subject.store, subject.symbol.country());
    let is_split = match draft.as_ref().map(|d| d.size) {
        Ok(OrderSize::Amount(_)) => true,
        Ok(OrderSize::Shares(shares)) => !shares.fract().is_zero(),
        Err(_) => state.kind(subject) == Kind::Amount,
    };
    if let (true, Some(session)) = (is_split, session)
        && session != Session::Regular
    {
        let text = format!(
            "금액 주문과 1주 미만 주문은 정규장에서만 접수됩니다. 지금은 {}입니다.",
            session_name(session)
        );
        response.on_hover_text(text);
    }
}

pub(super) fn session(store: &Store, country: Country) -> Option<Session> {
    let hours = store.hours.iter().find(|h| h.country == country)?;
    Some(hours.session)
}

pub(super) fn session_name(session: Session) -> &'static str {
    match session {
        Session::Day => "데이마켓",
        Session::Pre => "프리마켓",
        Session::Regular => "정규장",
        Session::After => "애프터마켓",
        Session::Closed => "장 마감",
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::sample::SampleService;
    use vs_core::{Command, Service};

    use super::*;

    fn store(symbol: &str) -> Store {
        let service = SampleService::new();
        service.send(Command::Open(Symbol::new(symbol)));
        let mut store = Store::default();
        for event in service.poll() {
            store.apply(event);
        }
        store
    }

    #[test]
    fn a_draft_says_what_is_missing() {
        let store = store("AAPL");
        let symbol = Symbol::new("AAPL");
        let subject = Subject::new(&store, &symbol);
        let mut state = State::default();
        assert!(state.draft(&subject).is_err_and(|e| e.contains("가격")));
        state.price = "230.00".into();
        assert!(state.draft(&subject).is_err_and(|e| e.contains("수량")));
        state.shares = "1.5".into();
        assert!(state.draft(&subject).is_err_and(|e| e.contains("금액")));
        state.shares = "2".into();
        let draft = state.draft(&subject).unwrap();
        assert_eq!(draft.size, OrderSize::Shares(dec!(2)));
        assert_eq!(estimate(&draft, None), Some(dec!(460)));
        state.side = Side::Sell;
        state.shares = "13".into();
        assert!(state.draft(&subject).is_err_and(|e| e.contains("보유")));
    }

    #[test]
    fn only_american_stocks_are_bought_for_an_amount() {
        let mut state = State {
            kind: Kind::Amount,
            dollars: "100".into(),
            ..Default::default()
        };
        let store = store("AAPL");
        let (apple, samsung) = (Symbol::new("AAPL"), Symbol::new("005930"));
        let subject = Subject::new(&store, &apple);
        let draft = state.draft(&subject).unwrap();
        assert_eq!(draft.size, OrderSize::Amount(dec!(100)));
        assert_eq!(draft.price, OrderPrice::Market);
        state.side = Side::Sell;
        assert_eq!(state.kind(&subject), Kind::Market);
        state.side = Side::Buy;
        assert_eq!(state.kind(&Subject::new(&store, &samsung)), Kind::Market);
    }

    #[test]
    fn a_share_of_the_money_never_takes_more_than_there_is() {
        let store = store("AAPL");
        let symbol = Symbol::new("AAPL");
        let subject = Subject::new(&store, &symbol);
        let mut state = State {
            price: "231.42".into(),
            ..Default::default()
        };
        state.take(&subject, 100);
        let shares = format::parse(&state.shares).unwrap();
        assert!(shares * dec!(231.42) <= subject.cash().unwrap());
        assert!((shares + Decimal::ONE) * dec!(231.42) > subject.cash().unwrap());
        state.kind = Kind::Amount;
        state.take(&subject, 50);
        assert_eq!(state.dollars, "917.51");
        state.side = Side::Sell;
        state.kind = Kind::Limit;
        state.take(&subject, 50);
        assert_eq!(state.shares, "6");
    }
}
