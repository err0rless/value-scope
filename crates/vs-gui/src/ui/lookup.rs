//! A sheet to find something on: a field that always has the focus, and below it what was found.
//! The arrow keys go through that while somebody types, and Enter takes the chosen one.

use eframe::egui::{Align2, Context, Id, Key, Modifiers, Rect, Sense, Ui, pos2, vec2};

use super::icons::{Icon, paint_icon};
use super::sheet::{self, Sheet, Shown};
use super::text;
use super::widgets::Field;
use crate::theme;

/// What was typed, and which of the rows is chosen.
pub struct Lookup {
    pub text: String,
    /// The row that Enter takes.
    pub chosen: usize,
    is_new: bool,
}

/// What the keys have done.
pub struct Keys {
    pub has_moved: bool,
    pub is_entered: bool,
}

impl Lookup {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            chosen: 0,
            is_new: true,
        }
    }

    /// To be called before the sheet is shown, or the field would take them. `count` is how many
    /// rows can be chosen. What has opened it with Enter hasn't chosen one of them.
    pub fn keys(&mut self, ctx: &Context, count: usize) -> Keys {
        let moved = ctx.input_mut(|i| {
            let mut count = |key| i.count_and_consume_key(Modifiers::NONE, key) as isize;
            count(Key::ArrowDown) - count(Key::ArrowUp)
        });
        let last = count.saturating_sub(1);
        self.chosen = self.chosen.saturating_add_signed(moved).min(last);
        let is_entered = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        Keys {
            has_moved: moved != 0,
            is_entered: is_entered && !self.is_new,
        }
    }

    /// Its upper edge stays where it is, however much is found.
    pub fn show<R>(
        &mut self,
        ctx: &Context,
        name: &str,
        from: Option<Rect>,
        add: impl FnOnce(&mut Ui, &mut Self) -> R,
    ) -> Shown<R> {
        let sheet = Sheet {
            width: 560.0,
            from,
            is_new: std::mem::take(&mut self.is_new),
            keeps_input: false,
            top: Some((ctx.content_rect().height() * 0.11).round()),
        };
        sheet::show(ctx, name, sheet, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
            add(ui, self)
        })
    }

    /// Returns whether something else is looked for from now on.
    pub fn field(&mut self, ui: &mut Ui, name: &str, hint: &str) -> bool {
        let field = Field {
            hint,
            height: 46.0,
            inset: [44.0, 14.0],
            ..Field::new(name, ui.available_width())
        };
        let id = Id::new(("lookup", name));
        let response = field.show(ui, id, &mut self.text);
        if response.changed() {
            self.chosen = 0;
        }
        // The field always has the focus here, as there is nothing else to type into.
        if !response.has_focus() {
            response.request_focus();
        }
        let at = pos2(response.rect.left() - 21.0, response.rect.center().y);
        paint_icon(ui.painter(), at, 18.0, Icon::Search, theme::muted());
        response.changed()
    }
}

/// The most that the rows take in this window.
pub fn height(ctx: &Context) -> f32 {
    (ctx.content_rect().height() * 0.62).min(470.0)
}

/// The name of some of the rows, above them.
pub fn title(ui: &mut Ui, title: &str) {
    let size = vec2(ui.available_width(), 34.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left(), rect.center().y + 3.0);
    let font = theme::regular(13.0);
    text::paint(ui, at, Align2::LEFT_CENTER, title, font, theme::muted());
}
