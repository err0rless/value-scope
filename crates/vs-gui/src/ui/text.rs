//! Lines of text. Numbers have digits of the same width, so columns line up.

use std::sync::Arc;

use eframe::egui::{
    Align, Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Ui, Vec2,
    text::{LayoutJob, LayoutSection, TextFormat, TextWrapping},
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
    (size * 1.5).round()
}

/// The same around a middle. It is painted from there on to both sides.
pub fn centered(ui: &Ui, text: &str, font: FontId, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.into(), font, Color32::PLACEHOLDER, width.max(1.0));
    job.wrap.max_rows = rows;
    job.halign = Align::Center;
    ui.fonts_mut(|f| f.layout_job(job))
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
    let galley = elided(ui, text, theme::semibold(14.5), ui.available_width());
    let (rect, _) = ui.allocate_exact_size(galley.size(), eframe::egui::Sense::hover());
    ui.painter().galley(rect.min, galley, theme::TEXT);
}

/// Text that wraps, as part of the layout.
pub fn paragraph(ui: &mut Ui, text: &str, size: f32, color: Color32) -> Rect {
    let width = ui.available_width();
    let galley = wrapped(ui, text, theme::regular(size), width, usize::MAX);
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
