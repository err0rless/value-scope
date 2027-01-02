//! What the pages are made of.

pub mod chrome;
pub mod clicks;
pub mod frost;
pub mod glass;
pub mod icons;
pub mod lookup;
pub mod menus;
pub mod motion;
pub mod page;
pub mod range;
pub mod sheet;
pub mod spoken;
pub mod spot;
pub mod text;
pub mod wheels;
pub mod widgets;

use std::hash::Hash;

use eframe::egui::scroll_area::{ScrollAreaOutput, ScrollSource};
use eframe::egui::{FocusDirection, Id, Layout, Rect, ScrollArea, Sense, Ui, UiBuilder};
use vs_core::tr;

/// Keeps a value between two others. Where there is no room between them, as in a window that
/// is much too small, the last one counts. `clamp` would panic.
pub fn within(value: f32, least: f32, most: f32) -> f32 {
    value.max(least).min(most)
}

/// Keeps the pointer from what lies below. The keyboard has no business there.
pub const COVER: Sense = Sense::CLICK.union(Sense::DRAG);

/// Something that scrolls up and down. egui would let the keyboard stop at its bar, and at
/// all of it if it can be pulled, where nobody would see the focus. The bar is there while
/// something moves, and below the pointer. At rest it would be one more line on the page.
pub fn scrolling<R>(
    ui: &mut Ui,
    salt: impl Hash,
    adjust: impl FnOnce(ScrollArea) -> ScrollArea,
    add: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    /// For how many seconds the bar stays then, and how long it takes to go.
    const STAYS: f32 = 0.5;
    const GOES: f32 = 0.25;
    let salt = Id::new(salt);
    // As egui makes it.
    let bar = ui.make_persistent_id(Id::new(salt)).with(1_usize);
    let ctx = &ui.ctx().clone();
    if ctx.memory(|m| m.has_focus(bar)) {
        let way = match ctx.input(|i| i.modifiers.shift) {
            true => FocusDirection::Previous,
            false => FocusDirection::Next,
        };
        ctx.memory_mut(|m| m.move_focus(way));
        ctx.request_repaint();
    }
    if ctx.read_response(bar).is_some() {
        ctx.accesskit_node_builder(bar, |node| node.set_label(tr!("스크롤 막대", "Scroll bar")));
    }
    let source = ScrollSource {
        // Only a touch screen needs that.
        drag: ctx.input(|i| i.has_touch_screen()),
        ..ScrollSource::ALL
    };
    let area = ScrollArea::vertical().id_salt(salt).scroll_source(source);

    // Where it was, and when it has moved.
    let moved = bar.with("moved");
    let known: Option<(f32, f64)> = ctx.data(|d| d.get_temp(moved));
    let (before, at) = known.unzip();
    let at = at.unwrap_or(f64::NEG_INFINITY);
    let now = ctx.input(|i| i.time);
    let since = (now - at) as f32;
    let shown = (1.0 - (since - STAYS) / GOES).clamp(0.0, 1.0);
    if since < STAYS {
        ctx.request_repaint_after_secs(STAYS - since);
    } else if shown > 0.0 {
        ctx.request_repaint();
    }
    let usual = ui.spacing().scroll;
    ui.spacing_mut().scroll.active_handle_opacity *= shown;
    let scrolled = adjust(area).show(ui, add);
    ui.spacing_mut().scroll = usual;
    let offset = scrolled.state.offset.y;
    let has_moved = before.is_some_and(|before| (before - offset).abs() > 0.1);
    let at = if has_moved { now } else { at };
    ctx.data_mut(|d| d.insert_temp(moved, (offset, at)));
    if has_moved {
        ctx.request_repaint();
    }
    scrolled
}

/// Lays something out at a place that has been allocated before. Unlike a scope of egui it
/// doesn't move where the layout around it goes on.
pub fn inside<R>(
    ui: &mut Ui,
    salt: impl Hash,
    place: Rect,
    layout: Layout,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let builder = UiBuilder::new().id_salt(salt).max_rect(place);
    add(&mut ui.new_child(builder.layout(layout)))
}
