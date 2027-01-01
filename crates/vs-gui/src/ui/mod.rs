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

use eframe::egui::{Layout, Rect, Ui, UiBuilder};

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
