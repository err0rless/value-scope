//! Averages and the RSI of daily closes, as strategies of the broker compute them.

use rust_decimal::{Decimal, dec};

/// The mean of the last closes, or of those that ended `back` days earlier.
pub fn average(closes: &[Decimal], period: usize, back: usize) -> Option<Decimal> {
    let end = closes.len().checked_sub(back)?;
    let start = end.checked_sub(period)?;
    if period == 0 {
        return None;
    }
    let sum: Decimal = closes[start..end].iter().sum();
    Some(sum / Decimal::from(period))
}

/// Both averages, the day before and now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Averages {
    pub short: [Decimal; 2],
    pub long: [Decimal; 2],
}

impl Averages {
    pub fn of(closes: &[Decimal], short: usize, long: usize) -> Option<Self> {
        let of = |period| Some([average(closes, period, 1)?, average(closes, period, 0)?]);
        Some(Self {
            short: of(short)?,
            long: of(long)?,
        })
    }

    pub fn cross_up(&self) -> bool {
        self.short[0] <= self.long[0] && self.short[1] > self.long[1]
    }

    pub fn cross_down(&self) -> bool {
        self.short[0] >= self.long[0] && self.short[1] < self.long[1]
    }
}

/// The RSI of Wilder over the last five periods: the mean of the first changes, then
/// smoothed. Longer histories would give other values than the strategies of the broker.
pub fn rsi(closes: &[Decimal], period: usize) -> Option<Decimal> {
    let start = closes.len().checked_sub(period.checked_mul(5)?)?;
    if period < 2 {
        return None;
    }
    let size = Decimal::from(period);
    let changes: Vec<Decimal> = closes[start..].windows(2).map(|w| w[1] - w[0]).collect();
    let (first, rest) = changes.split_at(period);
    let mean = |part: fn(Decimal) -> Decimal| {
        let first = first.iter().map(|c| part(*c)).sum::<Decimal>() / size;
        rest.iter().fold(first, |mean, change| {
            (mean * (size - dec!(1)) + part(*change)) / size
        })
    };
    let gain = mean(|c| c.max(dec!(0)));
    let loss = mean(|c| (-c).max(dec!(0)));
    // Without any change there is no strength to one side.
    if (gain + loss).is_zero() {
        return Some(dec!(50));
    }
    Some(dec!(100) * gain / (gain + loss))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closes(values: &[i64]) -> Vec<Decimal> {
        values.iter().map(|v| Decimal::from(*v)).collect()
    }

    #[test]
    fn an_average_needs_all_its_days() {
        let closes = closes(&[10, 20, 30, 40]);
        assert_eq!(average(&closes, 4, 0), Some(dec!(25)));
        assert_eq!(average(&closes, 2, 0), Some(dec!(35)));
        assert_eq!(average(&closes, 2, 2), Some(dec!(15)));
        assert_eq!(average(&closes, 5, 0), None);
        assert_eq!(average(&closes, 4, 1), None);
        assert_eq!(average(&closes, 0, 0), None);
    }

    #[test]
    fn a_cross_happens_on_one_day_only() {
        // Averages of 2 and 3 days. Up to 13: 12 and 12, which touch. With 16: 14.5 and 14.
        let values = closes(&[14, 12, 11, 13, 16]);
        let before = Averages::of(&values[..4], 2, 3).unwrap();
        assert_eq!(before.short, [dec!(11.5), dec!(12)]);
        assert_eq!(before.long[1], dec!(12));
        assert!(!before.cross_up() && !before.cross_down());
        let now = Averages::of(&values, 2, 3).unwrap();
        assert_eq!(now.short[1], dec!(14.5));
        assert!(now.cross_up() && !now.cross_down());
        let later = closes(&[14, 12, 11, 13, 16, 19]);
        assert!(!Averages::of(&later, 2, 3).unwrap().cross_up());
        // The mirror image crosses from above.
        let down = closes(&[6, 8, 9, 7, 4]);
        assert!(Averages::of(&down, 2, 3).unwrap().cross_down());
        assert_eq!(Averages::of(&values[..3], 2, 3), None);
    }

    #[test]
    fn the_rsi_matches_a_calculation_by_hand() {
        // A period of 2 uses 10 closes, so 9 changes: +1 -1 +2 -2 +3 -1 -1 +2 +2
        let values = closes(&[10, 11, 10, 12, 10, 13, 12, 11, 13, 15]);
        // Gains: 0.5, 1.25, 0.625, 1.8125, 0.90625, 0.453125, 1.2265625, 1.61328125
        // Losses: 0.5, 0.25, 1.125, 0.5625, 0.78125, 0.890625, 0.4453125, 0.22265625
        let expected = dec!(100) * dec!(1.61328125) / (dec!(1.61328125) + dec!(0.22265625));
        assert_eq!(rsi(&values, 2), Some(expected));
        assert_eq!(expected.round_dp(4), dec!(87.8723));
        // Older days don't count, as at the broker.
        let mut longer = closes(&[500, 1]);
        longer.extend(&values);
        assert_eq!(rsi(&longer, 2), Some(expected));
        assert_eq!(rsi(&values[1..], 2), None);
    }

    #[test]
    fn the_rsi_stays_between_its_ends() {
        let up: Vec<i64> = (1..=70).collect();
        let down: Vec<i64> = (1..=70).rev().collect();
        assert_eq!(rsi(&closes(&up), 14), Some(dec!(100)));
        assert_eq!(rsi(&closes(&down), 14), Some(dec!(0)));
        assert_eq!(rsi(&closes(&[7; 70]), 14), Some(dec!(50)));
        assert_eq!(rsi(&closes(&[7; 69]), 14), None);
    }
}
