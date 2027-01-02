//! The account and its orders.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{Country, Currency, Origin, Symbol, Time};

/// Where orders go. The app always starts with [`Self::Paper`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TradeMode {
    /// Simulated with made-up money. No order leaves the computer.
    #[default]
    Paper,
    /// Real orders with real money.
    Live,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    /// What requests use. The number of the account is never sent to the screen in full.
    pub id: i64,
    /// Only the last digits, such as `···· 1234`.
    pub label: String,
    pub kind: String,
}

/// What this app has left open in an account that isn't on screen. It goes on there.
#[derive(Clone, Debug, PartialEq)]
pub struct Elsewhere {
    /// The [`Account::label`]. `None` if these keys don't reach the account.
    pub account: Option<String>,
    /// Orders that are open or on their way, or may be.
    pub orders: usize,
    /// Rules that are registered at the broker, or may be.
    pub rules: usize,
}

/// Korean won, and dollars if there are any. Not converted into each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Money {
    pub krw: Decimal,
    pub usd: Decimal,
}

impl Money {
    pub fn of(&self, currency: Currency) -> Decimal {
        match currency {
            Currency::Krw => self.krw,
            Currency::Usd => self.usd,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Holding {
    pub symbol: Symbol,
    pub name: String,
    pub country: Country,
    pub currency: Currency,
    pub quantity: Decimal,
    pub average_price: Decimal,
    pub price: Decimal,
    pub value: Decimal,
    /// After fees and taxes if the broker says so.
    pub profit: Decimal,
    pub profit_rate: Decimal,
    pub day_profit: Decimal,
    pub day_rate: Decimal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Portfolio {
    pub mode: TradeMode,
    pub holdings: Vec<Holding>,
    /// What can still be used to buy, if the broker says so.
    pub cash: Option<Money>,
    pub value: Money,
    pub profit: Money,
    pub day_profit: Money,
    /// Won for a dollar. Without it the screen shows both currencies separately.
    pub usd_krw: Option<Decimal>,
    pub at: Option<Time>,
    pub origin: Origin,
}

impl Portfolio {
    /// Everything in won.
    pub fn in_krw(&self, money: Money) -> Option<Decimal> {
        if money.usd.is_zero() {
            return Some(money.krw);
        }
        Some(money.krw + money.usd * self.usd_krw?)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum OrderPrice {
    Limit(Decimal),
    Market,
}

impl OrderPrice {
    pub fn limit(self) -> Option<Decimal> {
        match self {
            Self::Limit(price) => Some(price),
            Self::Market => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum OrderSize {
    Shares(Decimal),
    /// Dollars. American stocks at the market price only.
    Amount(Decimal),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrderDraft {
    pub symbol: Symbol,
    pub side: Side,
    pub price: OrderPrice,
    pub size: OrderSize,
}

pub type TicketId = u64;

/// A checked draft. Only the number of a ticket can be confirmed, so what is sent is
/// exactly what was shown, once, and only for a short time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub id: TicketId,
    pub mode: TradeMode,
    pub draft: OrderDraft,
    pub name: String,
    pub currency: Currency,
    /// Estimated for market orders.
    pub amount: Decimal,
    pub fee: Option<Decimal>,
    pub available: Option<Decimal>,
    /// Things to know before confirming.
    pub warnings: Vec<String>,
    /// Reasons why it can't be sent. Confirming fails while there are any.
    pub blocks: Vec<String>,
    pub expires: Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OrderState {
    Pending,
    Partial,
    Filled,
    Canceling,
    Canceled,
    Replacing,
    Replaced,
    Rejected,
    /// The answer got lost. The order may or may not exist, so it must not be sent again.
    Unknown,
}

impl OrderState {
    pub fn is_open(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Partial | Self::Canceling | Self::Replacing | Self::Unknown
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub id: String,
    pub mode: TradeMode,
    pub symbol: Symbol,
    pub name: String,
    pub side: Side,
    pub price: OrderPrice,
    pub size: OrderSize,
    pub currency: Currency,
    pub state: OrderState,
    pub filled: Decimal,
    pub average_fill: Option<Decimal>,
    pub at: Time,
    /// The rule that made it, if it wasn't the user.
    pub rule: Option<String>,
    pub note: Option<String>,
}

/// Checked for every order that leaves the computer, also those of rules.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    /// For one order, in won.
    pub per_order: Decimal,
    /// For all purchases of a day, in won.
    pub per_day: Decimal,
    pub orders_per_day: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_order: Decimal::from(100_000),
            per_day: Decimal::from(300_000),
            orders_per_day: 10,
        }
    }
}
