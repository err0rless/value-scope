//! Pages, the trays on them and the rows in those.

use std::hash::Hash;
use std::ops::Range;

use eframe::egui::style::ScrollAnimation;
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Mesh, Painter, Pos2, Rangef,
    Rect, Response, Sense, Shape, Ui, UiBuilder, WidgetInfo, WidgetType, pos2, vec2,
};

use super::chrome;
use super::clicks;
use super::icons::{Icon, paint_icon};
use super::text;
use super::widgets::{Button, Touch, focus_ring, sample_tag};
use super::{inside, scrolling};
use crate::theme;

/// Between the page and the edges of the window.
pub const EDGE: f32 = 20.0;
/// Between trays.
pub const GAP: f32 = 14.0;
/// Between the edge of a tray and its text.
pub const INSET: f32 = 18.0;
/// Rows light up a little outside of their text.
const ROW_INSET: f32 = 8.0;
/// Above the first line of a page.
const TOP: f32 = 16.0;

/// Graphite with light from above, the same on every page.
pub fn canvas(painter: &Painter, window: Rect) {
    let mut mesh = Mesh::default();
    let rows = [
        (window.top(), theme::CANVAS_TOP),
        (window.top() + 0.45 * window.height(), theme::CANVAS),
        (window.bottom(), theme::CANVAS_LOW),
    ];
    for (i, (y, color)) in rows.into_iter().enumerate() {
        mesh.colored_vertex(pos2(window.left(), y), color);
        mesh.colored_vertex(pos2(window.right(), y), color);
        if i > 0 {
            let n = i as u32 * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The color of the canvas at that height.
fn canvas_at(window: Rect, y: f32) -> Color32 {
    let t = ((y - window.top()) / window.height()).clamp(0.0, 1.0);
    if t < 0.45 {
        theme::CANVAS_TOP.lerp_to_gamma(theme::CANVAS, t / 0.45)
    } else {
        theme::CANVAS.lerp_to_gamma(theme::CANVAS_LOW, (t - 0.45) / 0.55)
    }
}

/// The left and right edge of a page that doesn't get wider than that.
pub fn centered(area: Rect, widest: f32) -> Rangef {
    let width = area.width().min(widest);
    let left = (area.center().x - width / 2.0).round();
    Rangef::new(left, left + width)
}

/// Something that scrolls below the bar at the bottom, with its contents in the column. It
/// has its own position for each `salt`. The wheel turns it from everywhere in the window,
/// also from the very edge, where the pointer often rests, and from the panel beside it.
pub fn scroll<R>(
    ui: &mut Ui,
    salt: impl Hash,
    area: Rect,
    column: Rangef,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    const FADE: f32 = 26.0;
    /// The bar that shows where the page is stands beside it.
    const BAR: f32 = 12.0;
    let window = ui.ctx().content_rect();
    let whole = area.with_max_x(area.right() + BAR);
    let is_beside = ui.rect_contains_pointer(window) && !ui.rect_contains_pointer(whole);
    let builder = UiBuilder::new().id_salt("scrolling").max_rect(whole);
    ui.scope_builder(builder, |ui| {
        let scrolled = scrolling(ui, salt)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let top = ui.available_rect_before_wrap().top();
                let column = Rect::from_x_y_ranges(column, top..=top);
                let builder = UiBuilder::new().max_rect(column);
                ui.scope_builder(builder, |ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                    ui.add_space(TOP);
                    let result = add(ui);
                    clicks::watch_height(ui.ctx(), ui.id(), ui.min_rect().height());
                    ui.add_space(chrome::COVERED - GAP + 4.0);
                    // Not before the contents, where a list would take it for itself.
                    if is_beside {
                        let way = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
                        ui.scroll_with_delta_animation(vec2(0.0, way), ScrollAnimation::none());
                    }
                    result
                })
                .inner
            });
        // What goes on above or below the window fades out.
        let hidden = (scrolled.state.offset.y / FADE).min(1.0);
        let above = Rect::from_x_y_ranges(area.x_range(), area.top()..=area.top() + FADE);
        fade_out(ui.painter(), window, above, [0.94 * hidden, 0.0]);
        let below = area.with_min_y(area.bottom() - chrome::COVERED - 16.0);
        fade_out(ui.painter(), window, below, [0.0, 0.5]);
        scrolled.inner
    })
    .inner
}

/// Covers what is below, more or less at the upper and the lower edge.
fn fade_out(painter: &Painter, window: Rect, rect: Rect, cover: [f32; 2]) {
    if cover[0].max(cover[1]) <= 0.0 {
        return;
    }
    let color = |y: f32, share: f32| canvas_at(window, y).gamma_multiply(share);
    let ends = [color(rect.top(), cover[0]), color(rect.bottom(), cover[1])];
    veil(painter, rect, ends);
}

/// Goes from the color at the upper edge to the one at the lower edge.
fn veil(painter: &Painter, rect: Rect, [above, below]: [Color32; 2]) {
    let mut mesh = Mesh::default();
    for (at, color) in [
        (rect.left_top(), above),
        (rect.right_top(), above),
        (rect.left_bottom(), below),
        (rect.right_bottom(), below),
    ] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// The lower part of a tray, which scrolls by itself. The first and the last line that can be
/// seen fade out as long as there is more above and below them.
pub fn list<R>(ui: &mut Ui, salt: impl Hash, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    const ABOVE: f32 = 20.0;
    const BELOW: f32 = 30.0;
    let size = vec2(ui.available_width(), height);
    let area = Rect::from_min_size(ui.cursor().min, size);
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        let scrolled = scrolling(ui, salt)
            .auto_shrink([false, false])
            .show(ui, add);
        let above = scrolled.state.offset.y;
        let below = scrolled.content_size.y - above - area.height();
        // Not over the round corners of the tray.
        let place = area.shrink2(vec2(6.0, 0.0));
        let solid = |share: f32| theme::TRAY.gamma_multiply(0.96 * share.min(1.0));
        if above > 0.0 {
            let place = place.with_max_y(area.top() + ABOVE);
            let ends = [solid(above / ABOVE), Color32::TRANSPARENT];
            veil(ui.painter(), place, ends);
        }
        if below > 0.0 {
            let place = place.with_min_y(area.bottom() - BELOW);
            let ends = [Color32::TRANSPARENT, solid(below / BELOW)];
            veil(ui.painter(), place, ends);
        }
        scrolled.inner
    })
    .inner
}

/// Pressed into the canvas: shade at the upper edge, light on the lower one.
pub fn tray_shape(rect: Rect) -> Shape {
    let round = CornerRadius::from(theme::TRAY_RADIUS);
    Shape::Vec(vec![
        Shape::rect_filled(rect.translate(vec2(0.0, 1.0)), round, theme::TRAY_LIP),
        Shape::rect_filled(rect, round, theme::TRAY_SHADE),
        Shape::rect_filled(rect.with_min_y(rect.top() + 1.5), round, theme::TRAY),
    ])
}

/// A tray as high as its contents, but at least that high.
pub fn tray<R>(ui: &mut Ui, least: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let slot = ui.painter().add(Shape::Noop);
    let width = ui.available_width();
    let inner = ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        ui.set_width(width);
        let result = add(ui);
        let missing = least - ui.min_rect().height();
        if missing > 0.0 {
            ui.add_space(missing);
        }
        result
    });
    ui.painter().set(slot, tray_shape(inner.response.rect));
    inner.inner
}

pub const HEADING: f32 = 48.0;

/// The name of a tray, whether its contents are samples, and its controls at the end.
pub fn heading(ui: &mut Ui, title: &str, is_sample: bool, controls: impl FnOnce(&mut Ui)) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEADING), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title));
    let inner = rect.shrink2(vec2(INSET, 0.0)).translate(vec2(0.0, 1.0));
    let font = theme::semibold(15.0);
    let at = inner.left_center();
    let title = text::paint(ui, at, Align2::LEFT_CENTER, title, font, theme::TEXT);
    if is_sample {
        let place = Rect::from_min_max(pos2(title.right() + 9.0, inner.top()), inner.max);
        let layout = Layout::left_to_right(Align::Center);
        inside(ui, "mark", place, layout, sample_tag);
    }
    let place = inner.with_max_x(inner.right() + 6.0);
    let layout = Layout::right_to_left(Align::Center);
    inside(ui, "controls", place, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        controls(ui);
    });
}

/// Words that end a heading stand in line with what is below it. Only buttons reach a
/// little farther.
pub fn end_with_words(ui: &mut Ui) {
    if ui.min_rect().width() < 1.0 {
        ui.add_space(6.0);
    }
}

/// A quiet line at the end of a heading.
pub fn aside(ui: &mut Ui, text: &str) -> Response {
    end_with_words(ui);
    let galley = text::line(ui, text, theme::regular(12.5));
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    ui.painter().galley(rect.min, galley, theme::QUIET);
    response
}

/// A name and what belongs to it at the other end of the line.
pub fn fact(ui: &mut Ui, label: &str, value: &str, color: Color32) -> Rect {
    let size = vec2(ui.available_width(), 27.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        let text = format!("{label} {value}");
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    let at = rect.left_center();
    let font = theme::regular(13.5);
    let label = text::paint(ui, at, Align2::LEFT_CENTER, label, font, theme::MUTED);
    let room = rect.right() - label.right() - 16.0;
    let galley = text::fitted_number(ui, value, theme::semibold, 14.0, 10.0, room);
    let at = rect.right_center();
    text::put(ui.painter(), at, Align2::RIGHT_CENTER, galley, color);
    rect
}

/// A line between two parts of a tray.
pub fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect.shrink2(vec2(INSET, 0.0)), 0.0, theme::LINE);
}

/// A row that can be clicked. Its contents are painted into the place between the insets.
pub fn row(
    ui: &mut Ui,
    id: impl Hash,
    height: f32,
    name: &str,
    add: impl FnOnce(&mut Ui, Rect, Touch),
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let lit = rect.shrink2(vec2(ROW_INSET, 0.5));
    let response = ui.interact(lit, ui.id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(theme::RADIUS + 1.0);
    ui.painter().rect_filled(lit, round, touch.shade());
    add(ui, rect.shrink2(vec2(INSET, 0.0)), touch);
    focus_ring(ui, &response, lit.shrink(1.0), theme::RADIUS);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Rows of the same height. Of many only those are laid out that can be seen, and a few
/// around them, which the keyboard can reach.
pub fn rows(ui: &mut Ui, count: usize, height: f32, mut add: impl FnMut(&mut Ui, usize)) {
    const MANY: usize = 60;
    const AROUND: usize = 4;
    if count <= MANY {
        for i in 0..count {
            add(ui, i);
        }
        return;
    }
    let top = ui.cursor().top();
    let Range { start, end } = seen(ui.clip_rect(), top, height, count, AROUND);
    ui.add_space(start as f32 * height);
    for i in start..end {
        add(ui, i);
    }
    ui.add_space((count - end) as f32 * height);
}

fn seen(clip: Rect, top: f32, height: f32, count: usize, around: usize) -> Range<usize> {
    let index = |y: f32| ((y - top) / height).floor().max(0.0) as usize;
    let start = index(clip.top()).saturating_sub(around).min(count);
    let end = (index(clip.bottom()) + 1 + around).clamp(start, count);
    start..end
}

/// Says why there is nothing to see, and what could be done about it. Returns whether the
/// button was clicked.
pub fn empty(ui: &mut Ui, height: f32, icon: Icon, text: &str, action: Option<&str>) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    let width = (rect.width() - 2.0 * INSET).min(380.0);
    let galley = text::centered(ui, text, theme::regular(13.5), width, 4);
    // Where there is much room it lies in a dent, like something that has been taken out.
    let (dent, size) = if height >= 240.0 {
        (64.0, 26.0)
    } else {
        (22.0, 22.0)
    };
    let button = if action.is_some() { 46.0 } else { 0.0 };
    let whole = dent + 12.0 + galley.size().y + button;
    let top = rect.center().y - whole / 2.0;
    let x = rect.center().x;
    let middle = pos2(x, top + dent / 2.0);
    if dent > size {
        let painter = ui.painter();
        let radius = dent / 2.0;
        painter.circle_filled(middle + vec2(0.0, 1.0), radius, theme::TRAY_LIP);
        painter.circle_filled(middle, radius, theme::TRAY_SHADE);
    }
    paint_icon(ui.painter(), middle, size, icon, theme::FAINT);
    let at = pos2(x, top + dent + 12.0);
    ui.painter().galley(at, galley, theme::MUTED);
    let Some(action) = action else {
        return false;
    };
    let button = Button::new(action);
    let size = vec2(button.wanted(ui), theme::CONTROL_HEIGHT);
    let place = Align2::CENTER_BOTTOM.anchor_size(pos2(x, top + whole), size);
    let salt = ("empty", text);
    inside(ui, salt, place, Layout::default(), |ui| {
        button.show(ui).clicked()
    })
}

/// Columns of a page next to each other, as high as the highest.
pub fn columns<R>(ui: &mut Ui, widths: &[f32], add: impl FnOnce(&mut [Ui]) -> R) -> R {
    let top = ui.cursor().min;
    let mut left = top.x;
    let mut all: Vec<Ui> = widths
        .iter()
        .enumerate()
        .map(|(i, width)| {
            let rect = Rect::from_min_size(pos2(left, top.y), vec2(*width, 0.0));
            left += width + GAP;
            let builder = UiBuilder::new().id_salt(("column", i)).max_rect(rect);
            ui.new_child(builder.layout(Layout::top_down(Align::Min)))
        })
        .collect();
    let result = add(&mut all);
    let bottom = all.iter().map(|ui| ui.min_rect().bottom());
    let bottom = bottom.fold(top.y, f32::max);
    let right = left - GAP;
    ui.allocate_rect(Rect::from_min_max(top, pos2(right, bottom)), Sense::hover());
    result
}

/// The place for something at the end of a row, which has controls of its own.
pub fn at_end<R>(
    ui: &mut Ui,
    id: Id,
    right: Pos2,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let size = vec2(width, theme::CONTROL_HEIGHT);
    let place = Align2::RIGHT_CENTER.anchor_size(right, size);
    let layout = Layout::right_to_left(Align::Center);
    inside(ui, id, place, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        add(ui)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_near_the_window_are_laid_out() {
        let clip = Rect::from_min_max(pos2(0.0, 100.0), pos2(10.0, 300.0));
        assert_eq!(seen(clip, 0.0, 50.0, 1000, 1), 1..8);
        assert_eq!(seen(clip, 200.0, 50.0, 1000, 0), 0..3);
        assert_eq!(seen(clip, -100_000.0, 50.0, 1000, 2), 1000..1000);
        assert_eq!(seen(clip, 900.0, 50.0, 1000, 0), 0..1);
    }
}
