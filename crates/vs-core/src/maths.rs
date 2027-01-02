//! What ratios are made with. Where a part of one is unknown, so is the result.

use rust_decimal::Decimal;

/// Nothing else can be a measure of something: a multiple of a loss says nothing.
pub fn above_zero(value: Option<Decimal>) -> Option<Decimal> {
    value.filter(|v| *v > Decimal::ZERO)
}

pub fn add(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    a?.checked_add(b?)
}

pub fn subtract(a: Option<Decimal>, b: Option<Decimal>) -> Option<Decimal> {
    a?.checked_sub(b?)
}

/// What part something is of another thing, with six places: 0.12 is 12 %. `None` if the other
/// one isn't above zero.
pub fn share(part: Option<Decimal>, of: Option<Decimal>) -> Option<Decimal> {
    Some(part?.checked_div(above_zero(of)?)?.round_dp(6))
}

/// How much more it has become, as a part of what it was. Nothing grows from a loss.
pub fn growth(from: Option<Decimal>, to: Option<Decimal>) -> Option<Decimal> {
    share(subtract(to, from), from)
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    #[test]
    fn what_is_not_above_zero_measures_nothing() {
        let (ten, four) = (Some(dec!(10)), Some(dec!(4)));
        assert_eq!(share(four, ten), Some(dec!(0.4)));
        assert_eq!(growth(four, ten), Some(dec!(1.5)));
        assert_eq!(growth(ten, Some(dec!(-5))), Some(dec!(-1.5)));
        for nothing in [Some(dec!(0)), Some(dec!(-4)), None] {
            assert_eq!(share(four, nothing), None);
            assert_eq!(growth(nothing, ten), None);
        }
        assert_eq!(growth(ten, None), None);
        assert_eq!(share(Some(Decimal::MAX), Some(dec!(0.1))), None);
    }
}
