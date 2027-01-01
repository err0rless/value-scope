//! Small lines that only show a direction.

use std::cmp::Ordering;

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2};

use crate::ui::widgets::Trend;

/// A line through the values, as high as the place, in the color of where they went. A
/// faint line shows where they came from, as a change without it says little.
pub fn line(painter: &Painter, rect: Rect, values: &[f32]) {
    let known = || values.iter().copied().filter(|v| v.is_finite());
    let (low, high) = known().fold((f32::MAX, f32::MIN), |(low, high), v| {
        (low.min(v), high.max(v))
    });
    let Some((base, end)) = known().next().zip(known().next_back()) else {
        return;
    };
    if values.len() < 2 {
        return;
    }
    let trend = match end.total_cmp(&base) {
        Ordering::Greater => Trend::Up,
        Ordering::Less => Trend::Down,
        Ordering::Equal => Trend::Flat,
    };
    let color = trend.mark();
    let range = (high - low).max(high.abs() * 1e-5).max(f32::MIN_POSITIVE);
    let y = |v: f32| rect.bottom() - (v - low) / range * rect.height();
    let last = (values.len() - 1) as f32;
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .map(|(i, v)| pos2(rect.left() + i as f32 / last * rect.width(), y(*v)))
        .collect();
    let mut x = rect.left();
    while x < rect.right() {
        let end = (x + 2.5).min(rect.right());
        let faint = Stroke::new(1.0, Color32::from_white_alpha(0x30));
        painter.hline(x..=end, y(base), faint);
        x += 5.0;
    }
    let bottom = rect.bottom() + 2.0;
    painter.add(area(
        &points,
        bottom,
        [color.gamma_multiply(0.22), Color32::TRANSPARENT],
    ));
    painter.add(Shape::line(points.clone(), Stroke::new(1.5, color)));
    if let Some(end) = points.last() {
        painter.circle_filled(*end, 2.2, color);
    }
}

/// Fills the area between a curve and a horizontal line. The color changes evenly towards
/// the line.
pub fn area(points: &[Pos2], base: f32, colors: [Color32; 2]) -> Shape {
    let mut mesh = Mesh::default();
    for (i, p) in points.iter().enumerate() {
        mesh.colored_vertex(*p, colors[0]);
        mesh.colored_vertex(pos2(p.x, base), colors[1]);
        if i > 0 {
            let n = i as u32 * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    Shape::mesh(mesh)
}
