//! Trading with made-up money. Where it isn't clear what would have happened at the
//! exchange, the worse is assumed, as a result that is too good would mislead.

use std::collections::HashMap;

use chrono::NaiveDate;
use rust_decimal::{Decimal, RoundingStrategy, dec};
use serde::{Deserialize, Serialize};
use vs_core::{
    Country, Currency, Level, Money, Order, OrderBook, OrderDraft, OrderPrice, OrderSize,
    OrderState, Origin, Portfolio, Quote, Rule, RuleDraft, Side, Stock, Symbol, Time, TradeMode,
    sample, tr,
};

use crate::check::fee;
use crate::hours::trading_date;
use crate::ticks::Scale;

/// What a new ledger starts with.
const START: Money = Money {
    krw: dec!(10_000_000),
    usd: dec!(10_000),
};
const KEEP_ORDERS: usize = 300;
/// What the state takes from sales of Korean stocks, but not of funds.
const SALES_TAX: Decimal = dec!(0.002);

/// What the broker and the state take of an amount.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Costs {
    pub commission: Decimal,
    pub sales_tax: Decimal,
}

impl Costs {
    fn share(self, side: Side) -> Decimal {
        match side {
            Side::Buy => self.commission,
            Side::Sell => self.commission + self.sales_tax,
        }
    }
}

/// What the market offers for a stock at the moment.
pub struct Offer<'a> {
    /// Of the last trade, and when it was.
    pub price: Decimal,
    pub at: Time,
    /// Only if it isn't old.
    pub book: Option<&'a OrderBook>,
    pub scale: Scale,
}

impl Offer<'_> {
    /// The levels an order of this side would meet, best first.
    fn levels(&self, side: Side) -> Vec<Level> {
        let Some(book) = self.book else {
            return Vec::new();
        };
        // After a newer trade, whatever was better than its price is gone.
        let is_behind = book.at.is_none_or(|at| at < self.at);
        let price = |level: &Level| match side {
            _ if !is_behind => level.price,
            Side::Buy => level.price.max(self.price),
            Side::Sell => level.price.min(self.price),
        };
        let levels = match side {
            Side::Buy => &book.asks,
            Side::Sell => &book.bids,
        };
        let level = |level: &Level| Level {
            price: price(level),
            volume: level.volume,
        };
        levels.iter().map(level).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub symbol: Symbol,
    pub name: String,
    pub quantity: Decimal,
    /// What a share cost on average, without fees.
    pub average: Decimal,
    /// The last price seen, for when there is no quote yet.
    pub last: Decimal,
}

/// A change of an order that is worth telling.
#[derive(Clone, Debug, PartialEq)]
pub struct Fill {
    pub id: String,
    pub symbol: Symbol,
    pub name: String,
    pub side: Side,
    pub shares: Decimal,
    pub price: Decimal,
    pub currency: Currency,
    pub rule: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    cash: Money,
    positions: Vec<Position>,
    /// Newest first.
    pub orders: Vec<Order>,
    /// Newest first.
    pub rules: Vec<Rule>,
    /// On which trading day a daily rule was looked at last.
    #[serde(default)]
    pub looked: HashMap<String, NaiveDate>,
    next: u64,
    /// What the broker takes from the user, as soon as it is known.
    #[serde(skip)]
    pub commissions: HashMap<Country, Decimal>,
}

impl Ledger {
    pub fn new() -> Self {
        Self {
            cash: START,
            positions: Vec::new(),
            orders: Vec::new(),
            rules: Vec::new(),
            looked: HashMap::new(),
            next: 1,
            commissions: HashMap::new(),
        }
    }

    /// What the samples show: some holdings, orders and rules.
    pub fn sample() -> Self {
        let portfolio = sample::portfolio(&HashMap::new());
        let position = |h: vs_core::Holding| Position {
            symbol: h.symbol,
            name: h.name,
            quantity: h.quantity,
            average: h.average_price,
            last: h.price,
        };
        let mut ledger = Self {
            cash: Money::default(),
            positions: portfolio.holdings.into_iter().map(position).collect(),
            orders: sample::orders(),
            rules: sample::rules(),
            next: 100,
            ..Self::new()
        };
        // What the samples call cash is what their open orders leave of it.
        let left = portfolio.cash.unwrap_or_default();
        ledger.cash = Money {
            krw: left.krw - ledger.available(Currency::Krw),
            usd: left.usd - ledger.available(Currency::Usd),
        };
        ledger
    }

    pub fn costs(&self, scale: Scale) -> Costs {
        let usual = match scale.country {
            Country::Kr => dec!(0.00015),
            Country::Us => dec!(0.001),
        };
        let known = self.commissions.get(&scale.country).copied();
        Costs {
            commission: known.unwrap_or(usual),
            sales_tax: match scale.country {
                Country::Kr if !scale.is_etf => SALES_TAX,
                _ => Decimal::ZERO,
            },
        }
    }

    /// New money, and no holdings or orders. Rules stay, but have to be started again.
    pub fn reset(&mut self) {
        *self = Self {
            rules: std::mem::take(&mut self.rules),
            commissions: std::mem::take(&mut self.commissions),
            next: self.next,
            ..Self::new()
        };
    }

    pub fn next_id(&mut self, kind: char) -> String {
        self.next += 1;
        format!("{kind}-{}", self.next)
    }

    /// All stocks that something depends on here.
    pub fn symbols(&self) -> impl Iterator<Item = &Symbol> {
        let open = self.orders.iter().filter(|o| o.state.is_open());
        let rules = self.rules.iter();
        let rules = rules.filter(|r| r.state == vs_core::RuleState::Watching);
        let positions = self.positions.iter().map(|p| &p.symbol);
        positions
            .chain(open.map(|o| &o.symbol))
            .chain(rules.map(|r| &r.draft.symbol))
    }

    pub fn held_symbols(&self) -> impl Iterator<Item = &Symbol> {
        self.positions.iter().map(|p| &p.symbol)
    }

    /// The most that a purchase can cost, with the fee.
    fn cost(&self, price: OrderPrice, size: OrderSize, offer: &Offer) -> Decimal {
        let amount = match (price, size) {
            (OrderPrice::Limit(limit), OrderSize::Shares(shares)) => shares * limit,
            _ => taken(Side::Buy, price, size, offer).1,
        };
        let commission = self.costs(offer.scale).commission;
        amount + fee(amount, commission, offer.scale.country.currency())
    }

    /// For how many whole shares the order of a rule can be, with what there is.
    pub fn possible(&self, draft: &RuleDraft, offer: &Offer) -> Decimal {
        let mut shares = draft.quantity;
        if draft.side == Side::Sell {
            return shares.min(self.sellable(&draft.symbol)).floor();
        }
        let cash = self.available(offer.scale.country.currency());
        while shares > Decimal::ZERO {
            let cost = self.cost(draft.price, OrderSize::Shares(shares), offer);
            if cost <= cash {
                break;
            }
            // Fees are rounded, so it can still be one too many.
            shares = (shares * cash / cost).floor().min(shares - Decimal::ONE);
        }
        shares.max(Decimal::ZERO)
    }

    /// Why an order wasn't taken, if it wasn't.
    pub fn refusal(&self, id: &str) -> Option<String> {
        let order = self.orders.iter().find(|o| o.id == id)?;
        let is_refused = order.state == OrderState::Rejected;
        is_refused.then(|| order.note.clone().unwrap_or_default())
    }

    /// Cash that no open order needs.
    pub fn available(&self, currency: Currency) -> Decimal {
        let cash = self.cash.of(currency);
        let open = self.orders.iter();
        let open = open.filter(|o| o.state.is_open() && o.side == Side::Buy);
        let needed = |o: &Order| {
            let OrderPrice::Limit(price) = o.price else {
                return Decimal::ZERO;
            };
            let scale = Scale {
                country: o.symbol.country(),
                is_etf: false,
            };
            let amount = left(o) * price;
            amount + fee(amount, self.costs(scale).commission, o.currency)
        };
        let open = open.filter(|o| o.currency == currency);
        cash - open.map(needed).sum::<Decimal>()
    }

    /// Shares that no open order sells.
    pub fn sellable(&self, symbol: &Symbol) -> Decimal {
        let open = self.orders.iter();
        let open = open.filter(|o| o.state.is_open() && o.side == Side::Sell);
        let promised: Decimal = open.filter(|o| o.symbol == *symbol).map(left).sum();
        self.held(symbol) - promised
    }

    pub fn held(&self, symbol: &Symbol) -> Decimal {
        let position = self.positions.iter().find(|p| p.symbol == *symbol);
        position.map_or(Decimal::ZERO, |p| p.quantity)
    }

    pub fn has_open(&self, symbol: &Symbol, side: Side) -> bool {
        let is_it = |o: &Order| o.state.is_open() && o.symbol == *symbol && o.side == side;
        self.orders.iter().any(is_it)
    }

    /// Takes an order that has passed the checks. What the market offers for it is filled at
    /// once.
    pub fn place(
        &mut self,
        draft: &OrderDraft,
        name: &str,
        rule: Option<&str>,
        now: Time,
        offer: &Offer,
    ) -> (String, Option<Fill>) {
        let id = self.next_id('p');
        let mut order = Order {
            id: id.clone(),
            mode: TradeMode::Paper,
            symbol: draft.symbol.clone(),
            name: name.into(),
            side: draft.side,
            price: draft.price,
            size: draft.size,
            currency: draft.symbol.country().currency(),
            state: OrderState::Pending,
            filled: Decimal::ZERO,
            average_fill: None,
            at: now,
            rule: rule.map(Into::into),
            note: None,
        };
        let (shares, amount) = taken(draft.side, draft.price, draft.size, offer);
        let is_enough = match (draft.side, draft.size) {
            (Side::Buy, size) => {
                self.cost(draft.price, size, offer) <= self.available(order.currency)
            }
            // Also those that have to wait for their price.
            (Side::Sell, OrderSize::Shares(size)) => size <= self.sellable(&order.symbol),
            (Side::Sell, OrderSize::Amount(_)) => shares <= self.sellable(&order.symbol),
        };
        let why = if !is_enough {
            Some(tr!(
                "가격이 움직여 가진 돈이나 수량을 넘었습니다.",
                "The price has moved, and the order is now for more than the cash or \
                 shares available."
            ))
        } else if shares.is_zero() && draft.price == OrderPrice::Market {
            Some(tr!(
                "금액이 너무 작아 살 수 있는 수량이 없습니다.",
                "The amount is too small to buy any shares."
            ))
        } else {
            None
        };
        if let Some(why) = why {
            order.state = OrderState::Rejected;
            order.note = Some(why.into());
            self.orders.insert(0, order);
            return (id, None);
        }
        let fill = self.fill(&mut order, shares, amount, offer);
        self.orders.insert(0, order);
        self.forget();
        (id, fill)
    }

    /// Looks whether a new price fills orders that wait for theirs.
    pub fn work(&mut self, symbol: &Symbol, offer: &Offer) -> Vec<Fill> {
        let mut fills = Vec::new();
        for i in 0..self.orders.len() {
            let order = &self.orders[i];
            let is_waiting = order.state.is_open() && order.symbol == *symbol;
            // An older trade says nothing about this order.
            if !is_waiting || offer.at < order.at {
                continue;
            }
            let OrderPrice::Limit(limit) = order.price else {
                continue;
            };
            let shares = left(order);
            // Somebody else may have been first at exactly this price.
            let is_passed = match order.side {
                Side::Buy => offer.price < limit,
                Side::Sell => offer.price > limit,
            };
            let met = offer.levels(order.side).into_iter();
            let met = met.filter(|level| reaches(order.side, level.price, limit));
            if is_passed || met.map(|level| level.volume).sum::<Decimal>() >= shares {
                let mut order = order.clone();
                fills.extend(self.fill(&mut order, shares, shares * limit, offer));
                self.orders[i] = order;
            }
        }
        fills
    }

    fn fill(
        &mut self,
        order: &mut Order,
        shares: Decimal,
        amount: Decimal,
        offer: &Offer,
    ) -> Option<Fill> {
        if shares <= Decimal::ZERO {
            return None;
        }
        let price = amount / shares;
        let share = self.costs(offer.scale).share(order.side);
        let cost = fee(amount, share, order.currency);
        let cash = match order.currency {
            Currency::Krw => &mut self.cash.krw,
            Currency::Usd => &mut self.cash.usd,
        };
        *cash += match order.side {
            Side::Buy => -amount - cost,
            Side::Sell => amount - cost,
        };
        let at = self
            .positions
            .iter()
            .position(|p| p.symbol == order.symbol)
            .unwrap_or_else(|| {
                self.positions.push(Position {
                    symbol: order.symbol.clone(),
                    name: order.name.clone(),
                    quantity: Decimal::ZERO,
                    average: Decimal::ZERO,
                    last: offer.price,
                });
                self.positions.len() - 1
            });
        let position = &mut self.positions[at];
        match order.side {
            Side::Buy => {
                let paid = position.quantity * position.average + amount;
                position.quantity += shares;
                position.average = (paid / position.quantity).round_dp(6);
            }
            Side::Sell => position.quantity -= shares,
        }
        if position.quantity <= Decimal::ZERO {
            self.positions.remove(at);
        }
        let before = order.filled * order.average_fill.unwrap_or_default();
        order.filled += shares;
        order.average_fill = Some(((before + amount) / order.filled).round_dp(6));
        order.state = match order.size {
            OrderSize::Shares(size) if order.filled < size => OrderState::Partial,
            _ => OrderState::Filled,
        };
        Some(Fill {
            id: order.id.clone(),
            symbol: order.symbol.clone(),
            name: order.name.clone(),
            side: order.side,
            shares,
            price: price.round_dp(4),
            currency: order.currency,
            rule: order.rule.clone(),
        })
    }

    pub fn cancel(&mut self, id: &str) -> Result<(), &'static str> {
        let order = self.orders.iter_mut().find(|o| o.id == id);
        let order = order.ok_or(tr!(
            "없는 모의 주문입니다.",
            "There is no such paper order."
        ))?;
        if !order.state.is_open() {
            return Err(tr!(
                "이미 끝난 모의 주문입니다.",
                "This paper order is already over."
            ));
        }
        order.state = OrderState::Canceled;
        Ok(())
    }

    /// Orders are for one trading day, as at the broker.
    pub fn expire(&mut self, now: Time) -> bool {
        let mut is_changed = false;
        for order in self.orders.iter_mut().filter(|o| o.state.is_open()) {
            let country = order.symbol.country();
            if trading_date(country, order.at) < trading_date(country, now) {
                order.state = OrderState::Canceled;
                order.note = Some(
                    tr!(
                        "당일 주문이어서 장이 끝나며 취소되었습니다.",
                        "Canceled at the end of the session, as orders are for one day."
                    )
                    .into(),
                );
                is_changed = true;
            }
        }
        is_changed
    }

    /// Remembers the price for the next start.
    pub fn see(&mut self, symbol: &Symbol, price: Decimal) {
        if let Some(position) = self.positions.iter_mut().find(|p| p.symbol == *symbol) {
            position.last = price;
        }
    }

    fn forget(&mut self) {
        let mut over = 0;
        self.orders.retain(|o| {
            over += usize::from(!o.state.is_open());
            o.state.is_open() || over <= KEEP_ORDERS
        });
    }

    pub fn portfolio(
        &self,
        quotes: &HashMap<Symbol, Quote>,
        usd_krw: Option<Decimal>,
        origin: Origin,
    ) -> Portfolio {
        let holding = |p: &Position| {
            let stock = Stock {
                symbol: p.symbol.clone(),
                name: p.name.clone(),
                market: String::new(),
                currency: p.symbol.country().currency(),
                shares_outstanding: None,
                is_etf: false,
            };
            let old = Quote {
                symbol: p.symbol.clone(),
                price: p.last,
                base: None,
                volume: None,
                turnover: None,
                at: None,
                origin,
            };
            let quote = quotes.get(&p.symbol).unwrap_or(&old);
            sample::holding(&stock, quote, p.quantity, p.average)
        };
        sample::total(
            TradeMode::Paper,
            self.positions.iter().map(holding).collect(),
            Money {
                krw: self.available(Currency::Krw),
                usd: self.available(Currency::Usd),
            },
            usd_krw,
            origin,
        )
    }
}

fn left(order: &Order) -> Decimal {
    match order.size {
        OrderSize::Shares(size) => (size - order.filled).max(Decimal::ZERO),
        OrderSize::Amount(_) => Decimal::ZERO,
    }
}

fn reaches(side: Side, price: Decimal, limit: Decimal) -> bool {
    match side {
        Side::Buy => price <= limit,
        Side::Sell => price >= limit,
    }
}

/// How many shares a new order gets at once, and for how much in total.
fn taken(side: Side, price: OrderPrice, size: OrderSize, offer: &Offer) -> (Decimal, Decimal) {
    let limit = match price {
        OrderPrice::Limit(limit) => Some(limit),
        OrderPrice::Market => None,
    };
    // After what the book shows, or without one, it costs a step more.
    let levels = offer.levels(side);
    let last = levels.last().map_or(offer.price, |l| l.price);
    let rest = Level {
        price: offer.scale.worse(side, last),
        volume: Decimal::MAX,
    };
    let is_open_end = limit.is_none() || levels.is_empty();
    let all = levels.iter().chain(is_open_end.then_some(&rest));
    let met = all.filter(|l| limit.is_none_or(|limit| reaches(side, l.price, limit)));
    let (mut shares, mut amount) = (Decimal::ZERO, Decimal::ZERO);
    for level in met {
        let part = match size {
            OrderSize::Shares(size) => (size - shares).min(level.volume),
            OrderSize::Amount(size) => {
                let part = (size - amount) / level.price;
                let part = part.round_dp_with_strategy(6, RoundingStrategy::ToZero);
                part.min(level.volume)
            }
        };
        if part <= Decimal::ZERO {
            break;
        }
        shares += part;
        amount += part * level.price;
    }
    (shares, amount)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hours::tests::at;

    const TEN: &str = "2026-07-02T22:40:00+09:00";

    fn book(asks: &[(Decimal, i64)], bids: &[(Decimal, i64)]) -> OrderBook {
        let levels = |all: &[(Decimal, i64)]| {
            let level = |(price, volume): &(Decimal, i64)| Level {
                price: *price,
                volume: Decimal::from(*volume),
            };
            all.iter().map(level).collect()
        };
        OrderBook {
            symbol: Symbol::new("AAPL"),
            asks: levels(asks),
            bids: levels(bids),
            at: Some(at(TEN)),
            origin: Origin::Live,
        }
    }

    fn offer<'a>(symbol: &str, price: Decimal, book: Option<&'a OrderBook>) -> Offer<'a> {
        let country = Symbol::new(symbol).country();
        Offer {
            price,
            at: at(TEN),
            book,
            scale: Scale {
                country,
                is_etf: false,
            },
        }
    }

    fn draft(symbol: &str, side: Side, price: OrderPrice, size: OrderSize) -> OrderDraft {
        OrderDraft {
            symbol: Symbol::new(symbol),
            side,
            price,
            size,
        }
    }

    fn place(ledger: &mut Ledger, draft: &OrderDraft, offer: &Offer) -> Order {
        ledger.place(draft, "종목", None, at(TEN), offer);
        ledger.orders[0].clone()
    }

    const MARKET: OrderPrice = OrderPrice::Market;

    fn shares(count: i64) -> OrderSize {
        OrderSize::Shares(count.into())
    }

    fn limit(price: Decimal) -> OrderPrice {
        OrderPrice::Limit(price)
    }

    #[test]
    fn a_book_that_is_older_than_the_last_trade_isnt_trusted() {
        let mut old = book(&[(dec!(200), 9)], &[(dec!(199), 9)]);
        let buy = draft("AAPL", Side::Buy, MARKET, shares(1));
        let sell = draft("AAPL", Side::Sell, MARKET, shares(1));
        for (when, price, paid) in [
            // The price has jumped since.
            ("2026-07-02T22:39:59+09:00", dec!(210), dec!(210)),
            ("2026-07-02T22:39:59+09:00", dec!(190), dec!(200)),
            // The last trade was long ago, and the book is what counts.
            ("2026-07-02T22:40:01+09:00", dec!(210), dec!(200)),
        ] {
            old.at = Some(at(when));
            let order = place(&mut Ledger::new(), &buy, &offer("AAPL", price, Some(&old)));
            assert_eq!(order.average_fill, Some(paid), "{when} {price}");
        }
        let mut ledger = Ledger::new();
        place(&mut ledger, &buy, &offer("AAPL", dec!(199), None));
        old.at = Some(at("2026-07-02T22:39:59+09:00"));
        let order = place(&mut ledger, &sell, &offer("AAPL", dec!(180), Some(&old)));
        assert_eq!(order.average_fill, Some(dec!(180)));
        // One that waits isn't filled by offers that are gone.
        let wait = draft("AAPL", Side::Buy, limit(dec!(195)), shares(1));
        place(&mut ledger, &wait, &offer("AAPL", dec!(210), None));
        let mut gone = book(&[(dec!(190), 9)], &[]);
        gone.at = None;
        let symbol = Symbol::new("AAPL");
        let fills = ledger.work(&symbol, &offer("AAPL", dec!(210), Some(&gone)));
        assert!(fills.is_empty(), "{fills:?}");
    }

    #[test]
    fn a_market_order_eats_through_the_book_and_pays_a_fee() {
        let mut ledger = Ledger::new();
        let book = book(&[(dec!(200), 2), (dec!(200.10), 1)], &[]);
        let order = place(
            &mut ledger,
            &draft("AAPL", Side::Buy, MARKET, shares(4)),
            &offer("AAPL", dec!(199), Some(&book)),
        );
        // 2 at 200, 1 at 200.10 and the rest a step above that.
        assert_eq!(order.state, OrderState::Filled);
        let amount = dec!(400) + dec!(200.10) + dec!(200.11);
        assert_eq!(order.average_fill, Some(amount / dec!(4)));
        let paid = amount + dec!(0.81);
        assert_eq!(ledger.available(Currency::Usd), dec!(10_000) - paid);
        assert_eq!(ledger.available(Currency::Krw), dec!(10_000_000));
        assert_eq!(ledger.held(&Symbol::new("AAPL")), dec!(4));
    }

    #[test]
    fn without_a_book_a_market_order_costs_a_step_more() {
        let mut ledger = Ledger::new();
        let buy = draft("005930", Side::Buy, MARKET, shares(10));
        let order = place(&mut ledger, &buy, &offer("005930", dec!(70_000), None));
        assert_eq!(order.average_fill, Some(dec!(70_100)));
        // 701,000 and a commission of 105.15, rounded up.
        assert_eq!(ledger.available(Currency::Krw), dec!(9_298_894));
        let sell = draft("005930", Side::Sell, MARKET, shares(10));
        let order = place(&mut ledger, &sell, &offer("005930", dec!(70_000), None));
        assert_eq!(order.average_fill, Some(dec!(69_900)));
        // 699,000 without 0.215 % of it, which are 1,502.85.
        assert_eq!(ledger.available(Currency::Krw), dec!(9_996_391));
        assert_eq!(ledger.held(&Symbol::new("005930")), dec!(0));
    }

    #[test]
    fn an_amount_of_dollars_buys_parts_of_shares() {
        let mut ledger = Ledger::new();
        let buy = draft("AAPL", Side::Buy, MARKET, OrderSize::Amount(dec!(100)));
        let order = place(&mut ledger, &buy, &offer("AAPL", dec!(299.99), None));
        assert_eq!(order.state, OrderState::Filled);
        assert_eq!(order.filled, dec!(0.333333));
        let spent = dec!(10_000) - ledger.available(Currency::Usd);
        assert!(spent <= dec!(100.10) && spent > dec!(100), "{spent}");
        let part = OrderSize::Shares(dec!(0.333333));
        let sell = draft("AAPL", Side::Sell, MARKET, part);
        place(&mut ledger, &sell, &offer("AAPL", dec!(300), None));
        assert_eq!(ledger.held(&Symbol::new("AAPL")), dec!(0));
    }

    #[test]
    fn an_amount_that_buys_nothing_is_refused() {
        let mut ledger = Ledger::new();
        let buy = draft("BRK.A", Side::Buy, MARKET, OrderSize::Amount(dec!(0.01)));
        let order = place(&mut ledger, &buy, &offer("BRK.A", dec!(700_000), None));
        assert_eq!(order.state, OrderState::Rejected);
        assert_eq!(ledger.available(Currency::Usd), dec!(10_000));
    }

    #[test]
    fn the_commission_of_the_user_counts_as_soon_as_it_is_known() {
        let mut ledger = Ledger::new();
        ledger.commissions.insert(Country::Us, dec!(0.0025));
        let buy = draft("AAPL", Side::Buy, limit(dec!(100)), shares(10));
        place(&mut ledger, &buy, &offer("AAPL", dec!(200), None));
        assert_eq!(ledger.available(Currency::Usd), dec!(8_997.50));
        ledger.work(&Symbol::new("AAPL"), &offer("AAPL", dec!(99), None));
        assert_eq!(ledger.available(Currency::Usd), dec!(8_997.50));
    }

    #[test]
    fn a_limit_waits_until_the_price_goes_past_it() {
        let mut ledger = Ledger::new();
        let apple = Symbol::new("AAPL");
        let buy = draft("AAPL", Side::Buy, limit(dec!(195)), shares(10));
        let order = place(&mut ledger, &buy, &offer("AAPL", dec!(200), None));
        assert_eq!(order.state, OrderState::Pending);
        // Its money can't be spent twice.
        assert_eq!(
            ledger.available(Currency::Usd),
            dec!(10_000) - dec!(1_951.95)
        );
        // At exactly the price, others may have been first.
        let fills = ledger.work(&apple, &offer("AAPL", dec!(195), None));
        assert!(fills.is_empty());
        // Older trades don't count.
        let mut old = offer("AAPL", dec!(190), None);
        old.at = at("2026-07-02T22:39:59+09:00");
        assert!(ledger.work(&apple, &old).is_empty());
        let fills = ledger.work(&apple, &offer("AAPL", dec!(194.99), None));
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].price, dec!(195));
        assert_eq!(
            ledger.available(Currency::Usd),
            dec!(10_000) - dec!(1_951.95)
        );
        assert!(
            ledger
                .work(&apple, &offer("AAPL", dec!(1), None))
                .is_empty()
        );
    }

    #[test]
    fn a_limit_takes_what_the_book_offers_and_waits_for_the_rest() {
        let mut ledger = Ledger::new();
        let apple = Symbol::new("AAPL");
        let thin = book(&[(dec!(199), 3), (dec!(201), 50)], &[]);
        let buy = draft("AAPL", Side::Buy, limit(dec!(200)), shares(10));
        let order = place(&mut ledger, &buy, &offer("AAPL", dec!(200), Some(&thin)));
        assert_eq!((order.state, order.filled), (OrderState::Partial, dec!(3)));
        assert_eq!(order.average_fill, Some(dec!(199)));
        // Not enough for the other seven.
        let few = offer("AAPL", dec!(200), Some(&thin));
        assert!(ledger.work(&apple, &few).is_empty());
        let deep = book(&[(dec!(200), 7)], &[]);
        let enough = offer("AAPL", dec!(200), Some(&deep));
        assert_eq!(ledger.work(&apple, &enough).len(), 1);
        let order = &ledger.orders[0];
        assert_eq!(order.state, OrderState::Filled);
        assert_eq!(order.average_fill, Some(dec!(199.7)));
    }

    #[test]
    fn nothing_is_sold_twice() {
        let mut ledger = Ledger::new();
        let apple = Symbol::new("AAPL");
        let offer = offer("AAPL", dec!(200), None);
        place(
            &mut ledger,
            &draft("AAPL", Side::Buy, MARKET, shares(5)),
            &offer,
        );
        place(
            &mut ledger,
            &draft("AAPL", Side::Sell, limit(dec!(250)), shares(4)),
            &offer,
        );
        assert_eq!(ledger.sellable(&apple), dec!(1));
        let order = place(
            &mut ledger,
            &draft("AAPL", Side::Sell, MARKET, shares(2)),
            &offer,
        );
        assert_eq!(order.state, OrderState::Rejected);
        assert_eq!(ledger.held(&apple), dec!(5));
        let id = ledger.orders[1].id.clone();
        ledger.cancel(&id).unwrap();
        assert!(ledger.cancel(&id).is_err());
        assert_eq!(ledger.sellable(&apple), dec!(5));
    }

    #[test]
    fn the_average_cost_moves_with_purchases_only() {
        let mut ledger = Ledger::new();
        let buy = draft("AAPL", Side::Buy, MARKET, shares(10));
        place(&mut ledger, &buy, &offer("AAPL", dec!(99.99), None));
        place(&mut ledger, &buy, &offer("AAPL", dec!(199.99), None));
        let sell = draft("AAPL", Side::Sell, MARKET, shares(5));
        place(&mut ledger, &sell, &offer("AAPL", dec!(300), None));
        let portfolio = ledger.portfolio(&HashMap::new(), None, Origin::Live);
        let holding = &portfolio.holdings[0];
        assert_eq!(holding.average_price, dec!(150));
        assert_eq!(holding.quantity, dec!(15));
        assert_eq!(portfolio.cash.unwrap().krw, dec!(10_000_000));
    }

    #[test]
    fn an_order_ends_with_its_trading_day() {
        let mut ledger = Ledger::new();
        let buy = draft("AAPL", Side::Buy, limit(dec!(195)), shares(1));
        place(&mut ledger, &buy, &offer("AAPL", dec!(200), None));
        // Past midnight in Korea it is still the same American day.
        assert!(!ledger.expire(at("2026-07-03T06:59:00+09:00")));
        assert!(ledger.expire(at("2026-07-03T09:00:00+09:00")));
        assert_eq!(ledger.orders[0].state, OrderState::Canceled);
        assert_eq!(ledger.available(Currency::Usd), dec!(10_000));
    }

    #[test]
    fn samples_start_with_the_same_numbers_as_everywhere() {
        let ledger = Ledger::sample();
        let sample = sample::portfolio(&HashMap::new());
        let portfolio = ledger.portfolio(&HashMap::new(), sample.usd_krw, Origin::Sample);
        assert_eq!(portfolio.cash, sample.cash);
        assert_eq!(portfolio.value, sample.value);
        assert_eq!(portfolio.holdings.len(), sample.holdings.len());
    }

    #[test]
    fn a_new_start_keeps_rules_and_numbers() {
        let mut ledger = Ledger::sample();
        let rules = ledger.rules.len();
        ledger.reset();
        assert_eq!(ledger.available(Currency::Usd), dec!(10_000));
        assert!(ledger.orders.is_empty() && ledger.rules.len() == rules);
        // Numbers of old orders don't come back.
        assert_eq!(ledger.next_id('p'), "p-101");
    }
}
