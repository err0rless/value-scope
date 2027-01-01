//! The steps in which prices move.

use rust_decimal::{Decimal, dec};
use vs_core::{Country, Side};

/// Funds are on the same scale in America but not in Korea.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub country: Country,
    pub is_etf: bool,
}

impl Scale {
    /// The step at a price.
    pub fn tick(self, price: Decimal) -> Decimal {
        let steps: &[(Decimal, Decimal)] = match (self.country, self.is_etf) {
            (Country::Us, _) => &[(dec!(1), dec!(0.0001)), (Decimal::MAX, dec!(0.01))],
            (Country::Kr, true) => &[(dec!(2_000), dec!(1)), (Decimal::MAX, dec!(5))],
            (Country::Kr, false) => &[
                (dec!(2_000), dec!(1)),
                (dec!(5_000), dec!(5)),
                (dec!(20_000), dec!(10)),
                (dec!(50_000), dec!(50)),
                (dec!(200_000), dec!(100)),
                (dec!(500_000), dec!(500)),
                (Decimal::MAX, dec!(1_000)),
            ],
        };
        let step = steps.iter().find(|(below, _)| price < *below);
        step.map_or(Decimal::ONE, |(_, tick)| *tick)
    }

    pub fn accepts(self, price: Decimal) -> bool {
        price > Decimal::ZERO && (price % self.tick(price)).is_zero()
    }

    /// The prices next to one that isn't accepted.
    pub fn around(self, price: Decimal) -> (Decimal, Decimal) {
        let tick = self.tick(price);
        let below = (price / tick).floor() * tick;
        (below, below + tick)
    }

    /// The next price, in the direction that is worse for this side.
    pub fn worse(self, side: Side, price: Decimal) -> Decimal {
        match side {
            Side::Buy => price + self.tick(price),
            Side::Sell => {
                // Just below a price the step may be a smaller one.
                let smallest = match self.country {
                    Country::Kr => dec!(1),
                    Country::Us => dec!(0.0001),
                };
                let next = price - self.tick(price - smallest);
                if next > Decimal::ZERO { next } else { price }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const US: Scale = Scale {
        country: Country::Us,
        is_etf: false,
    };
    const KR: Scale = Scale {
        country: Country::Kr,
        is_etf: false,
    };
    const FUND: Scale = Scale {
        country: Country::Kr,
        is_etf: true,
    };

    #[test]
    fn american_prices_have_four_places_below_a_dollar() {
        for price in [dec!(0.1234), dec!(0.9999), dec!(1), dec!(1.01), dec!(185.5)] {
            assert!(US.accepts(price), "{price}");
        }
        for price in [dec!(0.12345), dec!(1.001), dec!(185.505), dec!(0), dec!(-1)] {
            assert!(!US.accepts(price), "{price}");
        }
        assert_eq!(US.around(dec!(185.505)), (dec!(185.50), dec!(185.51)));
    }

    #[test]
    fn korean_steps_grow_with_the_price() {
        for (price, tick) in [
            (dec!(1_999), dec!(1)),
            (dec!(2_000), dec!(5)),
            (dec!(4_995), dec!(5)),
            (dec!(5_000), dec!(10)),
            (dec!(20_000), dec!(50)),
            (dec!(50_000), dec!(100)),
            (dec!(200_000), dec!(500)),
            (dec!(500_000), dec!(1_000)),
        ] {
            assert_eq!(KR.tick(price), tick, "{price}");
        }
        assert!(!KR.accepts(dec!(50_150.5)));
        assert!(!KR.accepts(dec!(50_150)));
        assert!(FUND.accepts(dec!(50_155)));
        assert_eq!(KR.around(dec!(50_150)), (dec!(50_100), dec!(50_200)));
    }

    #[test]
    fn the_worse_price_crosses_from_one_step_to_the_next() {
        assert_eq!(KR.worse(Side::Buy, dec!(1_999)), dec!(2_000));
        assert_eq!(KR.worse(Side::Sell, dec!(2_000)), dec!(1_999));
        assert_eq!(KR.worse(Side::Sell, dec!(50_000)), dec!(49_950));
        assert_eq!(US.worse(Side::Sell, dec!(1)), dec!(0.9999));
        assert_eq!(US.worse(Side::Buy, dec!(0.9999)), dec!(1));
        assert_eq!(US.worse(Side::Sell, dec!(0.0001)), dec!(0.0001));
    }
}
