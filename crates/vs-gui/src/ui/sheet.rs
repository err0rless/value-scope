//! Sheets of glass in front of the page, one at a time.

use eframe::egui::{
    Align2, Color32, Context, Frame, Id, Key, LayerId, Margin, Modal, Order, Rect, Ui, vec2,
};

use super::clicks;
use super::glass::Look;
use super::motion::{self, Spring};

/// Darkens everything behind a sheet.
pub fn dim(ctx: &Context, is_open: bool) {
    let t = motion::on(ctx, Id::new("dim"), is_open, Spring::SMOOTH);
    if t > 0.0 {
        let layer = LayerId::new(Order::Middle, Id::new("dim"));
        let color = Color32::from_black_alpha((66.0 * t.min(1.0)) as u8);
        ctx.layer_painter(layer)
            .rect_filled(ctx.content_rect(), 0.0, color);
    }
}

/// How a sheet is shown.
#[derive(Clone, Copy)]
pub struct Sheet {
    pub width: f32,
    /// What has opened it. It grows out of there.
    pub from: Option<Rect>,
    /// This is its first frame.
    pub is_new: bool,
    /// A click next to it must not discard what the user has entered.
    pub keeps_input: bool,
    /// Its upper edge stays that far below the one of the window. Otherwise it is in the
    /// middle.
    pub top: Option<f32>,
}

/// What a sheet returns, and whether the user wants to leave it.
pub struct Shown<R> {
    pub inner: R,
    pub is_left: bool,
}

#[derive(Clone, Copy)]
struct Heights {
    at_first: f32,
    now: f32,
}

pub fn show<R>(
    ctx: &Context,
    name: &str,
    sheet: Sheet,
    add: impl FnOnce(&mut Ui) -> R,
) -> Shown<R> {
    let id = Id::new(("sheet", name));
    if sheet.is_new {
        ctx.data_mut(|data| data.remove::<Heights>(id));
        clicks::note_change(ctx);
    }
    let heights: Option<Heights> = ctx.data(|data| data.get_temp(id));
    // Its top stays where it was at first, so that nothing slips away from the pointer.
    let down = heights.map_or(0.0, |heights| heights.now - heights.at_first) / 2.0;
    let is_late = clicks::is_late(ctx);
    let (align, shift) = match sheet.top {
        Some(top) => (Align2::CENTER_TOP, vec2(0.0, top)),
        // A little higher than the middle, as the bar at the bottom belongs to the page.
        None => (Align2::CENTER_CENTER, vec2(0.0, down - 22.0)),
    };
    let area = Modal::default_area(id)
        .anchor(align, shift)
        .sizing_pass(sheet.is_new)
        .fade_in(false);
    let modal = Modal::new(id)
        .area(area)
        .backdrop_color(Color32::TRANSPARENT)
        .frame(Frame::NONE)
        .show(ctx, |ui| {
            clicks::ignore_late(ui);
            motion::emerge(ui, id.with("glass"), sheet.from, Look::SHEET, |ui| {
                Frame::NONE
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(sheet.width.min(ctx.content_rect().width() - 88.0));
                        add(ui)
                    })
                    .inner
            })
        });
    // The first time it is only measured, and not exactly.
    if !sheet.is_new {
        let now = modal.response.rect.height();
        clicks::watch_height(ctx, id, now);
        let at_first = heights.map_or(now, |heights| heights.at_first);
        ctx.data_mut(|data| data.insert_temp(id, Heights { at_first, now }));
    }
    let beside = modal.backdrop_response.clicked() && !is_late && !sheet.keeps_input;
    let escaped = ctx.input(|i| i.key_pressed(Key::Escape)) && modal.is_top_modal;
    Shown {
        inner: modal.inner,
        is_left: (beside || escaped) && !modal.any_popup_open,
    }
}

/// To be called when a sheet is no longer shown. It shrinks back from then on.
pub fn closed(ctx: &Context) {
    ctx.request_repaint();
    clicks::note_change(ctx);
}

/// The place of what was clicked in this frame.
pub fn clicked_place(ctx: &Context) -> Option<Rect> {
    let clicked = ctx.interaction_snapshot(|i| i.clicked)?;
    Some(ctx.read_response(clicked)?.rect)
}
