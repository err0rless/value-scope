//! Lines of text. Numbers have digits of the same width, so columns line up.

use std::sync::Arc;

use eframe::egui::{
    Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Ui, Vec2,
    text::{LayoutJob, LayoutSection, TextFormat, TextWrapping},
    vec2,
};

use crate::theme;

/// One line. Its color is chosen when it is painted.
pub fn line(ui: &Ui, text: &str, font: FontId) -> Arc<Galley> {
    elided(ui, text, font, f32::INFINITY)
}

/// One line that ends with an ellipsis where the room does.
pub fn elided(ui: &Ui, text: &str, font: FontId, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), font, Color32::PLACEHOLDER);
    job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
    ui.fonts_mut(|f| f.layout_job(job))
}

/// At most that many lines.
pub fn wrapped(ui: &Ui, text: &str, font: FontId, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.into(), font, Color32::PLACEHOLDER, width.max(1.0));
    job.wrap.max_rows = rows;
    ui.fonts_mut(|f| f.layout_job(job))
}

/// Text that is read line by line, with more room between them.
pub fn prose(ui: &Ui, text: &str, font: FontId, width: f32) -> Arc<Galley> {
    let height = leading(font.size);
    let mut job = LayoutJob::simple(text.into(), font, Color32::PLACEHOLDER, width.max(1.0));
    for section in &mut job.sections {
        section.format.line_height = Some(height);
    }
    ui.fonts_mut(|f| f.layout_job(job))
}

/// From one line of such a text to the next.
pub fn leading(size: f32) -> f32 {
    (size * 1.45).round()
}

/// A number with its unit. Pretendard has narrow ones, and egui doesn't know the feature
/// of the font that makes all digits equally wide, so each gets the room of the widest.
pub fn number(ui: &Ui, text: &str, font: FontId) -> Arc<Galley> {
    ui.fonts_mut(|fonts| {
        let widths: [f32; 10] =
            std::array::from_fn(|i| fonts.glyph_width(&font, char::from(b'0' + i as u8)));
        let widest = widths.into_iter().fold(0.0, f32::max);
        let mut job = LayoutJob {
            text: text.into(),
            ..Default::default()
        };
        job.wrap.max_width = f32::INFINITY;
        let format = TextFormat::simple(font, Color32::PLACEHOLDER);
        // What the digit before has left of its room.
        let mut rest = 0.0;
        let mut start = 0;
        let mut push = |range: std::ops::Range<usize>, leading_space: f32| {
            job.sections.push(LayoutSection {
                leading_space,
                byte_range: range,
                format: format.clone(),
            });
        };
        for (i, c) in text.char_indices() {
            let Some(digit) = c.to_digit(10) else {
                continue;
            };
            let free = widest - widths[digit as usize];
            if start < i {
                push(start..i, rest);
                rest = 0.0;
            }
            push(i..i + 1, rest + free / 2.0);
            rest = free / 2.0;
            start = i + 1;
        }
        if start < text.len() {
            push(start..text.len(), rest);
        }
        fonts.layout_job(job)
    })
}

/// A number in the largest size that fits, down to `least`.
pub fn fitted_number(
    ui: &Ui,
    text: &str,
    font: fn(f32) -> FontId,
    size: f32,
    least: f32,
    width: f32,
) -> Arc<Galley> {
    let galley = number(ui, text, font(size));
    if galley.size().x <= width {
        return galley;
    }
    let smaller = (size * width / galley.size().x * 2.0).floor() / 2.0;
    let galley = number(ui, text, font(smaller.clamp(least, size)));
    if galley.size().x <= width {
        return galley;
    }
    elided(ui, text, font(least), width)
}

/// Where the parts of a line stand, by their upper left corners.
pub type Line = Vec<(Pos2, Arc<Galley>)>;

/// A line of one part with its anchor at that place.
pub fn placed(at: Pos2, anchor: Align2, galley: Arc<Galley>) -> Line {
    vec![(anchor.anchor_size(at, galley.size()).min, galley)]
}

/// The one big number of a page, from the left edge on and centered in the height of the
/// place. It gets smaller where it doesn't fit. Its unit is smaller than the digits.
pub fn display(ui: &Ui, place: Rect, text: &str, size: f32) -> Line {
    /// Large letters need less space between them.
    const TIGHT: f32 = -0.032;
    const UNIT: f32 = 0.55;
    /// What egui still draws without the edges of the letters getting soft.
    const LEAST: f32 = 18.0;
    let end = text.trim_end_matches(|c: char| c.is_alphabetic()).len();
    let (number, unit) = text.split_at(end);
    let lay_out = |size: f32| {
        let part = |text: &str, size: f32| {
            let mut job = LayoutJob::simple_singleline(
                text.into(),
                theme::semibold(size),
                Color32::PLACEHOLDER,
            );
            for section in &mut job.sections {
                section.format.extra_letter_spacing = TIGHT * size;
            }
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let parts = [part(number, size), part(unit, size * UNIT)];
        let width: f32 = parts.iter().map(|part| part.size().x).sum();
        (parts, width + 0.04 * size)
    };
    let (mut parts, mut width) = lay_out(size);
    if width > place.width() {
        let smaller = (size * place.width() / width).floor().max(LEAST);
        (parts, width) = lay_out(smaller);
        if width > place.width() {
            let whole = elided(ui, text, theme::semibold(LEAST), place.width());
            return placed(place.left_center(), Align2::LEFT_CENTER, whole);
        }
    }
    let [number, unit] = parts;
    // A digit has some space in front of it, which would be seen below the line above.
    let has_digits = text.contains(|c: char| c.is_ascii_digit());
    let inset = if has_digits {
        0.04 * number.size().y
    } else {
        0.0
    };
    let at = place.left_center() - vec2(inset, 0.0);
    let below = baseline(&number) - baseline(&unit);
    let rect = Align2::LEFT_CENTER.anchor_size(at, number.size());
    let mut line = vec![(rect.min, number)];
    if unit.size().x > 0.0 {
        let at = rect.right_top() + vec2(0.04 * rect.height(), below);
        line.push((at, unit));
    }
    line
}

/// A value from `left` on, with its unit in smaller letters on the same line. Both get smaller
/// where they don't fit.
pub fn paint_with_unit(
    ui: &Ui,
    left: Pos2,
    text: &str,
    [size, unit_size]: [f32; 2],
    width: f32,
    color: Color32,
) -> Rect {
    let end = text.trim_end_matches(['배', '%', '주']).len();
    let (digits, unit) = text.split_at(end);
    // Words have no unit.
    let (digits, unit) = match digits.ends_with(|c: char| c.is_ascii_digit()) {
        true => (digits, unit),
        false => (text, ""),
    };
    let unit = line(ui, unit, theme::regular(unit_size));
    let space = if unit.size().x > 0.0 { 2.0 } else { 0.0 };
    let room = width - unit.size().x - space;
    let digits = fitted_number(ui, digits, theme::semibold, size, 11.0, room);
    let rest = baseline(&digits) - baseline(&unit);
    let rect = put(ui.painter(), left, Align2::LEFT_CENTER, digits, color);
    if space == 0.0 {
        return rect;
    }
    let at = rect.right_top() + Vec2::new(space, rest);
    rect.union(put(ui.painter(), at, Align2::LEFT_TOP, unit, color))
}

/// How far the letters stand below the upper edge.
fn baseline(galley: &Galley) -> f32 {
    let row = galley.rows.first();
    let letter = row.and_then(|row| Some(row.pos.y + row.glyphs.first()?.pos.y));
    letter.unwrap_or(0.0)
}

/// Paints a galley with its anchor at that place.
pub fn put(
    painter: &Painter,
    at: Pos2,
    anchor: Align2,
    galley: Arc<Galley>,
    color: Color32,
) -> Rect {
    let rect = anchor.anchor_size(at, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// Lays a line out and paints it. Returns its place.
pub fn paint(ui: &Ui, at: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32) -> Rect {
    let galley = line(ui, text, font);
    put(ui.painter(), at, anchor, galley, color)
}

/// The same for a number.
pub fn paint_number(
    ui: &Ui,
    at: Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let galley = number(ui, text, font);
    put(ui.painter(), at, anchor, galley, color)
}

/// Paints a line from `left` on, centered at that height. Returns its place and whether
/// something did not fit.
pub fn paint_elided(
    ui: &Ui,
    left: Pos2,
    width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> (Rect, bool) {
    let galley = elided(ui, text, font, width);
    let is_cut = galley.elided;
    let rect = put(ui.painter(), left, Align2::LEFT_CENTER, galley, color);
    (rect, is_cut)
}

/// A short line above a text, as part of the layout.
pub fn title(ui: &mut Ui, text: &str) {
    let galley = elided(ui, text, theme::semibold(15.0), ui.available_width());
    let (rect, _) = ui.allocate_exact_size(galley.size(), eframe::egui::Sense::hover());
    ui.painter().galley(rect.min, galley, theme::text());
}

/// Text that wraps, as part of the layout.
pub fn paragraph(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Rect {
    let width = ui.available_width();
    let galley = prose(ui, text, theme::regular(size), width);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(width, galley.size().y),
        eframe::egui::Sense::hover(),
    );
    response.widget_info(|| {
        eframe::egui::WidgetInfo::labeled(eframe::egui::WidgetType::Label, true, text)
    });
    ui.painter().galley(rect.min, galley, color);
    rect
}
