//! Rules that trade by themselves.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{Currency, OrderPrice, Side, Symbol, Time, TradeMode};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Trigger {
    /// Once the price falls to or below this.
    PriceAtMost(Decimal),
    /// Once the price rises to or above this.
    PriceAtLeast(Decimal),
    /// Sells either way: a loss is cut or a profit taken, whichever comes first.
    Bracket {
        stop_loss: Decimal,
        take_profit: Decimal,
    },
    /// The short average crosses the long one from below. Checked with daily candles.
    GoldenCross {
        short: u16,
        long: u16,
    },
    /// From above.
    DeadCross {
        short: u16,
        long: u16,
    },
    RsiAtMost {
        period: u16,
        value: Decimal,
    },
    RsiAtLeast {
        period: u16,
        value: Decimal,
    },
}

impl Trigger {
    /// Checked once a day before the market closes, not all the time.
    pub fn is_daily(self) -> bool {
        matches!(
            self,
            Self::GoldenCross { .. }
                | Self::DeadCross { .. }
                | Self::RsiAtMost { .. }
                | Self::RsiAtLeast { .. }
        )
    }
}

/// What the user fills in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleDraft {
    pub name: String,
    pub symbol: Symbol,
    pub trigger: Trigger,
    pub side: Side,
    /// Whole shares.
    pub quantity: Decimal,
    /// What the order is made for. In a bracket it is the one that cuts the loss.
    pub price: OrderPrice,
    /// The limit of the order that takes the profit of a bracket, if `price` is a limit, too.
    /// Without it, as in rules of older versions, both orders have the same one.
    #[serde(default)]
    pub profit_limit: Option<Decimal>,
    pub until: NaiveDate,
}

impl RuleDraft {
    /// What the order is made for that takes the profit of a bracket.
    pub fn profit_price(&self) -> OrderPrice {
        match (self.price, self.profit_limit) {
            (OrderPrice::Limit(_), Some(limit)) => OrderPrice::Limit(limit),
            (price, _) => price,
        }
    }

    /// About what the order costs or brings before fees, at its limit or at the price that
    /// starts it, which is the one of `now` for a daily rule. A bracket has two, first the one
    /// that cuts the loss and then the one that takes the profit.
    pub fn amounts(&self, now: Option<Decimal>) -> (Option<Decimal>, Option<Decimal>) {
        let amount = |order: OrderPrice, start: Option<Decimal>| match order {
            OrderPrice::Limit(price) => self.quantity.checked_mul(price),
            OrderPrice::Market => self.quantity.checked_mul(start?),
        };
        match self.trigger {
            Trigger::Bracket {
                stop_loss,
                take_profit,
            } => (
                amount(self.price, Some(stop_loss)),
                amount(self.profit_price(), Some(take_profit)),
            ),
            Trigger::PriceAtMost(at) | Trigger::PriceAtLeast(at) => {
                (amount(self.price, Some(at)), None)
            }
            _ => (amount(self.price, now), None),
        }
    }

    /// A bracket takes its profit at the price that it waits for, unless another one was
    /// chosen. For nothing that is registered: there it stays what the broker knows.
    pub fn add_profit_limit(&mut self) {
        if let (Trigger::Bracket { take_profit, .. }, OrderPrice::Limit(_)) =
            (self.trigger, self.price)
        {
            self.profit_limit = self.profit_limit.or(Some(take_profit));
        }
    }
}

/// A rule that was checked, and what to know before it starts. Nothing has happened yet.
/// Everything is checked again when it is created.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleTicket {
    pub mode: TradeMode,
    /// What was asked about.
    pub draft: RuleDraft,
    /// What the order is really made for: a purchase at the market price may get a limit, so that
    /// it can't cost more than was agreed to.
    pub price: OrderPrice,
    pub currency: Currency,
    /// See [`RuleDraft::amounts`]. For the price above.
    pub amount: Option<Decimal>,
    pub profit_amount: Option<Decimal>,
    pub warnings: Vec<String>,
    /// Why it can't start.
    pub blocks: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuleState {
    Watching,
    Paused,
    /// It has sent its order.
    Done,
    Expired,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleEntry {
    pub at: Time,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    /// Live rules are registered at the broker and run without this app.
    pub mode: TradeMode,
    pub draft: RuleDraft,
    pub state: RuleState,
    /// This app has registered it at the broker, and it is still there. One that has ordered
    /// or was paused there can be so as well, and might order again.
    #[serde(default)]
    pub is_registered: bool,
    pub created: Time,
    /// What it did, newest first.
    pub history: Vec<RuleEntry>,
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    #[test]
    fn a_profit_is_taken_where_it_is_waited_for_unless_somebody_says_otherwise() {
        let draft = |price, profit_limit| RuleDraft {
            name: String::new(),
            symbol: Symbol::new("AAPL"),
            trigger: Trigger::Bracket {
                stop_loss: dec!(180),
                take_profit: dec!(230),
            },
            side: Side::Sell,
            quantity: dec!(1),
            price,
            profit_limit,
            until: NaiveDate::MAX,
        };
        use OrderPrice::{Limit, Market};
        for (price, limit, before, after) in [
            (Limit(dec!(178)), None, Limit(dec!(178)), Limit(dec!(230))),
            (
                Limit(dec!(178)),
                Some(dec!(229)),
                Limit(dec!(229)),
                Limit(dec!(229)),
            ),
            (Market, None, Market, Market),
        ] {
            let mut draft = draft(price, limit);
            assert_eq!(draft.profit_price(), before);
            draft.add_profit_limit();
            assert_eq!((draft.price, draft.profit_price()), (price, after));
        }
    }

    #[test]
    fn a_rule_comes_to_what_its_order_is_made_for() {
        use OrderPrice::{Limit, Market};
        let rule = |trigger, price, profit_limit| RuleDraft {
            name: String::new(),
            symbol: Symbol::new("AAPL"),
            trigger,
            side: Side::Sell,
            quantity: dec!(2),
            price,
            profit_limit,
            until: NaiveDate::MAX,
        };
        let bracket = Trigger::Bracket {
            stop_loss: dec!(180),
            take_profit: dec!(230),
        };
        let fall = Trigger::PriceAtMost(dec!(190));
        let cross = Trigger::GoldenCross { short: 2, long: 3 };
        let now = Some(dec!(200));
        for (draft, now, expected) in [
            (rule(fall, Market, None), now, (Some(dec!(380)), None)),
            (
                rule(fall, Limit(dec!(189)), None),
                now,
                (Some(dec!(378)), None),
            ),
            (rule(cross, Market, None), now, (Some(dec!(400)), None)),
            (rule(cross, Market, None), None, (None, None)),
            (
                rule(bracket, Market, None),
                now,
                (Some(dec!(360)), Some(dec!(460))),
            ),
            (
                rule(bracket, Limit(dec!(178)), Some(dec!(229))),
                now,
                (Some(dec!(356)), Some(dec!(458))),
            ),
        ] {
            assert_eq!(draft.amounts(now), expected, "{draft:?}");
        }
    }
}
