//! Menus and explanations of glass that grow out of what they belong to.

use eframe::egui::{
    Align2, CornerRadius, Frame, Margin, Popup, Rect, RectAlign, Response, Sense, Tooltip, Ui,
    Vec2, WidgetInfo, WidgetType, pos2, vec2,
};

use super::clicks;
use super::glass::Look;
use super::icons::{Icon, paint_icon};
use super::motion;
use super::scrolling;
use super::spot;
use super::text;
use super::widgets::{Touch, focus_ring, whole_on_hover};
use crate::theme;

const MARGIN: f32 = 6.0;
const GAP: f32 = 6.0;
const WIDEST: f32 = 420.0;
/// Between the edge of a line and its words.
const PADDING: f32 = 12.0;

/// A menu that a click on the button opens and closes. `name` is what it offers.
pub fn menu(button: &Response, name: &str, place: RectAlign, add: impl FnOnce(&mut Ui)) {
    // The keyboard would stop at the glass itself, where nobody would see the focus.
    let popup = Popup::menu(button).align(place).sense(Sense::hover());
    let ctx = popup.ctx().clone();
    let id = popup.get_id();
    let from = button.rect;
    let room = ctx.content_rect().height() * 0.6;
    let shown = popup.gap(GAP).frame(Frame::NONE).show(|ui| {
        motion::emerge(ui, id.with("menu"), Some(from), Look::MENU, |ui| {
            Frame::NONE.inner_margin(MARGIN).show(ui, |ui| {
                ui.set_max_height(room);
                ui.spacing_mut().item_spacing.y = 0.0;
                scrolling(ui, "choices", |area| area.max_height(room), add);
            });
        });
    });
    if let Some(shown) = shown {
        let info = || WidgetInfo::labeled(WidgetType::Other, true, name);
        shown.response.widget_info(info);
        // The keyboard goes on from the button, and not from the start of the page.
        let is_clicked = ctx.input(|i| i.pointer.any_click());
        if shown.response.should_close() && !is_clicked {
            button.request_focus();
        }
    }
}

/// What the choices below it are for.
pub fn heading(ui: &mut Ui, text: &str) {
    const HEIGHT: f32 = 32.0;
    let galley = text::elided(ui, text, theme::regular(12.5), WIDEST);
    let size = vec2(galley.size().x + 2.0 * PADDING, HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    let at = rect.left_center() + vec2(PADDING, 0.0);
    text::put(
        ui.painter(),
        at,
        Align2::LEFT_CENTER,
        galley,
        theme::muted(),
    );
}

/// One of several choices, with something about it at the end of the line.
pub fn choice(ui: &mut Ui, name: &str, note: &str, is_chosen: bool) -> Response {
    const MARK: f32 = 22.0;
    let note = text::line(ui, note, theme::regular(12.5));
    let end = if note.is_empty() {
        0.0
    } else {
        note.size().x + PADDING
    };
    let galley = text::elided(ui, name, theme::regular(14.0), WIDEST - end);
    let is_cut = galley.elided;
    let mut width = galley.size().x + MARK + end + 2.0 * PADDING;
    if !ui.is_sizing_pass() {
        width = width.max(ui.available_width());
    }
    let size = vec2(width, theme::CONTROL_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, is_chosen, name));
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(theme::RADIUS);
    let painter = ui.painter();
    painter.rect_filled(rect, round, touch.veil());
    let left = rect.left() + PADDING;
    if is_chosen {
        let at = pos2(left + 5.0, rect.center().y);
        paint_icon(painter, at, 13.0, Icon::Check, theme::text());
    }
    let at = pos2(left + MARK, rect.center().y);
    text::put(painter, at, Align2::LEFT_CENTER, galley, theme::text());
    let at = rect.right_center() - vec2(PADDING, 0.0);
    text::put(painter, at, Align2::RIGHT_CENTER, note, theme::muted());
    focus_ring(ui, &response, rect.shrink(2.0), theme::RADIUS - 1.0);
    if response.clicked() {
        ui.close();
        clicks::note_change(ui.ctx());
    }
    whole_on_hover(response, is_cut, name)
}

/// Explains what is under the pointer, or has the focus, on a small sheet below it.
pub fn explain(response: &Response, width: f32, add: impl FnOnce(&mut Ui)) {
    explain_at(response, RectAlign::BOTTOM_START, width, add);
}

/// The same to the left of it, where it doesn't cover the lines that follow. For a column of
/// figures that one reads from top to bottom.
pub fn explain_beside(response: &Response, add: impl FnOnce(&mut Ui)) {
    explain_at(response, RectAlign::LEFT_START, 320.0, add);
}

/// A few words above it.
pub fn hint(response: &Response, words: &str) {
    let mut tooltip = opened(response).gap(GAP);
    tooltip.popup = tooltip.popup.align(RectAlign::TOP_START);
    tooltip.show(|ui| ui.label(words));
}

/// The same to the left of it, only for the pointer.
pub fn hint_beside(response: &Response, words: &str) {
    let mut tooltip = Tooltip::for_enabled(response).gap(GAP);
    tooltip.popup = tooltip.popup.align(RectAlign::LEFT);
    tooltip.show(|ui| ui.label(words));
}

/// Opens under the pointer, and for the keyboard with the focus.
fn opened(response: &Response) -> Tooltip<'_> {
    let mut tooltip = Tooltip::for_enabled(response);
    let has_focus = response.has_focus()
        && response
            .ctx
            .input(|i| i.pointer.hover_pos().is_none_or(|at| !at.is_finite()));
    if has_focus {
        tooltip.popup = tooltip.popup.open(true);
    }
    tooltip
}

fn explain_at(response: &Response, place: RectAlign, width: f32, add: impl FnOnce(&mut Ui)) {
    if spot::has_slipped(&response.ctx) && !response.has_focus() {
        return;
    }
    let mut tooltip = opened(response);
    let id = response.id.with("explain");
    let from = Rect::from_center_size(response.rect.center(), response.rect.size() * 0.6);
    tooltip.popup = tooltip.popup.align(place).frame(Frame::NONE).gap(8.0);
    tooltip.width(width).show(|ui| {
        let look = Look::MENU.radius(16.0);
        motion::emerge(ui, id, Some(from), look, |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 13))
                .show(ui, |ui| {
                    ui.set_width(width - 32.0);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    add(ui);
                });
        });
    });
}
