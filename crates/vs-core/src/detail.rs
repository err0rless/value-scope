//! What the deeper page of a stock shows beyond its figures: who is alike, and what is borrowed
//! to bet on it.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::{Origin, Symbol};

/// A line of business, as the broker sorts companies. A stock can be in several.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Business {
    pub name: String,
    /// 0 is the widest.
    pub depth: u32,
    /// All of the same country, the largest first. With the stock itself.
    pub members: Vec<Symbol>,
}

/// A part of something on a day: 0.05 is 5 %.
pub type DayPart = (NaiveDate, f64);

/// Korean stocks only. Each list starts with the oldest day, and some end earlier, as they
/// come out later.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pressure {
    /// Of the turnover of a day, what was sold without being owned.
    pub sold_short: Vec<DayPart>,
    /// Of all shares, what private people bought with borrowed money and still have.
    pub on_credit: Vec<DayPart>,
    /// Of all shares, what institutions have borrowed and not given back. Most short sales come
    /// from it, but not all of it is sold.
    pub lent: Vec<DayPart>,
    pub origin: Origin,
}

impl Pressure {
    pub fn is_empty(&self) -> bool {
        self.sold_short.is_empty() && self.on_credit.is_empty() && self.lent.is_empty()
    }
}
