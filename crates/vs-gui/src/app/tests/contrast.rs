//! Whether everything can be read: on the surfaces, on glass above anything, and every piece
//! of text that is really on the screen.

use eframe::egui::epaint::{ClippedShape, TextShape};
use eframe::egui::{Color32, Rect, Rgba, Shape, vec2};

use super::tour::tour;
use super::*;
use crate::ui::chrome;

/// As defined by the guidelines for accessible pages.
pub fn contrast(text: Color32, below: Color32) -> f32 {
    let light = |color: Color32| {
        let color = Rgba::from(color);
        0.2126 * color.r() + 0.7152 * color.g() + 0.0722 * color.b() + 0.05
    };
    let (text, below) = (light(text), light(below));
    text.max(below) / text.min(below)
}

/// Words of one color in one line.
struct Words {
    text: String,
    place: Rect,
    color: Color32,
    /// Where the part of the page begins that they scroll with.
    top: f32,
}

/// What of the text can be seen.
fn words(shape: &TextShape, clip: Rect, window: Rect, found: &mut Vec<Words>) {
    // Whatever scrolls goes on down to the end of the window.
    let top = match clip.bottom() >= window.bottom() {
        true => clip.top(),
        false => window.top(),
    };
    for placed in &shape.galley.rows {
        let origin = shape.pos + placed.pos.to_vec2();
        let mesh = &placed.row.visuals.mesh;
        let mut last: Option<Words> = None;
        for glyph in &placed.row.glyphs {
            let Some(vertex) = mesh.vertices.get(glyph.first_vertex as usize) else {
                continue;
            };
            let color = match vertex.color {
                Color32::PLACEHOLDER => shape.fallback_color,
                color => color,
            };
            let color = shape.override_text_color.unwrap_or(color);
            let color = color.gamma_multiply(shape.opacity_factor);
            // About as high as a letter without the parts that few letters have.
            let base = origin + glyph.pos.to_vec2();
            let height = 0.7 * glyph.font_ascent;
            let place = Rect::from_min_max(
                base - vec2(0.0, height),
                base + vec2(glyph.advance_width, 0.0),
            );
            if !clip.contains_rect(place) {
                continue;
            }
            match &mut last {
                Some(words) if words.color == color => {
                    words.text.push(glyph.chr);
                    words.place = words.place.union(place);
                }
                _ => {
                    let words = Words {
                        text: glyph.chr.to_string(),
                        place,
                        color,
                        top,
                    };
                    found.extend(last.replace(words));
                }
            }
        }
        found.extend(last);
    }
}

/// Takes all text out of the shape.
fn take_words(shape: &mut Shape, clip: Rect, window: Rect, found: &mut Vec<Words>) {
    match shape {
        Shape::Vec(list) => {
            let list = list.iter_mut();
            list.for_each(|shape| take_words(shape, clip, window, found));
        }
        Shape::Text(text) => {
            words(text, clip, window, found);
            *shape = Shape::Noop;
        }
        _ => {}
    }
}

/// Every text of the last frame with the color that is the hardest to read it on.
/// The last one is whether it belongs to the page, and not to what floats above.
fn read(hand: &Hand, screen: &Screen) -> Vec<(Words, Color32, bool)> {
    let ctx = &hand.harness.ctx;
    let window = ctx.content_rect();
    let output = hand.harness.output();
    let scale = output.pixels_per_point;
    let shapes = &output.shapes;
    // From one look at everything to the next, glass shows what was painted before it.
    let is_capture = |clipped: &ClippedShape| match &clipped.shape {
        Shape::Callback(callback) => callback.rect == window,
        _ => false,
    };
    let captures = (0..shapes.len()).filter(|&i| is_capture(&shapes[i]));
    let mut ends: Vec<usize> = captures.chain([shapes.len()]).collect();
    ends.dedup();
    let mut result = Vec::new();
    let mut start = 0;
    for (layer, end) in ends.into_iter().enumerate() {
        let mut part = shapes[..end].to_vec();
        let mut found = Vec::new();
        for clipped in &mut part[start..] {
            let clip = clipped.clip_rect.intersect(window);
            take_words(&mut clipped.shape, clip, window, &mut found);
        }
        start = end;
        if found.is_empty() {
            continue;
        }
        let pixels = screen.draw_shapes(ctx, part, scale);
        let whole = screen.draw_shapes(ctx, shapes[..end].to_vec(), scale);
        let width = (window.width() * scale).round() as usize;
        for words in found {
            let place = words.place * scale;
            let (left, right) = (place.left() as usize, place.right() as usize);
            let (top, bottom) = (place.top() as usize, place.bottom() as usize);
            let places = (top..bottom)
                .flat_map(|y| (left..right.min(width)).map(move |x| (y * width + x) * 4))
                .filter(|i| i + 4 <= pixels.len());
            let places: Vec<usize> = places.collect();
            // Something else may lie above it, such as the date at the crosshair.
            if places.iter().all(|&i| pixels[i..i + 3] == whole[i..i + 3]) {
                continue;
            }
            let color = |i: usize| Color32::from_rgb(pixels[i], pixels[i + 1], pixels[i + 2]);
            let mut below: Vec<Color32> = places.into_iter().map(color).collect();
            below.sort_by(|a, b| contrast(words.color, *a).total_cmp(&contrast(words.color, *b)));
            // A line that crosses the text is no surface.
            let worst = below[below.len() / 8];
            result.push((words, worst, layer == 0));
        }
    }
    result
}

/// Words that stand where a page fades out, above and below.
fn is_fading(words: &Words, window: Rect) -> bool {
    let rest = window.with_max_y(window.bottom() - chrome::COVERED - 8.0);
    !rest.with_min_y(words.top + 26.0).contains_rect(words.place)
}

#[test]
fn every_text_can_be_read_by_day() {
    every_text_can_be_read(Appearance::Light);
}

#[test]
fn every_text_can_be_read_at_night() {
    every_text_can_be_read(Appearance::Dark);
}

fn every_text_can_be_read(appearance: Appearance) {
    if Screen::new([8, 8]).is_none() {
        return eprintln!("skipped, there is no EGL");
    }
    tour(
        in_look(appearance),
        crate::LEAST,
        true,
        |_, hand, screen| {
            let window = hand.harness.ctx.content_rect();
            let controls = hand.controls();
            let mut wrong = Vec::new();
            for (words, below, is_page) in read(hand, screen.unwrap()) {
                let found = contrast(words.color, below);
                let is_hidden = is_page && is_fading(&words, window);
                let is_label = controls.iter().any(|c| c.contains_rect(words.place));
                let needed = match is_label || words.color != theme::text() {
                    true => 4.5,
                    false => 7.0,
                };
                if found < needed && !is_hidden {
                    wrong.push(format!(
                        "{found:.2} {:?} {:?} on {below:?} at {:?}",
                        words.text, words.color, words.place
                    ));
                }
            }
            wrong
        },
    );
}
