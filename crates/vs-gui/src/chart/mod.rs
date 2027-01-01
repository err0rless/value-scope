//! Pictures of numbers.

pub mod bars;
mod bend;
pub mod candles;
pub mod curve;
pub mod past;
pub mod spark;

use eframe::egui::{Painter, Shape, Stroke, Ui, pos2};

use crate::ui::motion::{self, Bob, Spring};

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

/// The places after the point that the lines of such a scale need: none for steps of 20, one
/// for steps of 2.5.
pub fn places(step: f64) -> u32 {
    let is_whole = |places: &u32| {
        let step = step * 10f64.powi(*places as i32);
        (step - step.round()).abs() < 1e-6 * step
    };
    (0..6).find(is_whole).unwrap_or(6)
}

/// Which values are at the lower and the upper edge, on its way to what fits.
#[derive(Clone, Copy)]
pub struct Scale {
    pub ends: [f64; 2],
    speed: [f64; 2],
}

impl Scale {
    pub fn at(ends: [f64; 2]) -> Self {
        Self {
            ends,
            speed: [0.0; 2],
        }
    }

    /// The range is the unit, as values can be of any size.
    pub fn follow(&mut self, ui: &Ui, wanted: [f64; 2]) {
        let range = (wanted[1] - wanted[0]).max(f64::MIN_POSITIVE);
        let step = Spring::SNAPPY.step(ui.ctx());
        let is_still = motion::is_still(ui.ctx());
        let ends = self.ends.iter_mut().zip(&mut self.speed);
        for ((end, speed), wanted) in ends.zip(wanted) {
            let place = ((*end - wanted) / range) as f32;
            let mut bob = Bob::moving(place, (*speed / range) as f32);
            bob.follow(step);
            if is_still || !place.is_finite() || bob.is_at_rest(0.0008) {
                bob = Bob::default();
            } else {
                ui.ctx().request_repaint();
            }
            *end = wanted + f64::from(bob.place) * range;
            *speed = f64::from(bob.speed()) * range;
        }
    }
}

/// A line of short strokes from left to right.
fn dashed(painter: &Painter, x: std::ops::RangeInclusive<f32>, y: f32, line: Stroke) {
    let y = painter.round_to_pixel_center(y);
    let ends = [pos2(*x.start(), y), pos2(*x.end(), y)];
    painter.extend(Shape::dashed_line(&ends, line, 2.0, 4.0));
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

    #[test]
    fn a_scale_has_no_more_places_than_its_steps_need() {
        let all = [2_000.0, 25.0, 1.0, 2.5, 0.5, 0.25, 0.1 + 0.1, 0.025].map(places);
        assert_eq!(all, [0, 0, 0, 1, 1, 2, 1, 3]);
    }
}
