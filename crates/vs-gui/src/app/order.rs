//! The panel that makes orders: the book, whether to buy or sell, and how much. It only
//! asks for a check. The order itself leaves from the ticket.

use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Id, Key, Layout, Modifiers, Rect, RectAlign, Response,
    Sense, Ui, Vec2, WidgetInfo, WidgetType, lerp, pos2, remap_clamp, vec2,
};
use vs_core::{
    Country, Currency, Decimal, Holding, Level, OrderBook, OrderDraft, OrderPrice, OrderSize,
    Portfolio, Session, Side, Store, Symbol, TradeMode, tr, trf,
};

use super::{Act, Cx, is_cut_off, order_name};
use crate::format::{self, own};
use crate::theme;
use crate::ui::chrome;
use crate::ui::glass::{self, Look};
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::page::{self, Grid};
use crate::ui::text;
use crate::ui::widgets::{
    AROUND_WORD, Button, Choice, Emphasis, Field, Touch, Trend, focus_ring, icon_button,
    paint_change, segmented, tinted_icon_button, words,
};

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
        Some(self.portfolio?.cash?.of(self.currency))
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
            Kind::Limit => OrderPrice::Limit(
                known(&self.price).ok_or(tr!("가격을 입력해 주세요", "Enter a price"))?,
            ),
            Kind::Market | Kind::Amount => OrderPrice::Market,
        };
        if self.side == Side::Sell && subject.held.is_none() {
            return Err(tr!("보유한 수량이 없습니다", "You don't hold any shares").into());
        }
        let size = if kind == Kind::Amount {
            OrderSize::Amount(
                known(&self.dollars).ok_or(tr!("금액을 입력해 주세요", "Enter an amount"))?,
            )
        } else {
            let shares =
                known(&self.shares).ok_or(tr!("수량을 입력해 주세요", "Enter the quantity"))?;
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
            return Err(tr!("보유한 수량보다 많습니다", "More than the shares you hold").into());
        }
        if shares.fract().is_zero() {
            return Ok(());
        }
        match (subject.symbol.country(), self.side, kind) {
            (Country::Us, Side::Sell, Kind::Market) => Ok(()),
            (Country::Us, Side::Sell, _) => Err(tr!(
                "1주 미만은 시장가로 팝니다",
                "Parts of a share sell at market"
            )
            .into()),
            (Country::Us, Side::Buy, _) => Err(tr!(
                "1주 미만은 금액으로 삽니다",
                "Buy parts of a share by amount"
            )
            .into()),
            (Country::Kr, ..) => Err(tr!("1주 단위로 입력해 주세요", "Enter whole shares").into()),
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

/// How high the parts of the panel are, and what is between them. A low window gets smaller
/// ones, so that something of the book is left.
struct Sizes {
    /// Between the edge of the glass and what stands on it.
    top: f32,
    bottom: f32,
    sides: f32,
    kinds: f32,
    slot: f32,
    quick: f32,
    line: f32,
    button: f32,
    /// Between parts that belong together, and between others.
    close: f32,
    apart: f32,
}

impl Sizes {
    fn of(height: f32) -> Self {
        let large = remap_clamp(height, 582.0..=752.0, 0.0..=1.0);
        let size = |least: f32, most: f32| lerp(least..=most, large).round();
        Self {
            top: size(10.0, 14.0),
            bottom: size(16.0, 24.0),
            sides: size(36.0, 42.0),
            kinds: size(22.0, 24.0),
            slot: size(38.0, 44.0),
            quick: size(28.0, 30.0),
            line: size(20.0, 22.0),
            button: size(44.0, 50.0),
            close: size(6.0, 9.0),
            apart: size(10.0, 18.0),
        }
    }

    /// Everything below the book.
    fn form(&self) -> f32 {
        let parts = self.sides + self.kinds + 2.0 * self.slot + self.quick;
        let end = 2.0 * self.line + self.button;
        parts + end + 4.0 * self.close + 2.0 * self.apart
    }
}

/// The sheet lies on the last column of a page, and reaches beyond its edges.
fn place(window: Rect) -> Rect {
    let grid = Grid::of(window);
    let column = grid.span(2..3);
    let around = grid.around();
    let rect = Rect::from_x_y_ranges(
        column.min - around..=column.max + around,
        window.top() + around..=window.bottom() - chrome::COVERED + 4.0,
    );
    rect.with_max_y(rect.bottom().min(rect.top() + tallest()))
}

/// More room than that would only take the form away from the book.
fn tallest() -> f32 {
    let sizes = Sizes::of(f32::INFINITY);
    let book = 2.0 * LEVELS as f32 * ROW + MIDDLE;
    let above = sizes.top + chrome::MODE_LINE + 8.0 + HEADER + 8.0;
    above + book + sizes.apart + sizes.form() + sizes.bottom
}

/// The panel beside the page. What lies below it was captured before.
pub(super) fn panel(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    symbol: Option<&Symbol>,
    window: Rect,
) {
    let is_live = cx.store.mode == TradeMode::Live;
    let rect = place(window);
    let sizes = Sizes::of(rect.height());
    glass::panel(ui.painter(), rect, Look::PANEL);
    let inner = Rect::from_x_y_ranges(
        Grid::of(window).span(2..3),
        rect.top() + sizes.top..=rect.bottom() - sizes.bottom,
    );
    let id = Id::new("order panel");
    inside(ui, id, inner, Layout::default(), |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let top = ui.cursor().min;
        chrome::order_line(ui, is_live);
        ui.add_space(8.0);
        let Some(symbol) = symbol else {
            ui.add_space(8.0);
            let text = tr!(
                "주문할 종목을 먼저 골라 주세요.",
                "Choose a stock to order first."
            );
            if page::empty(ui, text, Some(tr!("종목 찾기", "Find a stock"))) {
                cx.act(Act::Search);
            }
            return;
        };
        let subject = Subject::new(cx.store, symbol);
        let end = Rect::from_min_size(top, vec2(inner.width(), chrome::MODE_LINE));
        whole_book(ui, state, &subject, end, is_live);
        header(ui, cx, &subject);
        ui.add_space(8.0);
        let room = inner.bottom() - ui.cursor().top() - sizes.form() - sizes.apart;
        let size = vec2(ui.available_width(), room.max(0.0));
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        book(ui, state, &subject, place);
        ui.add_space(sizes.apart);
        form(ui, cx, state, &subject, &sizes);
    });
}

const HEADER: f32 = 48.0;
/// As many prices as the broker sends for each side.
const LEVELS: usize = 10;
/// The most that a row of the book is high.
const ROW: f32 = 28.0;
/// Between the two sides of the book.
const MIDDLE: f32 = 12.0;

/// The stock, which a click changes.
fn header(ui: &mut Ui, cx: &mut Cx, subject: &Subject) {
    let size = vec2(ui.available_width(), HEADER);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let lit = rect.expand2(vec2(12.0, 0.0));
    let response = ui.interact(lit, ui.id().with("stock"), Sense::click());
    let name = subject.store.name(subject.symbol);
    response.widget_info(|| {
        let text = trf!(
            "주문할 종목: {name}, 바꾸기",
            "Stock to order: {name}, change"
        );
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(theme::RADIUS);
    ui.painter().rect_filled(lit, round, touch.light());
    let (first, second) = (rect.center().y - 10.0, rect.center().y + 11.0);
    let width = rect.width() * 0.56;
    let font = theme::semibold(17.0);
    let at = pos2(rect.left(), first);
    text::paint_elided(ui, at, width, name, font, theme::text());
    let at = pos2(rect.left(), second);
    let font = theme::regular(13.5);
    let symbol = subject.symbol.as_str();
    let (place, _) = text::paint_elided(ui, at, width - 18.0, symbol, font, theme::muted());
    let at = pos2(place.right() + 12.0, second);
    paint_icon(ui.painter(), at, 12.0, Icon::Search, theme::muted());
    let right = Align2::RIGHT_CENTER;
    if let Some(quote) = subject.store.quotes.get(subject.symbol) {
        let price = format::money(subject.currency, quote.price);
        let room = rect.width() - width - 12.0;
        let galley = text::fitted_number(ui, &price, theme::semibold, 17.0, 11.0, room);
        let at = pos2(rect.right(), first);
        text::put(ui.painter(), at, right, galley, theme::text());
        if let Some(rate) = quote.change_rate() {
            let trend = Trend::of(rate.round_dp(4));
            let text = format::percent_fine(rate.abs());
            let at = pos2(rect.right(), second);
            paint_change(ui, at, right, &text, trend, 13.5);
        }
    }
    focus_ring(ui, &response, lit, theme::RADIUS);
    if response.clicked() {
        cx.act(Act::Search);
    }
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tr!(
            "다른 종목 고르기 (Ctrl+F)",
            "Choose another stock (Ctrl+F)"
        ));
}

// --- The book -----------------------------------------------------------------

/// Both sides with the best prices in the middle. A click takes the price over.
fn book(ui: &mut Ui, state: &mut State, subject: &Subject, rect: Rect) {
    let known = subject.store.books.get(subject.symbol);
    let Some(book) = known.filter(|b| !(b.asks.is_empty() && b.bids.is_empty())) else {
        let text = match known {
            Some(_) => tr!("지금은 호가가 없습니다.", "There is no order book now."),
            None if is_cut_off(subject.store) => {
                tr!("호가를 받지 못했습니다.", "Couldn't get the order book.")
            }
            None => tr!("호가를 기다리고 있습니다.", "Waiting for the order book."),
        };
        inside(ui, "no book", rect, Layout::default(), |ui| {
            page::empty(ui, text, None);
        });
        return;
    };
    let half = (rect.height() - MIDDLE) / 2.0;
    // The height that is easy to hit counts more than how many there are.
    let count = ((half / ROW).round() as usize).clamp(1, LEVELS);
    levels(ui, state, subject, book, rect, count);
}

/// As many prices of each side, from the middle on.
fn levels(
    ui: &mut Ui,
    state: &mut State,
    subject: &Subject,
    book: &OrderBook,
    rect: Rect,
    count: usize,
) {
    let row = ((rect.height() - MIDDLE) / 2.0 / count as f32).min(ROW);
    let (asks, bids) = (book.asks.iter().take(count), book.bids.iter().take(count));
    let most = asks.chain(bids).map(|l| l.volume).max().unwrap_or_default();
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
    if let Some(price) = chosen {
        state.kind = Kind::Limit;
        state.set_price(subject.currency, price);
    }
}

/// Opens all prices that the broker sends, as the panel only has room for the best.
fn whole_book(ui: &mut Ui, state: &mut State, subject: &Subject, line: Rect, is_live: bool) {
    const WIDTH: f32 = 340.0;
    const HEIGHT: f32 = 26.0;
    let Some(book) = subject.store.books.get(subject.symbol) else {
        return;
    };
    let count = book.asks.len().max(book.bids.len()).min(LEVELS);
    if count == 0 {
        return;
    }
    let size = Vec2::splat(theme::CONTROL_HEIGHT - 2.0);
    let inset = if is_live { 2.0 } else { -8.0 };
    let place = Align2::RIGHT_CENTER.anchor_size(line.right_center() - vec2(inset, 0.0), size);
    let color = if is_live {
        theme::on_solid()
    } else {
        theme::muted()
    };
    let button = inside(ui, "whole book", place, Layout::default(), |ui| {
        tinted_icon_button(
            ui,
            Icon::Expand,
            tr!("호가 모두 보기", "Show the whole order book"),
            true,
            color,
        )
    });
    menus::menu(
        &button,
        tr!("모든 호가", "Whole order book"),
        RectAlign::BOTTOM_END,
        |ui| {
            let size = vec2(WIDTH, 2.0 * HEIGHT * count as f32 + MIDDLE + 40.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let inner = rect.shrink2(vec2(14.0, 6.0));
            levels(
                ui,
                state,
                subject,
                book,
                inner.with_max_y(inner.bottom() - 28.0),
                count,
            );
            // How much waits on either side.
            let sum = |levels: &[Level]| levels.iter().map(|l| l.volume).sum::<Decimal>();
            let y = inner.bottom() - 10.0;
            let font = || theme::regular(13.0);
            for (side, levels, x, anchor) in [
                (Side::Sell, &book.asks, inner.left(), Align2::LEFT_CENTER),
                (Side::Buy, &book.bids, inner.right(), Align2::RIGHT_CENTER),
            ] {
                let text = trf!(
                    "{} 잔량 {}주",
                    "{} volume {} shares",
                    format::side(side),
                    format::count(sum(levels))
                );
                text::paint_number(ui, pos2(x, y), anchor, &text, font(), theme::muted());
            }
        },
    );
}

/// The part of a row that the bar of the largest volume takes.
const BAR: f32 = 0.58;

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
        let text = trf!(
            "{} 호가 {price}, 잔량 {volume}주",
            "{} level {price}, {volume} shares",
            format::side(side)
        );
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    let painter = ui.painter();
    let inner = rect.shrink2(vec2(0.0, 1.0));
    let lit = inner.expand2(vec2(8.0, 0.0));
    painter.rect_filled(lit, CornerRadius::from(8.0), touch.light());
    let share = level.volume.checked_div(most).map_or(0.0, format::float) as f32;
    let length = (rect.width() * BAR * share).max(2.0);
    let color = match side {
        Side::Sell => theme::down_mark(),
        Side::Buy => theme::up_mark(),
    };
    let bar = inner.shrink2(vec2(0.0, 1.0));
    let bar = bar.with_min_x(bar.right() - length);
    painter.rect_filled(bar, CornerRadius::from(5.0), color.gamma_multiply(0.14));
    let y = rect.center().y;
    // The price that somebody has paid last.
    if subject.price == Some(level.price) {
        let mark = Rect::from_center_size(pos2(rect.left() - 10.5, y), vec2(3.0, 16.0));
        painter.rect_filled(mark, 1.5, theme::text());
    }
    let quote = subject.store.quotes.get(subject.symbol);
    let base = quote.and_then(|q| q.base);
    let rate = base
        .filter(|b| !b.is_zero())
        .and_then(|b| (level.price - b).checked_div(b));
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let room = rect.width() * (1.0 - BAR) - 8.0;
    let galley = text::fitted_number(ui, &price, theme::semibold, 15.0, 9.0, room);
    let at = pos2(rect.left(), y);
    // The sign of the rate says whether it is above the last close. In their colors twenty
    // prices would be louder than everything else.
    let price = text::put(ui.painter(), at, left, galley, theme::text());
    let end = rect.right() - 8.0;
    let room = end - price.right() - 10.0;
    let galley = text::fitted_number(ui, &volume, theme::regular, 14.0, 10.0, room);
    let volume = text::put(ui.painter(), pos2(end, y), right, galley, theme::text());
    if let Some(rate) = rate {
        let galley = text::number(ui, &format::signed_percent(rate), theme::regular(13.5));
        let at = pos2(price.right().max(rect.left() + 66.0) + 8.0, y);
        // The price and how much there is of it are more important.
        if at.x + galley.size().x + 8.0 < volume.left() {
            text::put(ui.painter(), at, left, galley, theme::muted());
        }
    }
    focus_ring(ui, &response, lit.shrink(1.0), 7.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

// --- The form -----------------------------------------------------------------

fn form(ui: &mut Ui, cx: &mut Cx, state: &mut State, subject: &Subject, sizes: &Sizes) {
    let width = ui.available_width();
    let sides = [
        Choice::new(Side::Buy, tr!("매수", "Buy")).color(theme::up()),
        Choice::new(Side::Sell, tr!("매도", "Sell")).color(theme::down()),
    ];
    segmented(ui, &mut state.side, &sides, sizes.sides);
    ui.add_space(sizes.close);
    let mut kind = state.kind(subject);
    let mut kinds = vec![
        Choice::new(Kind::Limit, tr!("지정가", "Limit")),
        Choice::new(Kind::Market, tr!("시장가", "Market")),
    ];
    if subject.has_amounts(state.side) {
        kinds.push(
            Choice::new(Kind::Amount, tr!("금액", "Amount"))
                .named(tr!("금액으로 주문", "Order by amount")),
        );
    }
    let (line, _) = ui.allocate_exact_size(vec2(width, sizes.kinds), Sense::hover());
    let line = line.with_min_x(line.left() + AROUND_WORD);
    if words(ui, "kind", (line, Align::Min), &mut kind, &kinds) {
        state.kind = kind;
    }
    ui.add_space(sizes.close);
    // The price of now is where somebody starts.
    if state.price.is_empty()
        && !ui.memory(|m| m.has_focus(Id::new("order price")))
        && let Some(price) = subject.price
    {
        state.set_price(subject.currency, price);
    }
    let first = slot(ui, sizes);
    ui.add_space(sizes.close);
    let second = slot(ui, sizes);
    let mut is_entered = false;
    match kind {
        Kind::Limit => {
            is_entered |= price_slot(ui, first, state, subject);
            is_entered |= shares_slot(ui, second, state);
        }
        Kind::Market => {
            let now = subject.price.map_or(format::UNKNOWN.into(), |p| {
                trf!(
                    "시장가 · 지금 {}",
                    "Market · now {}",
                    format::money(subject.currency, p)
                )
            });
            still_slot(ui, first, tr!("가격", "Price"), &now);
            is_entered |= shares_slot(ui, second, state);
        }
        Kind::Amount => {
            is_entered |= dollars_slot(ui, first, state);
            let bought = format::parse(&state.dollars)
                .zip(subject.price)
                .and_then(|(amount, price)| amount.checked_div(price))
                .filter(|shares| !shares.is_zero());
            let text = bought.map_or(
                tr!("시장가로 살 수 있는 만큼", "As many as the market gives").into(),
                |shares| {
                    let shares = own::in_full(|| own::shares(shares.round_dp(4)));
                    trf!("시장가 · 약 {shares}", "Market · about {shares}")
                },
            );
            still_slot(ui, second, tr!("수량", "Shares"), &text);
        }
    }
    ui.add_space(sizes.close);
    quick(ui, state, subject, sizes);
    ui.add_space(sizes.apart);
    let draft = state.draft(subject);
    summary(ui, state, subject, draft.as_ref().ok(), sizes);
    ui.add_space(sizes.apart);
    submit(ui, cx, state, subject, draft, is_entered, sizes);
}

/// The place of a field, with its name in front of the number.
fn slot(ui: &mut Ui, sizes: &Sizes) -> Rect {
    let size = vec2(ui.available_width(), sizes.slot);
    ui.allocate_exact_size(size, Sense::hover()).0
}

const SLOT_INSET: f32 = 14.0;

fn slot_name(ui: &Ui, rect: Rect, name: &str) -> f32 {
    let at = rect.left_center() + vec2(SLOT_INSET, 0.0);
    let font = theme::regular(14.0);
    let place = text::paint(ui, at, Align2::LEFT_CENTER, name, font, theme::muted());
    place.right()
}

/// What the market decides, at the place where a field would be.
fn still_slot(ui: &mut Ui, rect: Rect, name: &str, text: &str) {
    let round = CornerRadius::from(theme::RADIUS);
    let fill = theme::well().gamma_multiply(0.55);
    ui.painter().rect_filled(rect, round, fill);
    let end = slot_name(ui, rect, name);
    let room = rect.right() - SLOT_INSET - end - 12.0;
    let galley = text::fitted_number(ui, text, theme::regular, 14.0, 10.0, room);
    let at = rect.right_center() - vec2(SLOT_INSET, 0.0);
    text::put(
        ui.painter(),
        at,
        Align2::RIGHT_CENTER,
        galley,
        theme::muted(),
    );
}

/// A field for a number with a button on either side of it. Returns by how many steps it
/// changes and whether Enter was pressed in it.
fn stepper(
    ui: &mut Ui,
    id: Id,
    name: &str,
    field: Field,
    rect: Rect,
    text: &mut String,
) -> (f32, bool) {
    /// What a button takes.
    const END: f32 = 38.0;
    /// The longest number.
    const NUMBER: f32 = 112.0;
    let mut steps = 0.0;
    if ui.memory(|m| m.has_focus(id)) {
        steps = ui.input_mut(|i| {
            let mut count = |key| i.count_and_consume_key(Modifiers::NONE, key) as f32;
            count(Key::ArrowUp) - count(Key::ArrowDown)
        });
    }
    let what = field.name;
    let minus = rect.right() - 2.0 * END - NUMBER;
    let field = Field {
        inset: [minus + END - rect.left(), END],
        ..field
    };
    let response = field.put(ui, id, rect, text);
    slot_name(ui, rect, name);
    let areas = [minus..=minus + END, rect.right() - END..=rect.right()];
    for (area, (icon, way, turn)) in areas.into_iter().zip([
        (Icon::Minus, tr!("줄이기", "down"), -1.0),
        (Icon::Plus, tr!("늘리기", "up"), 1.0),
    ]) {
        let label = format!("{what} {way}");
        let center = Rect::from_x_y_ranges(area, rect.y_range()).center();
        let place = Rect::from_center_size(center, Vec2::splat(32.0));
        let button = inside(ui, (id, way), place, Layout::default(), |ui| {
            icon_button(ui, icon, &label, true)
        });
        if button.clicked() {
            steps += turn;
        }
    }
    (steps, is_entered(ui, &response))
}

fn is_entered(ui: &Ui, response: &Response) -> bool {
    response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn price_slot(ui: &mut Ui, rect: Rect, state: &mut State, subject: &Subject) -> bool {
    let id = Id::new("order price");
    let had_focus = ui.memory(|m| m.had_focus_last_frame(id));
    let field = Field {
        is_number: true,
        unit: unit(subject.currency),
        ..Field::new(tr!("주문 가격", "Order price"), rect.width())
    };
    let (steps, is_entered) = stepper(ui, id, tr!("가격", "Price"), field, rect, &mut state.price);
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
        Currency::Krw => tr!("원", "₩"),
        Currency::Usd => "$",
    }
}

fn shares_slot(ui: &mut Ui, rect: Rect, state: &mut State) -> bool {
    let id = Id::new("order shares");
    let field = Field {
        is_number: true,
        unit: tr!("주", "sh"),
        hint: "0",
        ..Field::new(tr!("주문 수량", "Order quantity"), rect.width())
    };
    let (steps, is_entered) = stepper(
        ui,
        id,
        tr!("수량", "Quantity"),
        field,
        rect,
        &mut state.shares,
    );
    if steps != 0.0 {
        let value = format::parse(&state.shares).unwrap_or_default();
        let value = (value + Decimal::from(steps as i64)).max(Decimal::ZERO);
        state.shares = format::quantity(value);
    }
    is_entered
}

fn dollars_slot(ui: &mut Ui, rect: Rect, state: &mut State) -> bool {
    let id = Id::new("order dollars");
    let field = Field {
        is_number: true,
        unit: "$",
        hint: "0.00",
        ..Field::new(tr!("주문 금액", "Order amount"), rect.width())
    };
    let (steps, is_entered) = stepper(
        ui,
        id,
        tr!("금액", "Amount"),
        field,
        rect,
        &mut state.dollars,
    );
    if steps != 0.0 {
        const STEP: i64 = 10;
        let value = format::parse(&state.dollars).unwrap_or_default();
        let value = value + Decimal::from(steps as i64 * STEP);
        state.dollars = format::price(Currency::Usd, value.max(Decimal::ZERO));
    }
    is_entered
}

fn quick(ui: &mut Ui, state: &mut State, subject: &Subject, sizes: &Sizes) {
    const SPACE: f32 = 8.0;
    let size = vec2(ui.available_width(), sizes.quick);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (rect.width() - 3.0 * SPACE) / 4.0;
    for (i, percent) in [10, 25, 50, 100].into_iter().enumerate() {
        let left = rect.left() + i as f32 * (width + SPACE);
        let place = Rect::from_min_size(pos2(left, rect.top()), vec2(width, sizes.quick));
        let text = if percent == 100 {
            tr!("최대", "Max").into()
        } else {
            format!("{percent}%")
        };
        let what = match state.side {
            Side::Buy => tr!("주문 가능 금액의", "of the buying power"),
            Side::Sell => tr!("보유 수량의", "of the shares you hold"),
        };
        let name = trf!("{what} {text}", "{text} {what}");
        let button = Button::new(&text).named(&name).small();
        let button = button.height(sizes.quick).width(width);
        let salt = ("quick", i);
        let response = inside(ui, salt, place, Layout::default(), |ui| button.show(ui));
        if response.clicked() {
            state.take(subject, percent);
        }
        if percent == 100 && state.side == Side::Buy {
            response.on_hover_text(tr!(
                "수수료로 0.3%를 남겨 둡니다.",
                "Leaves 0.3% for the fee."
            ));
        }
    }
}

/// What can be used, and what it takes.
fn summary(
    ui: &mut Ui,
    state: &State,
    subject: &Subject,
    draft: Option<&OrderDraft>,
    sizes: &Sizes,
) {
    let size = vec2(ui.available_width(), 2.0 * sizes.line);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let (first, second) = (rect.top() + 0.5 * sizes.line, rect.top() + 1.5 * sizes.line);
    let currency = subject.currency;
    let (label, value) = match (state.side, subject.cash(), subject.held) {
        (Side::Buy, Some(cash), _) => (tr!("주문 가능", "Buying power"), own::sum(currency, cash)),
        (Side::Sell, _, Some(held)) => {
            let text = own::text(|| {
                let average = own::price(currency, held.average_price);
                trf!(
                    "{} · 평균 {average}",
                    "{} · average {average}",
                    own::shares(held.quantity)
                )
            });
            (tr!("보유", "Holding"), text)
        }
        (Side::Sell, _, None) => (tr!("보유", "Holding"), tr!("없음", "None").into()),
        (Side::Buy, None, _) if subject.portfolio.is_some() || is_cut_off(subject.store) => (
            tr!("주문 가능", "Buying power"),
            tr!("알 수 없음", "Unknown").into(),
        ),
        (Side::Buy, None, _) => (
            tr!("주문 가능", "Buying power"),
            tr!("계좌 정보를 기다리는 중", "Waiting for the account").into(),
        ),
    };
    line(ui, rect, first, label, &value, false);
    let amount = draft.and_then(|d| estimate(d, subject.price));
    let is_too_much = state.side == Side::Buy
        && matches!((amount, subject.cash()), (Some(amount), Some(cash)) if amount > cash);
    // What is being typed can always be read.
    let value = own::in_full(|| {
        let Some(amount) = amount else {
            return format::UNKNOWN.into();
        };
        let text = own::sum(currency, amount);
        let rate = subject.portfolio.and_then(|p| p.usd_krw);
        match rate.and_then(|rate| amount.checked_mul(rate)) {
            Some(won) if currency == Currency::Usd => {
                format!("{text} · {}", own::sum(Currency::Krw, won.round()))
            }
            _ => text,
        }
    });
    if is_too_much {
        let mark = pos2(rect.left() + 7.0, second);
        paint_icon(ui.painter(), mark, 14.0, Icon::Warning, theme::text());
        let rect = rect.with_min_x(rect.left() + 20.0);
        line(
            ui,
            rect,
            second,
            tr!("가능 금액 초과", "Over buying power"),
            &value,
            true,
        );
    } else {
        line(
            ui,
            rect,
            second,
            tr!("예상 금액", "Estimated amount"),
            &value,
            true,
        );
    }
}

fn line(ui: &Ui, rect: Rect, y: f32, label: &str, value: &str, is_strong: bool) {
    let at = pos2(rect.left(), y);
    let font = theme::regular(14.0);
    let label = text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::muted());
    let font = if is_strong {
        theme::semibold
    } else {
        theme::regular
    };
    let room = rect.right() - label.right() - 14.0;
    let galley = text::fitted_number(ui, value, font, 14.0, 10.0, room);
    let at = pos2(rect.right(), y);
    text::put(
        ui.painter(),
        at,
        Align2::RIGHT_CENTER,
        galley,
        theme::text(),
    );
}

fn submit(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    subject: &Subject,
    draft: Result<OrderDraft, String>,
    is_entered: bool,
    sizes: &Sizes,
) {
    let now = ui.input(|i| i.time);
    if state.is_checking && now - state.asked_at > PATIENCE {
        state.is_checking = false;
    }
    let text = match &draft {
        _ if state.is_checking => tr!("확인하는 중", "Checking").into(),
        Ok(_) => trf!(
            "{} 주문 확인",
            "Review {} order",
            order_name(cx.store.mode, state.side).to_lowercase()
        ),
        Err(missing) => missing.clone(),
    };
    let emphasis = match state.side {
        Side::Buy => Emphasis::Buy,
        Side::Sell => Emphasis::Sell,
    };
    let is_ready = draft.is_ok() && !state.is_checking;
    let button = Button::new(&text)
        .named(tr!("주문 확인", "Review order"))
        .emphasis(emphasis)
        .enabled(is_ready)
        .large()
        .height(sizes.button)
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
        let text = trf!(
            "금액 주문과 1주 미만 주문은 정규장에서만 접수됩니다. 지금은 {}입니다.",
            "Orders for an amount or part of a share are only accepted in the \
                 regular session. Current session: {}.",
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
        Session::Day => tr!("데이마켓", "Day market"),
        Session::Pre => tr!("프리마켓", "Pre-market"),
        Session::Regular => tr!("정규장", "Regular"),
        Session::After => tr!("애프터마켓", "After-hours"),
        Session::Closed => tr!("장 마감", "Closed"),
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
