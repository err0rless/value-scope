//! Double clicks, also by people who double click everything.

use eframe::egui::{Context, Id, PointerButton, Pos2, Ui};

/// Where and when the pointer was used.
#[derive(Clone, Copy)]
struct Click {
    at: Pos2,
    time: f64,
}

impl Click {
    fn now(ctx: &Context) -> Option<Self> {
        ctx.input(|i| {
            let at = i.pointer.interact_pos()?;
            Some(Self { at, time: i.time })
        })
    }

    /// Whether both belong to a double click. egui also counts two at different places.
    fn repeats(self, ctx: &Context, last: Option<Self>) -> bool {
        const REACH: f32 = 10.0;
        let longest = ctx.options(|options| options.input_options.max_double_click_delay);
        last.is_some_and(|last| {
            self.time - last.time < longest && self.at.distance(last.at) < REACH
        })
    }
}

/// The last click, and whether what was clicked is still there.
#[derive(Clone, Copy, Default)]
struct Last {
    click: Option<Click>,
    has_changed: bool,
    is_late: bool,
}

/// To be called before anything reacts to the pointer.
pub fn begin(ctx: &Context) {
    let mut last: Last = ctx.data(|data| data.get_temp(Id::NULL)).unwrap_or_default();
    let (now, button) = (Click::now(ctx), PointerButton::Primary);
    let (pressed, held, clicked) = ctx.input(|i| {
        let pointer = &i.pointer;
        let held = pointer.button_down(button) || pointer.button_released(button);
        let clicked = pointer.button_clicked(button);
        (pointer.button_pressed(button), held, clicked)
    });
    if pressed {
        last.is_late = last.has_changed && now.is_some_and(|now| now.repeats(ctx, last.click));
    } else if !held {
        last.is_late = false;
    }
    if clicked {
        last.click = now;
        // Another one that follows as quickly is late as well.
        last.has_changed = last.is_late;
    }
    ctx.data_mut(|data| data.insert_temp(Id::NULL, last));
}

/// To be called when something has come, gone or moved, so that something else may be
/// under the pointer.
pub fn note_change(ctx: &Context) {
    ctx.data_mut(|data| {
        let last: &mut Last = data.get_temp_mut_or_default(Id::NULL);
        last.has_changed = true;
    });
}

/// Notes a change when this is not as high as in the last frame.
pub fn watch_height(ctx: &Context, id: Id, height: f32) {
    let id = id.with("watched height");
    let last: Option<f32> = ctx.data(|data| data.get_temp(id));
    if last.is_none_or(|last| (height - last).abs() > 1.0) {
        note_change(ctx);
        ctx.data_mut(|data| data.insert_temp(id, height));
    }
}

/// Whether the pointer is at the second click of a double click, and that was meant for
/// what was there at the first one.
pub fn is_late(ctx: &Context) -> bool {
    let last: Option<Last> = ctx.data(|data| data.get_temp(Id::NULL));
    last.is_some_and(|last| last.is_late)
}

/// Keeps such a click from everything in here.
pub fn ignore_late(ui: &mut Ui) {
    if is_late(ui.ctx()) {
        // It must not look disabled in the meantime.
        ui.visuals_mut().disabled_alpha = 1.0;
        ui.disable();
    }
}
