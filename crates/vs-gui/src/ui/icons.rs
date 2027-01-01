//! Icons, drawn on a grid of 16 units.

use std::f32::consts::TAU;

use eframe::egui::{
    Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    /// Two candles.
    Stock,
    /// One arrow there, one back.
    Trade,
    News,
    Gear,
    Search,
    Star,
    StarFilled,
    Close,
    Check,
    Warning,
    Info,
    Plus,
    Minus,
    Forward,
    /// Opens a list to choose from.
    Choose,
    /// Opens in the browser.
    Out,
    Refresh,
    Play,
    Pause,
    Stop,
    /// Something that can't be done.
    Blocked,
    Trash,
    /// Trades by itself.
    Bolt,
    Key,
    Clock,
    Expand,
    Shrink,
    /// The kinds of filings.
    Report,
    Earnings,
    Contract,
    Capital,
    Dividend,
    Owner,
    Notice,
    Other,
    /// What an assistant has made or can make.
    Sparkle,
    /// Sends what was written.
    Send,
}

/// Draws on a grid.
struct Pen<'a> {
    painter: &'a Painter,
    center: Pos2,
    /// Points per unit.
    scale: f32,
    stroke: Stroke,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.center + vec2(x - 8.0, y - 8.0) * self.scale
    }

    fn line(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        // Round ends, which egui does not paint by itself. Its soft edge makes a circle look
        // larger than a line of the same width.
        let radius = self.stroke.width / 2.0 - 0.3;
        for end in [points.first(), points.last()].into_iter().flatten() {
            self.painter.circle_filled(*end, radius, self.stroke.color);
        }
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn closed(&self, points: &[(f32, f32)]) {
        let points = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.painter.add(Shape::closed_line(points, self.stroke));
    }

    /// Part of a circle, in degrees clockwise from the right.
    fn arc(&self, (x, y): (f32, f32), radius: f32, from: f32, to: f32) {
        let steps = ((to - from).abs() / 12.0).ceil().max(2.0) as usize;
        let points: Vec<(f32, f32)> = (0..=steps)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / steps as f32).to_radians();
                (x + radius * a.cos(), y + radius * a.sin())
            })
            .collect();
        self.line(&points);
    }

    fn circle(&self, x: f32, y: f32, radius: f32) {
        let radius = radius * self.scale;
        self.painter
            .circle_stroke(self.at(x, y), radius, self.stroke);
    }

    fn dot(&self, x: f32, y: f32, radius: f32) {
        let radius = radius * self.scale;
        self.painter
            .circle_filled(self.at(x, y), radius, self.stroke.color);
    }

    fn filled(&self, points: &[(f32, f32)]) {
        let points = points.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.painter.add(Shape::convex_polygon(
            points,
            self.stroke.color,
            Stroke::NONE,
        ));
    }

    /// A star with four points and hollow sides.
    fn sparkle(&self, (x, y): (f32, f32), radius: f32) {
        const STEPS: usize = 6;
        // Every side is a curve from one tip to the next, which the center pulls in.
        let edge: Vec<(f32, f32)> = (0..4 * STEPS)
            .map(|i| {
                let t = (i % STEPS) as f32 / STEPS as f32;
                let (from, to) = ((1.0 - t).powi(2), t.powi(2));
                let pull = 2.0 * t * (1.0 - t) * 0.12;
                let (sin, cos) = ((i / STEPS) as f32 * TAU / 4.0).sin_cos();
                let (along, across) = ((from + pull) * radius, (to + pull) * radius);
                (
                    x + along * cos - across * sin,
                    y + along * sin + across * cos,
                )
            })
            .collect();
        // It is not convex, so it is put together from slices.
        let mut mesh = Mesh::default();
        mesh.colored_vertex(self.at(x, y), self.stroke.color);
        for &(x, y) in &edge {
            mesh.colored_vertex(self.at(x, y), self.stroke.color);
        }
        let count = edge.len() as u32;
        for i in 0..count {
            mesh.add_triangle(0, i + 1, (i + 1) % count + 1);
        }
        self.painter.add(mesh);
        // Gives it a soft edge.
        let points = edge.iter().map(|&(x, y)| self.at(x, y)).collect();
        let soft = Stroke::new(0.6, self.stroke.color);
        self.painter.add(Shape::closed_line(points, soft));
    }

    fn block(&self, rect: [f32; 4], radius: f32) {
        let [left, top, right, bottom] = rect;
        self.painter.rect_filled(
            Rect::from_min_max(self.at(left, top), self.at(right, bottom)),
            CornerRadius::from(radius * self.scale),
            self.stroke.color,
        );
    }

    fn frame(&self, rect: [f32; 4], radius: f32) {
        let [left, top, right, bottom] = rect;
        self.painter.rect_stroke(
            Rect::from_min_max(self.at(left, top), self.at(right, bottom)),
            CornerRadius::from(radius * self.scale),
            self.stroke,
            StrokeKind::Middle,
        );
    }
}

fn star() -> Vec<(f32, f32)> {
    (0..10)
        .map(|i| {
            let a = (i as f32 / 10.0 - 0.25) * TAU;
            let radius = if i % 2 == 0 { 6.6 } else { 2.9 };
            (8.0 + radius * a.cos(), 8.5 + radius * a.sin())
        })
        .collect()
}

pub fn paint_icon(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    if color == Color32::TRANSPARENT {
        return;
    }
    let scale = size / 16.0;
    let pen = Pen {
        painter,
        center,
        scale,
        // Larger ones do not need lines that are as much thicker.
        stroke: Stroke::new(1.5 * scale.sqrt(), color),
    };
    match icon {
        Icon::Home => {
            pen.line(&[(1.8, 7.6), (8.0, 2.2), (14.2, 7.6)]);
            pen.line(&[(3.6, 6.6), (3.6, 13.6), (12.4, 13.6), (12.4, 6.6)]);
            pen.line(&[(8.0, 13.2), (8.0, 9.8)]);
        }
        Icon::Stock => {
            pen.line(&[(4.6, 1.8), (4.6, 14.2)]);
            pen.block([2.6, 5.4, 6.6, 11.6], 0.9);
            pen.line(&[(11.4, 1.8), (11.4, 12.6)]);
            pen.block([9.4, 3.8, 13.4, 8.6], 0.9);
        }
        Icon::Trade => {
            pen.line(&[(2.2, 5.2), (13.4, 5.2)]);
            pen.line(&[(10.4, 2.2), (13.6, 5.2), (10.4, 8.0)]);
            pen.line(&[(13.8, 11.0), (2.6, 11.0)]);
            pen.line(&[(5.6, 8.2), (2.4, 11.0), (5.6, 14.0)]);
        }
        Icon::News => {
            pen.frame([2.0, 2.6, 14.0, 13.4], 2.0);
            pen.line(&[(4.8, 5.8), (11.2, 5.8)]);
            pen.line(&[(4.8, 8.2), (11.2, 8.2)]);
            pen.line(&[(4.8, 10.6), (8.6, 10.6)]);
        }
        Icon::Gear => {
            const TEETH: usize = 8;
            let points: Vec<(f32, f32)> = (0..TEETH * 4)
                .map(|i| {
                    let is_outside = matches!(i % 4, 1 | 2);
                    let shift = [0.0, 0.3, 0.7, 1.0][i % 4] * 0.5 + 0.25;
                    let a = ((i / 4) as f32 + shift) / TEETH as f32 * TAU;
                    let radius = if is_outside { 6.7 } else { 5.1 };
                    (8.0 + radius * a.cos(), 8.0 + radius * a.sin())
                })
                .collect();
            pen.closed(&points);
            pen.circle(8.0, 8.0, 2.1);
        }
        Icon::Search => {
            pen.circle(7.0, 7.0, 4.6);
            pen.line(&[(10.5, 10.5), (13.8, 13.8)]);
        }
        Icon::Star => pen.closed(&star()),
        Icon::StarFilled => {
            let points = star();
            // A star is not convex, so it is put together from its points.
            for i in (0..10).step_by(2) {
                pen.filled(&[points[(i + 9) % 10], points[i], points[i + 1], (8.0, 8.5)]);
            }
            pen.closed(&points);
        }
        Icon::Close => {
            pen.line(&[(3.8, 3.8), (12.2, 12.2)]);
            pen.line(&[(12.2, 3.8), (3.8, 12.2)]);
        }
        Icon::Check => pen.line(&[(3.0, 8.4), (6.5, 11.9), (13.0, 4.4)]),
        Icon::Warning => {
            pen.closed(&[(8.0, 2.0), (14.6, 13.4), (1.4, 13.4)]);
            pen.line(&[(8.0, 6.3), (8.0, 9.4)]);
            pen.dot(8.0, 11.4, 0.9);
        }
        Icon::Info => {
            pen.circle(8.0, 8.0, 6.2);
            pen.line(&[(8.0, 7.4), (8.0, 11.2)]);
            pen.dot(8.0, 4.9, 0.9);
        }
        Icon::Plus => {
            pen.line(&[(8.0, 2.8), (8.0, 13.2)]);
            pen.line(&[(2.8, 8.0), (13.2, 8.0)]);
        }
        Icon::Minus => pen.line(&[(2.8, 8.0), (13.2, 8.0)]),
        Icon::Forward => pen.line(&[(6.0, 3.4), (10.6, 8.0), (6.0, 12.6)]),
        Icon::Choose => {
            pen.line(&[(5.0, 6.2), (8.0, 3.2), (11.0, 6.2)]);
            pen.line(&[(5.0, 9.8), (8.0, 12.8), (11.0, 9.8)]);
        }
        Icon::Out => {
            pen.line(&[
                (6.4, 3.2),
                (3.2, 3.2),
                (3.2, 12.8),
                (12.8, 12.8),
                (12.8, 9.6),
            ]);
            pen.line(&[(7.4, 8.6), (13.2, 2.8)]);
            pen.line(&[(9.4, 2.8), (13.2, 2.8), (13.2, 6.6)]);
        }
        Icon::Refresh => {
            pen.arc((7.6, 8.0), 5.4, 22.0, 315.0);
            pen.line(&[(11.4, 4.2), (13.9, 6.6)]);
            pen.line(&[(13.9, 2.8), (13.9, 6.6), (10.1, 6.6)]);
        }
        Icon::Play => pen.filled(&[(4.6, 2.6), (13.4, 8.0), (4.6, 13.4)]),
        Icon::Pause => {
            pen.block([3.8, 3.0, 6.6, 13.0], 1.0);
            pen.block([9.4, 3.0, 12.2, 13.0], 1.0);
        }
        Icon::Stop => pen.block([3.4, 3.4, 12.6, 12.6], 2.0),
        Icon::Blocked => {
            pen.circle(8.0, 8.0, 6.0);
            pen.line(&[(3.9, 12.1), (12.1, 3.9)]);
        }
        Icon::Trash => {
            pen.line(&[(2.8, 4.4), (13.2, 4.4)]);
            pen.line(&[(6.1, 4.4), (6.1, 2.4), (9.9, 2.4), (9.9, 4.4)]);
            pen.line(&[(4.2, 4.4), (4.9, 13.6), (11.1, 13.6), (11.8, 4.4)]);
        }
        Icon::Bolt => pen.closed(&[
            (9.2, 1.6),
            (3.2, 9.2),
            (7.4, 9.2),
            (6.8, 14.4),
            (12.8, 6.8),
            (8.6, 6.8),
        ]),
        Icon::Key => {
            pen.circle(5.2, 10.8, 3.2);
            pen.line(&[(7.6, 8.4), (13.8, 2.2)]);
            pen.line(&[(11.0, 5.0), (13.2, 7.2)]);
        }
        Icon::Clock => {
            pen.circle(8.0, 8.0, 6.0);
            pen.line(&[(8.0, 4.4), (8.0, 8.2), (10.8, 9.6)]);
        }
        Icon::Expand => {
            pen.line(&[(9.4, 2.6), (13.4, 2.6), (13.4, 6.6)]);
            pen.line(&[(13.2, 2.8), (9.4, 6.6)]);
            pen.line(&[(6.6, 13.4), (2.6, 13.4), (2.6, 9.4)]);
            pen.line(&[(2.8, 13.2), (6.6, 9.4)]);
        }
        Icon::Shrink => {
            pen.line(&[(9.6, 2.6), (9.6, 6.4), (13.4, 6.4)]);
            pen.line(&[(9.8, 6.2), (13.6, 2.4)]);
            pen.line(&[(6.4, 13.4), (6.4, 9.6), (2.6, 9.6)]);
            pen.line(&[(6.2, 9.8), (2.4, 13.6)]);
        }
        Icon::Report => {
            pen.line(&[
                (9.2, 1.8),
                (3.2, 1.8),
                (3.2, 14.2),
                (12.8, 14.2),
                (12.8, 5.4),
            ]);
            pen.line(&[(12.8, 5.4), (9.2, 1.8), (9.2, 5.4), (12.8, 5.4)]);
            pen.line(&[(5.8, 8.6), (10.2, 8.6)]);
            pen.line(&[(5.8, 11.2), (10.2, 11.2)]);
        }
        Icon::Earnings => {
            pen.block([2.4, 8.8, 5.2, 13.6], 0.8);
            pen.block([6.6, 5.6, 9.4, 13.6], 0.8);
            pen.block([10.8, 2.4, 13.6, 13.6], 0.8);
        }
        Icon::Contract => {
            pen.line(&[(2.0, 11.6), (5.0, 11.6)]);
            pen.line(&[(5.0, 11.6), (13.4, 3.2)]);
            pen.line(&[(11.4, 1.8), (14.2, 4.6), (7.2, 11.8), (3.6, 12.6)]);
            pen.line(&[(2.0, 14.2), (13.8, 14.2)]);
        }
        Icon::Capital => {
            pen.closed(&[(8.0, 2.0), (14.0, 5.2), (8.0, 8.4), (2.0, 5.2)]);
            pen.line(&[(2.2, 8.2), (8.0, 11.2), (13.8, 8.2)]);
            pen.line(&[(2.2, 11.2), (8.0, 14.2), (13.8, 11.2)]);
        }
        Icon::Dividend => {
            pen.circle(8.0, 8.0, 6.0);
            pen.line(&[
                (4.8, 5.6),
                (6.2, 10.6),
                (8.0, 6.2),
                (9.8, 10.6),
                (11.2, 5.6),
            ]);
        }
        Icon::Owner => {
            pen.circle(8.0, 5.0, 2.8);
            pen.arc((8.0, 14.6), 5.4, 190.0, 350.0);
        }
        Icon::Notice => {
            pen.line(&[
                (3.0, 6.2),
                (3.0, 9.4),
                (5.6, 9.4),
                (12.4, 13.0),
                (12.4, 2.6),
            ]);
            pen.line(&[(12.4, 2.6), (5.6, 6.2), (3.0, 6.2)]);
            pen.line(&[(5.4, 9.8), (6.4, 13.4)]);
        }
        Icon::Other => {
            for x in [3.4, 8.0, 12.6] {
                pen.dot(x, 8.0, 1.35);
            }
        }
        Icon::Sparkle => {
            pen.sparkle((6.6, 9.0), 6.2);
            pen.sparkle((12.9, 3.4), 2.9);
        }
        Icon::Send => {
            pen.line(&[(8.0, 13.2), (8.0, 3.0)]);
            pen.line(&[(3.8, 7.2), (8.0, 3.0), (12.2, 7.2)]);
        }
    }
}

/// The direction of a change, which also tells it without colors.
pub fn paint_arrow(painter: &Painter, center: Pos2, size: f32, is_up: bool, color: Color32) {
    let (half, height) = (size * 0.5, size * 0.42);
    let way = if is_up { -1.0 } else { 1.0 };
    let tip = center + vec2(0.0, way * height);
    let base = center.y - way * height;
    painter.add(Shape::convex_polygon(
        vec![
            tip,
            pos2(center.x + half, base),
            pos2(center.x - half, base),
        ],
        color,
        Stroke::NONE,
    ));
}

/// A line that runs out before both ends of its strokes, for what is not real.
pub fn paint_hatching(painter: &Painter, rect: Rect, color: Color32, step: f32) {
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        let ends = [
            pos2(x, rect.bottom()),
            pos2(x, rect.bottom()) + Vec2::new(rect.height(), -rect.height()),
        ];
        painter.line_segment(ends, Stroke::new(1.0, color));
        x += step;
    }
}
