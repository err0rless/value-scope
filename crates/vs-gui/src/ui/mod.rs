//! What the pages are made of.

pub mod chrome;
pub mod clicks;
pub mod glass;
pub mod icons;
pub mod menus;
pub mod motion;
pub mod page;
pub mod sheet;
pub mod text;
pub mod widgets;

use std::hash::Hash;

use eframe::egui::scroll_area::ScrollSource;
use eframe::egui::{FocusDirection, Id, Layout, Rect, ScrollArea, Sense, Ui, UiBuilder};

/// Keeps a value between two others. Where there is no room between them, as in a window that
/// is much too small, the last one counts. `clamp` would panic.
pub fn within(value: f32, least: f32, most: f32) -> f32 {
    value.max(least).min(most)
}

/// Keeps the pointer from what lies below. The keyboard has no business there.
pub const COVER: Sense = Sense::CLICK.union(Sense::DRAG);

/// Something that scrolls up and down. egui would let the keyboard stop at its bar, and at
/// all of it if it can be pulled, where nobody would see the focus.
pub fn scrolling(ui: &Ui, salt: impl Hash) -> ScrollArea {
    let salt = Id::new(salt);
    // As egui makes it.
    let bar = ui.make_persistent_id(Id::new(salt)).with(1_usize);
    let ctx = ui.ctx();
    if ctx.memory(|m| m.has_focus(bar)) {
        let way = match ctx.input(|i| i.modifiers.shift) {
            true => FocusDirection::Previous,
            false => FocusDirection::Next,
        };
        ctx.memory_mut(|m| m.move_focus(way));
        ctx.request_repaint();
    }
    if ctx.read_response(bar).is_some() {
        ctx.accesskit_node_builder(bar, |node| node.set_label("스크롤 막대"));
    }
    let source = ScrollSource {
        // Only a touch screen needs that.
        drag: ctx.input(|i| i.has_touch_screen()),
        ..ScrollSource::ALL
    };
    ScrollArea::vertical().id_salt(salt).scroll_source(source)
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
