//! Own amounts that are hidden: digits that are out of focus. What is blurred are always the same
//! made-up ones, so nobody can get the real ones back or count them.

use eframe::egui::epaint::TextShape;
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{
    Color32, ColorImage, Context, LayerId, Plugin, Pos2, Rect, Shape, TextureHandle,
    TextureOptions, pos2, text::TextFormat, vec2,
};

use vs_core::{Phrase, phrase};

use crate::format::own::{self, MASK};
use crate::theme;

/// Puts blurred digits wherever there is a mask in a text.
#[derive(Default)]
pub struct Frost {
    /// Of every kind, once something has been hidden.
    blurs: Option<[TextureHandle; 3]>,
}

/// What is blurred. All lengths are parts of the size of the letters.
struct Kind {
    digits: Phrase,
    /// How much room they get.
    length: f32,
    /// How far they are out of focus. Small ones could be read with less.
    blur: f32,
}

/// The one big number of a page, an amount that stands alone, and one within a sentence, which
/// shouldn't need another line because of it.
const KINDS: [Kind; 3] = [
    Kind {
        digits: phrase("38,524,096", "38,524,096"),
        length: 5.5,
        blur: 0.2,
    },
    Kind {
        digits: phrase("385만원", "$38.5K"),
        length: 3.4,
        blur: 0.26,
    },
    Kind {
        digits: phrase("385", "385"),
        length: 1.5,
        blur: 0.26,
    },
];
/// From this size on a number is the big one.
const BIG: f32 = 40.0;
const STRENGTH: f32 = 0.9;
/// How wide a dot of a mask is.
const DOT: f32 = 0.465;

// Of the picture of the digits, whose letters have that many pixels.
const LETTER: f32 = 64.0;
/// How far it goes above and below the line on which they stand, without the blur.
const ABOVE: f32 = 0.9;
const BELOW: f32 = 0.25;

fn kind(text: &str, size: f32) -> usize {
    match text == MASK {
        true if size >= BIG => 0,
        true => 1,
        false => 2,
    }
}

/// How far the blur goes around the digits.
fn margin(kind: &Kind) -> f32 {
    3.0 * kind.blur
}

/// The dots of a mask in this text only keep its place. They are also what screen readers look
/// for.
pub fn mask(text: &str, around: &TextFormat) -> TextFormat {
    let size = around.font_id.size;
    let length = KINDS[kind(text, size)].length;
    TextFormat {
        font_id: theme::regular(size),
        extra_letter_spacing: (length / MASK.chars().count() as f32 - DOT) * size,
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
            if masked.is_empty() {
                continue;
            }
            // Not before: the fonts are only there once a page has been drawn with them.
            let blurs = self.blurs.get_or_insert_with(|| {
                KINDS.each_ref().map(|kind| {
                    let image = blurred(ctx, kind);
                    ctx.load_texture(kind.digits.korean, image, TextureOptions::LINEAR)
                })
            });
            for (i, text) in masked {
                let frosted = frosted(text, blurs);
                ctx.graphics_mut(|graphics| {
                    let list = graphics.entry(layer);
                    list.mutate_shape(i, |shape| shape.shape = Shape::Vec(frosted));
                });
            }
        }
    }
}

/// The text, and blurred digits at each of its masks.
fn frosted(text: TextShape, blurs: &[TextureHandle; 3]) -> Vec<Shape> {
    let galley = text.galley.clone();
    let dot = MASK.chars().next();
    let count = MASK.chars().count();
    let parts = galley.job.sections.iter();
    let sizes = parts.filter(|part| galley.job.text.get(part.byte_range.clone()) == Some(MASK));
    let mut sizes = sizes.map(|part| part.format.font_id.size);
    let mut shapes = Vec::new();
    for row in &galley.rows {
        let dots = row.glyphs.iter().filter(|glyph| Some(glyph.chr) == dot);
        for first in dots.step_by(count) {
            let Some(size) = sizes.next() else { break };
            let kind = kind(galley.text(), size);
            let (blur, kind) = (&blurs[kind], &KINDS[kind]);
            let around = margin(kind);
            let base = text.pos + row.pos.to_vec2() + first.pos.to_vec2();
            let rect = Rect::from_min_max(
                base - vec2(around, ABOVE + around) * size,
                base + vec2(kind.length + around, BELOW + around) * size,
            );
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            let color = theme::text().gamma_multiply(STRENGTH * text.opacity_factor);
            shapes.push(Shape::image(blur.id(), rect, whole, color));
        }
    }
    shapes.push(text.into());
    shapes
}

/// A white picture of the digits, out of focus.
fn blurred(ctx: &Context, kind: &Kind) -> ColorImage {
    let scale = ctx.pixels_per_point();
    let font = theme::semibold(LETTER / scale);
    let (galley, atlas) = ctx.fonts_mut(|fonts| {
        let galley = fonts.layout_no_wrap(kind.digits.into(), font, Color32::WHITE);
        (galley, fonts.image())
    });
    let around = margin(kind);
    let width = (galley.size().x * scale + 2.0 * around * LETTER).ceil() as usize;
    let height = ((ABOVE + BELOW + 2.0 * around) * LETTER).ceil() as usize;
    let mut light = vec![0.0; width * height];
    for glyph in galley.rows.iter().flat_map(|row| &row.glyphs) {
        let (place, from) = (glyph.uv_rect, glyph.uv_rect.min.map(usize::from));
        let left = (glyph.pos.x + place.offset.x) * scale + around * LETTER;
        let top = place.offset.y * scale + (ABOVE + around) * LETTER;
        let (left, top) = (left.round() as usize, top.round() as usize);
        for y in from[1]..usize::from(place.max[1]) {
            for x in from[0]..usize::from(place.max[0]) {
                let at = (top + y - from[1]) * width + left + x - from[0];
                if let Some(light) = light.get_mut(at) {
                    *light += f32::from(atlas[(x, y)].a());
                }
            }
        }
    }
    let light = spread(&light, width, kind.blur * LETTER);
    let light = spread(&light, height, kind.blur * LETTER);
    let pixels = light.iter().map(|light| {
        let light = light.round().min(255.0) as u8;
        Color32::from_rgba_premultiplied(light, light, light, light)
    });
    ColorImage::new([width, height], pixels.collect())
}

/// Spreads the light within each row by a bell curve. Rows become columns, so that doing it twice
/// gives the whole blur.
fn spread(light: &[f32], width: usize, blur: f32) -> Vec<f32> {
    let reach = (3.0 * blur).ceil() as usize;
    let bell: Vec<f32> = (0..=2 * reach)
        .map(|i| (-0.5 * ((i as f32 - reach as f32) / blur).powi(2)).exp())
        .collect();
    let sum: f32 = bell.iter().sum();
    let height = light.len() / width;
    let mut result = vec![0.0; light.len()];
    for (y, row) in light.chunks_exact(width).enumerate() {
        for (x, light) in row.iter().enumerate().filter(|(_, light)| **light > 0.0) {
            for (i, share) in bell.iter().enumerate() {
                let Some(x) = (x + i).checked_sub(reach).filter(|x| *x < width) else {
                    continue;
                };
                result[x * height + y] += light * share / sum;
            }
        }
    }
    result
}
