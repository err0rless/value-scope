//! Small lines that only show a direction.

use eframe::egui::{Painter, Pos2, Rect, Shape, Stroke, pos2};

use crate::theme;

/// A line through the values. It has no color: the change next to it has one, and that may be
/// about another time. Less than `least` from the lowest to the highest value doesn't fill the
/// height, as otherwise hardly any movement would look like a lot.
pub fn line(painter: &Painter, rect: Rect, values: &[f32], least: f32) {
    let known = || values.iter().copied().filter(|v| v.is_finite());
    let (low, high) = known().fold((f32::MAX, f32::MIN), |(low, high), v| {
        (low.min(v), high.max(v))
    });
    if values.len() < 2 || low > high {
        return;
    }
    let range = (high - low).max(least).max(f32::MIN_POSITIVE);
    let middle = low + (high - low) / 2.0;
    let last = (values.len() - 1) as f32;
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .map(|(i, v)| {
            let x = rect.left() + i as f32 / last * rect.width();
            pos2(x, rect.center().y - (v - middle) / range * rect.height())
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.4, theme::data())));
}

/// The same for prices: a twentieth of the price fills the height.
pub fn prices(painter: &Painter, rect: Rect, values: &[f32]) {
    let last = values.last().copied().unwrap_or(0.0);
    line(painter, rect, values, last.abs() * 0.05);
}
