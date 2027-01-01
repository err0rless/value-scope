//! Rules that trade by themselves.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{OrderPrice, Side, Symbol, Time, TradeMode};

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
    pub price: OrderPrice,
    pub until: NaiveDate,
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
