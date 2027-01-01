//! Sheets of glass in front of the page, one at a time.

use std::hash::Hash;

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{
    Align, Align2, Color32, Context, Frame, Id, Key, LayerId, Layout, Margin, Modal, Order, Rect,
    ScrollArea, Sense, Ui, WidgetInfo, WidgetType, vec2,
};

use super::clicks;
use super::glass::Look;
use super::motion::{self, Spring};
use super::text;
use super::widgets::close_button;
use super::{inside, scrolling};
use crate::theme;

/// Between the edge of a sheet and its contents.
const MARGIN: f32 = 28.0;
/// The least room between a sheet and the edges of the window.
const EDGE: f32 = 12.0;
/// The most that the contents of a sheet can be as high as in this window.
pub fn room(ctx: &Context) -> f32 {
    ctx.content_rect().height() - 2.0 * (EDGE + MARGIN)
}

/// Takes some light from everything behind a sheet.
pub fn dim(ctx: &Context, is_open: bool) {
    let t = motion::on(ctx, Id::new("dim"), is_open, Spring::SMOOTH);
    if t > 0.0 {
        let layer = LayerId::new(Order::Middle, Id::new("dim"));
        let color = theme::dim().gamma_multiply(t.min(1.0));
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
        None => {
            let window = ctx.content_rect().height();
            let free = heights.map_or(window, |heights| window - heights.now) / 2.0 - EDGE;
            let free = free.max(0.0);
            let shift = (down - 22.0).clamp(-free, free);
            (Align2::CENTER_CENTER, vec2(0.0, shift))
        }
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
                    .inner_margin(Margin::same(MARGIN as i8))
                    .show(ui, |ui| {
                        let room = ctx.content_rect().width() - 88.0;
                        ui.set_width(sheet.width.min(room).max(0.0));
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

/// The title of a sheet and the button that closes it. Returns whether that was clicked.
pub fn head(ui: &mut Ui, title: &str) -> bool {
    head_after(ui, title, 0.0).1
}

/// The same with room for a sign in front of the title. Returns its place, too.
pub fn head_after(ui: &mut Ui, title: &str, room: f32) -> (Rect, bool) {
    let size = vec2(ui.available_width(), 30.0_f32.max(room));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title));
    let sign = Rect::from_min_size(rect.min, vec2(room, size.y));
    let space = if room > 0.0 { 12.0 } else { 0.0 };
    let at = sign.right_center() + vec2(space, 0.0);
    let width = rect.right() - 40.0 - at.x;
    text::paint_elided(ui, at, width, title, theme::semibold(20.0), theme::text());
    let layout = Layout::right_to_left(Align::Center);
    let is_closed = inside(ui, "close", rect, layout, |ui| close_button(ui).clicked());
    (sign, is_closed)
}

/// The lower part of a sheet, as high as its contents, but at most that high. What does not
/// fit scrolls and runs on below the edge of the glass, so no line ends in the middle of it.
pub fn scroll<R>(ui: &mut Ui, salt: impl Hash, most: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.id().with(salt);
    // From the last frame. The first one is only measured anyway.
    let known: Option<f32> = ui.ctx().data(|data| data.get_temp(id));
    let height = known.unwrap_or(most).min(most);
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let is_cut = known.is_some_and(|known| known > most);
    // A scroll area shows a little more than its place.
    let below = if is_cut { MARGIN - 4.0 } else { 0.0 };
    // The bar that shows where it is stands beside the contents.
    let place = Rect::from_min_max(rect.min, rect.max + vec2(16.0, below));
    // Contents that fit can still be a fraction of a point too high for the scroll area.
    let bar = match is_cut {
        true => ScrollBarVisibility::VisibleWhenNeeded,
        false => ScrollBarVisibility::AlwaysHidden,
    };
    inside(ui, id, place, Layout::default(), |ui| {
        let adjust = |area: ScrollArea| {
            area.auto_shrink([false, false])
                .scroll_bar_visibility(bar)
                // It must not get into the round corner of the glass.
                .scroll_bar_rect(place.with_max_y(rect.bottom()))
        };
        let scrolled = scrolling(ui, id, adjust, |ui| {
            ui.set_max_width(rect.width());
            let result = add(ui);
            let height = ui.min_rect().height().ceil();
            // The gap after the last line is counted as soon as anything follows, and would
            // let the wheel move contents that fit.
            if is_cut {
                ui.add_space(below - ui.spacing().item_spacing.y);
            }
            (result, height)
        });
        let (result, height) = scrolled.inner;
        if known.is_none_or(|known| (known - height).abs() > 0.5) {
            ui.ctx().data_mut(|data| data.insert_temp(id, height));
            ui.ctx().request_repaint();
        }
        result
    })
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
