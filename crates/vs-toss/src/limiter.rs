//! Keeps requests below the limits of the API, which counts them by group and second.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Auth,
    Account,
    Asset,
    Stock,
    StockAll,
    TradingTrend,
    MarketInfo,
    MarketData,
    Chart,
    Ranking,
    Sector,
    Indicator,
    IndicatorChart,
    Order,
    OrderHistory,
    OrderInfo,
    Conditional,
    ConditionalHistory,
    Strategy,
    StrategyHistory,
    Transaction,
}

impl Group {
    /// As documented. The headers of answers correct it.
    fn per_second(self) -> f64 {
        match self {
            Self::Account | Self::StockAll => 1.0,
            // For order information that is the limit of the first minutes of a day.
            Self::MarketInfo | Self::OrderInfo | Self::Sector => 3.0,
            Self::Auth
            | Self::Asset
            | Self::Stock
            | Self::Ranking
            | Self::IndicatorChart
            | Self::OrderHistory
            | Self::Conditional
            | Self::Strategy
            | Self::Transaction => 5.0,
            Self::TradingTrend
            | Self::Indicator
            | Self::Order
            | Self::ConditionalHistory
            | Self::StrategyHistory => 10.0,
            Self::MarketData => 15.0,
            Self::Chart => 20.0,
        }
    }
}

struct Bucket {
    per_second: f64,
    /// Below zero if requests already wait for their turn.
    left: f64,
    at: Instant,
    /// After a refusal.
    not_before: Instant,
}

impl Bucket {
    fn new(per_second: f64, now: Instant) -> Self {
        Self {
            per_second,
            left: per_second,
            at: now,
            not_before: now,
        }
    }

    fn fill(&mut self, now: Instant) {
        let passed = now.saturating_duration_since(self.at).as_secs_f64();
        // A little slower than allowed, as the clock of the server runs differently.
        let gained = passed * self.per_second * 0.9;
        self.left = (self.left + gained).min(self.per_second);
        self.at = now;
    }
}

#[derive(Default)]
pub struct Limiter {
    buckets: Mutex<HashMap<Group, Bucket>>,
}

impl Limiter {
    fn with<T>(&self, group: Group, now: Instant, act: impl FnOnce(&mut Bucket) -> T) -> T {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let bucket = buckets
            .entry(group)
            .or_insert_with(|| Bucket::new(group.per_second(), now));
        bucket.fill(now);
        act(bucket)
    }

    /// Takes the next place in the line and tells how long to wait for it.
    pub fn turn(&self, group: Group) -> Duration {
        self.turn_at(group, Instant::now())
    }

    fn turn_at(&self, group: Group, now: Instant) -> Duration {
        self.with(group, now, |bucket| {
            bucket.left -= 1.0;
            let wait = (-bucket.left).max(0.0) / (bucket.per_second * 0.9);
            let blocked = bucket.not_before.saturating_duration_since(now);
            blocked + Duration::from_secs_f64(wait)
        })
    }

    /// What an answer says about the limit and what is left of it.
    pub fn learn(&self, group: Group, limit: Option<f64>, left: Option<f64>) {
        self.with(group, Instant::now(), |bucket| {
            if let Some(limit) = limit.filter(|l| (0.1..=1000.0).contains(l)) {
                bucket.per_second = limit;
                bucket.left = bucket.left.min(limit);
            }
            if let Some(left) = left.filter(|l| *l >= 0.0) {
                bucket.left = bucket.left.min(left);
            }
        });
    }

    pub fn refused(&self, group: Group, wait: Duration) {
        let now = Instant::now();
        let wait = wait.min(Duration::from_secs(60));
        self.with(group, now, |bucket| {
            bucket.left = bucket.left.min(0.0);
            bucket.not_before = bucket.not_before.max(now + wait);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_above_the_limit_wait_in_line() {
        let limiter = Limiter::default();
        let now = Instant::now();
        for _ in 0..3 {
            assert_eq!(limiter.turn_at(Group::MarketInfo, now), Duration::ZERO);
        }
        let fourth = limiter.turn_at(Group::MarketInfo, now);
        let fifth = limiter.turn_at(Group::MarketInfo, now);
        assert!(fourth > Duration::from_millis(300), "{fourth:?}");
        assert!(fifth > fourth);
        // Another group has its own limit.
        assert_eq!(limiter.turn_at(Group::Chart, now), Duration::ZERO);
        let later = now + Duration::from_secs(3);
        assert_eq!(limiter.turn_at(Group::MarketInfo, later), Duration::ZERO);
    }

    #[test]
    fn headers_lower_the_pace() {
        let limiter = Limiter::default();
        limiter.learn(Group::Chart, Some(1.0), Some(0.0));
        let wait = limiter.turn(Group::Chart);
        assert!(wait > Duration::from_millis(900), "{wait:?}");
        // Nonsense is ignored.
        limiter.learn(Group::Order, Some(f64::NAN), Some(-1.0));
        assert_eq!(limiter.turn(Group::Order), Duration::ZERO);
    }

    #[test]
    fn a_refusal_holds_back_the_whole_group() {
        let limiter = Limiter::default();
        limiter.refused(Group::Order, Duration::from_secs(2));
        assert!(limiter.turn(Group::Order) > Duration::from_millis(1900));
    }
}
