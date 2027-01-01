//! Own amounts that are hidden, as if they stood behind frosted glass: a soft mark where the
//! digits would be. It is the same for every amount, so nobody can tell how long that is.

use eframe::egui::epaint::{RectShape, TextShape};
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{Color32, Context, LayerId, Plugin, Rect, Shape, pos2, text::TextFormat, vec2};

use crate::format::own::{self, MASK};
use crate::theme;

/// Puts a mark wherever there is a mask in a text.
pub struct Frost;

// All of these are parts of the size of the letters.

/// How long a mark is, and how far the dots of its mask stand apart to make room for it.
const ALONE: [f32; 2] = [3.0, 0.29];
/// The same within a sentence, which shouldn't need another line because of it.
const AMONG_WORDS: [f32; 2] = [1.5, -0.1];
/// Where it is above the line on which the letters stand, and how high. That is as high as a
/// digit, with the edges.
const MIDDLE: f32 = 0.36;
const HEIGHT: f32 = 0.74;
/// How soft its edges are.
const BLUR: f32 = 0.16;
/// The same in points at most, for the one big number of a page.
const MOST: f32 = 9.0;
const STRENGTH: f32 = 0.17;

fn measures(text: &str) -> [f32; 2] {
    match text == MASK {
        true => ALONE,
        false => AMONG_WORDS,
    }
}

/// The dots of a mask in this text only keep its place. They are also what screen readers look
/// for.
pub fn mask(text: &str, around: &TextFormat) -> TextFormat {
    let size = around.font_id.size;
    let [_, apart] = measures(text);
    TextFormat {
        font_id: theme::regular(size),
        extra_letter_spacing: apart * size,
        color: Color32::TRANSPARENT,
        ..around.clone()
    }
}

impl Plugin for Frost {
    fn debug_name(&self) -> &'static str {
        "frost"
    }

    fn on_end_pass(&mut self, ctx: &Context) {
        if !own::is_hidden() {
            return;
        }
        let mut layers: Vec<LayerId> = ctx.memory(|memory| memory.layer_ids().collect());
        if !layers.contains(&LayerId::background()) {
            layers.push(LayerId::background());
        }
        for layer in layers {
            let masked: Vec<(ShapeIdx, TextShape)> = ctx.graphics(|graphics| {
                let shapes = graphics
                    .get(layer)
                    .into_iter()
                    .flat_map(|l| l.all_entries());
                let texts = shapes
                    .enumerate()
                    .filter_map(|(i, shape)| match &shape.shape {
                        Shape::Text(text) if text.galley.text().contains(MASK) => {
                            Some((ShapeIdx(i), text.clone()))
                        }
                        _ => None,
                    });
                texts.collect()
            });
            for (i, text) in masked {
                let frosted = frosted(text);
                ctx.graphics_mut(|graphics| {
                    let list = graphics.entry(layer);
                    list.mutate_shape(i, |shape| shape.shape = Shape::Vec(frosted));
                });
            }
        }
    }
}

/// The text, and a mark at each of its masks.
fn frosted(text: TextShape) -> Vec<Shape> {
    let galley = text.galley.clone();
    let dot = MASK.chars().next();
    let count = MASK.chars().count();
    let [length, _] = measures(galley.text());
    let parts = galley.job.sections.iter();
    let sizes = parts.filter(|part| galley.job.text.get(part.byte_range.clone()) == Some(MASK));
    let mut sizes = sizes.map(|part| part.format.font_id.size);
    let mut shapes = Vec::new();
    for row in &galley.rows {
        let dots = row.glyphs.iter().filter(|glyph| Some(glyph.chr) == dot);
        for first in dots.step_by(count) {
            let Some(size) = sizes.next() else { break };
            let base = text.pos + row.pos.to_vec2() + first.pos.to_vec2();
            let color = theme::text().gamma_multiply(STRENGTH * text.opacity_factor);
            let middle = pos2(base.x + length / 2.0 * size, base.y - MIDDLE * size);
            let whole = Rect::from_center_size(middle, vec2(length, HEIGHT) * size);
            let blur = (BLUR * size).min(MOST);
            let rect = whole.shrink(blur / 4.0);
            let mark = RectShape::filled(rect, rect.height() / 2.0, color);
            shapes.push(mark.with_blur_width(blur).into());
        }
    }
    shapes.push(text.into());
    shapes
}
