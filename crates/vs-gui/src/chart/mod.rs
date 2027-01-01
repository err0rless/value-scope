//! Pictures of numbers.

pub mod bars;
pub mod candles;
pub mod spark;

/// Round steps between lines of a scale, so that about `wanted` of them fit.
pub fn step(range: f64, wanted: f64) -> f64 {
    if !(range > 0.0 && range.is_finite()) {
        return 1.0;
    }
    let rough = range / wanted;
    let size = 10f64.powf(rough.log10().floor());
    let share = rough / size;
    let nice = match share {
        s if s <= 1.0 => 1.0,
        s if s <= 2.0 => 2.0,
        s if s <= 2.5 => 2.5,
        s if s <= 5.0 => 5.0,
        _ => 10.0,
    };
    nice * size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_round() {
        assert_eq!(step(9_700.0, 5.0), 2_000.0);
        assert_eq!(step(0.43, 4.0), 0.2);
        assert_eq!(step(0.0, 4.0), 1.0);
        assert_eq!(step(f64::NAN, 4.0), 1.0);
    }
}
