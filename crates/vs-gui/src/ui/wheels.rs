//! What can be shown in two ways, and how it goes from one of them to the other. Texts do so
//! letter by letter, like the wheels of a counter. Both ways are true, and nothing in between
//! is ever made up.

use std::f32::consts::TAU;
use std::sync::Arc;

use eframe::egui::{Color32, Context, Galley, Id, Painter, Rect, lerp};

use super::motion::{self, Spring};
use super::text::Line;

/// How much later the last letter turns than the first one, as a share of the time that one
/// takes.
const WAVE: f32 = 0.7;

/// Which of two ways is shown, and how far it has come there from the other one.
#[derive(Clone, Copy)]
pub struct Turn {
    is_second: bool,
    /// 0 is the first one, 1 the second one.
    way: f32,
}

impl Turn {
    /// Goes on to the wanted one from wherever it is.
    pub fn to(ctx: &Context, id: Id, is_second: bool) -> Self {
        let way = motion::on(ctx, id, is_second, Spring::WHEEL);
        Self { is_second, way }
    }

    /// Where something is that has another place in each of them.
    pub fn place(self, [first, second]: [f32; 2]) -> f32 {
        lerp(first..=second, self.way)
    }

    fn is_over(self) -> bool {
        self.way == f32::from(u8::from(self.is_second))
    }

    /// Something in both ways.
    pub fn faces<T>(self, both: [T; 2]) -> Faces<T> {
        Faces { both, turn: self }
    }
}

/// Something that can be shown in two ways.
pub struct Faces<T> {
    pub both: [T; 2],
    pub turn: Turn,
}

/// Most things have only one.
impl<T: Clone> From<T> for Faces<T> {
    fn from(only: T) -> Self {
        let turn = Turn {
            is_second: false,
            way: 0.0,
        };
        turn.faces([only.clone(), only])
    }
}

impl<T> Faces<T> {
    /// The one that stays.
    pub fn front(&self) -> &T {
        &self.both[usize::from(self.turn.is_second)]
    }
}

impl Faces<String> {
    /// Paints what can be seen. `lay_out` says where the parts of a text stand.
    pub fn paint(&self, painter: &Painter, color: Color32, lay_out: impl Fn(&str) -> Line) {
        let [first, second] = &self.both;
        if self.turn.is_over() || first == second {
            for (at, galley) in lay_out(self.front()) {
                painter.galley(at, galley, color);
            }
            return;
        }
        let lines = [first, second].map(|text| lay_out(text));
        let parts = lines.iter().flatten();
        let whole = parts.fold(Rect::NOTHING, |whole, (at, galley)| {
            whole.union(Rect::from_min_size(*at, galley.size()))
        });
        // From 0 to 1, and for every letter a little later than for the one before it.
        let passed = |x: f32| {
            let share = (x - whole.left()) / whole.width().max(1.0);
            (self.turn.way * (1.0 + WAVE) - share * WAVE).clamp(0.0, 1.0)
        };
        for (line, start) in lines.into_iter().zip([0.0, -1.0]) {
            for (at, galley) in line {
                let away = |x: f32| start + passed(at.x + x);
                painter.galley(at, turned(galley, color, away), color);
            }
        }
    }
}

/// The same letters, each on a wheel of its own. `away` says how far it has turned at a place in
/// the line: 0 is in front, 1 is gone at the top, and -1 has yet to come from below.
fn turned(mut galley: Arc<Galley>, color: Color32, away: impl Fn(f32) -> f32) -> Arc<Galley> {
    for placed in &mut Arc::make_mut(&mut galley).rows {
        let left = placed.pos.x;
        let row = Arc::make_mut(&mut placed.row);
        for glyph in &row.glyphs {
            // A space has nothing that could be seen.
            if glyph.uv_rect.is_nothing() {
                continue;
            }
            let middle = left + glyph.pos.x + glyph.advance_width / 2.0;
            let (sin, cos) = (away(middle) * TAU / 4.0).sin_cos();
            // Half as high as a digit.
            let axis = glyph.pos.y - 0.37 * glyph.font_ascent;
            let radius = 0.36 * glyph.font_height;
            let first = glyph.first_vertex as usize;
            for vertex in row.visuals.mesh.vertices.iter_mut().skip(first).take(4) {
                vertex.pos.y = axis + (vertex.pos.y - axis) * cos - radius * sin;
                vertex.color = color.gamma_multiply(cos * cos);
            }
        }
        let bounds = &mut row.visuals.mesh_bounds;
        *bounds = bounds.expand(bounds.height());
    }
    galley
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wanted_one_stays() {
        let both = ["1,400원", "$1"];
        for way in [0.0, 0.3, 1.0] {
            for is_second in [false, true] {
                let faces = Turn { is_second, way }.faces(both);
                assert_eq!(*faces.front(), both[usize::from(is_second)]);
            }
        }
        let only = Faces::from("$1");
        assert!(*only.front() == "$1" && only.turn.is_over());
    }

    #[test]
    fn a_place_is_exact_at_both_ends() {
        let places = [103.7, 211.3];
        for (way, place) in [0.0, 1.0].into_iter().zip(places) {
            let is_second = way > 0.5;
            assert_eq!(Turn { is_second, way }.place(places), place);
        }
    }
}
