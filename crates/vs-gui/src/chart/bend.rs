//! A line that turns into the one that takes its place.

use std::sync::Arc;

use eframe::egui::{Id, Pos2, Rect, Ui, lerp};

use crate::ui::motion::{self, Spring};

/// Into how many parts a line is cut on its way.
const PARTS: usize = 320;

/// What is known about a place with a line.
#[derive(Clone)]
struct Place {
    subject: Id,
    /// The line of the last frame and the one that it comes from, both from the corner of the
    /// place.
    drawn: Arc<Vec<Pos2>>,
    before: Option<Arc<Vec<Pos2>>>,
}

pub struct Bent {
    pub line: Vec<Pos2>,
    /// How far it has come, for what belongs to the new line alone.
    pub way: f32,
}

/// Where the line is now. All lines with the same `place` turn into each other, and `subject` is
/// what this one is about.
pub fn bend(ui: &Ui, place: Id, subject: Id, rect: Rect, line: Vec<Pos2>) -> Bent {
    let known: Option<Place> = ui.data(|data| data.get_temp(place));
    let before = known.and_then(|known| {
        if known.subject == subject {
            known.before
        } else {
            Some(known.drawn)
        }
    });
    let before = before.filter(|before| before.len() > 1 && line.len() > 1);
    let way = match before {
        Some(_) => motion::appear(ui.ctx(), subject.with("bend"), Spring::BEND),
        None => 1.0,
    };
    let before = before.filter(|_| way < 1.0);
    let corner = rect.min.to_vec2();
    let line = match &before {
        Some(before) => {
            let parts = (0..=PARTS).map(|i| i as f32 / PARTS as f32);
            let parts = parts.map(|share| {
                let (from, to) = (at(before, share) + corner, at(&line, share));
                from.lerp(to, way)
            });
            parts.collect()
        }
        None => line,
    };
    let now = Place {
        subject,
        drawn: Arc::new(line.iter().map(|point| *point - corner).collect()),
        before,
    };
    ui.data_mut(|data| data.insert_temp(place, now));
    Bent { line, way }
}

/// The point of a line after that share of its width. It goes from left to right.
fn at(line: &[Pos2], share: f32) -> Pos2 {
    let (first, last) = (line[0], line[line.len() - 1]);
    let x = lerp(first.x..=last.x, share);
    let after = line.partition_point(|point| point.x < x);
    let after = after.clamp(1, line.len() - 1);
    let (a, b) = (line[after - 1], line[after]);
    let width = (b.x - a.x).max(1e-6);
    a.lerp(b, ((x - a.x) / width).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;

    use super::*;

    #[test]
    fn a_line_is_cut_by_its_width() {
        let line = [pos2(0.0, 0.0), pos2(1.0, 10.0), pos2(4.0, 40.0)];
        assert_eq!(at(&line, 0.0), line[0]);
        assert_eq!(at(&line, 0.25), line[1]);
        assert_eq!(at(&line, 0.5), pos2(2.0, 20.0));
        assert_eq!(at(&line, 1.0), line[2]);
    }
}
