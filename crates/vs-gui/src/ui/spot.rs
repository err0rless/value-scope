//! A line of a page that somebody has looked for. The page goes there by itself, and a mark of ink
//! shows for a moment which one it is.

use std::hash::Hash;

use eframe::egui::{Context, Id, Rangef, Rect, Ui, pos2, vec2};

use super::chrome;
use super::motion::{self, Spring};
use crate::theme;

/// What is looked for.
#[derive(Clone, Copy)]
struct Wanted {
    line: Id,
    asked: f64,
    /// When it was there, and the page has begun to go to it.
    found: Option<f64>,
}

/// When a page has gone somewhere by itself the last time.
#[derive(Clone, Copy)]
struct Gone(f64);

/// What has to be seen together with a line.
#[derive(Clone, Copy)]
pub enum With {
    Nothing,
    /// What stands above it, from there on, like the names of its columns.
    Above(f32),
    /// All that follows, as it is where that begins.
    Below,
}

/// What a line goes by here. It is made from the same as its place on the page.
pub fn name(id: impl Hash) -> Id {
    Id::new(("spot", id))
}

/// The page goes to this line as soon as it is there.
pub fn find(ctx: &Context, line: Id) {
    let wanted = Wanted {
        line,
        asked: ctx.input(|i| i.time),
        found: None,
    };
    ctx.data_mut(|data| data.insert_temp(Id::NULL, wanted));
    ctx.request_repaint();
}

/// For a page that goes away with all of its lines.
pub fn forget(ctx: &Context) {
    ctx.data_mut(|data| data.remove::<Wanted>(Id::NULL));
}

/// To be called by every line that can be looked for. Returns how far its mark is there, from
/// 0 to 1.
pub fn here(ui: &Ui, line: Id, rect: Rect, with: With) -> f32 {
    /// For how many seconds the mark stays, and how long a line may take until it is there.
    const STAYS: f64 = 2.0;
    const LATE: f64 = 1.0;
    let ctx = ui.ctx();
    let wanted: Option<Wanted> = ctx.data(|data| data.get_temp(Id::NULL));
    let Some(mut wanted) = wanted.filter(|wanted| wanted.line == line) else {
        return 0.0;
    };
    let now = ctx.input(|i| i.time);
    if wanted.found.is_none() && now - wanted.asked > LATE {
        // By now the user may look at something else.
        forget(ctx);
        return 0.0;
    }
    let found = *wanted.found.get_or_insert_with(|| {
        go(ui, rect, with);
        now
    });
    let left = found + STAYS - now;
    let shown = f32::from(left > 0.0);
    let shown = motion::follow_from(ctx, line.with("mark"), 0.0, shown, Spring::SMOOTH);
    if left > 0.0 {
        ctx.request_repaint_after_secs(left as f32);
    } else if shown == 0.0 {
        forget(ctx);
        return 0.0;
    }
    ctx.data_mut(|data| data.insert_temp(Id::NULL, wanted));
    shown.clamp(0.0, 1.0)
}

/// The bar of ink in front of such a line, like that of something chosen.
pub fn bar(ui: &Ui, rect: Rect, shown: f32) {
    if shown > 0.0 {
        let at = pos2(rect.left() - 10.5, rect.center().y);
        let bar = Rect::from_center_size(at, vec2(3.0, 16.0 * shown));
        let color = theme::text().gamma_multiply(shown);
        ui.painter().rect_filled(bar, 1.5, color);
    }
}

/// The whole mark, for a heading that has no light of its own.
pub fn mark(ui: &Ui, line: Id, rect: Rect, with: With) {
    let shown = here(ui, line, rect, with);
    if shown > 0.0 {
        let lit = rect.expand2(vec2(12.0, 6.0));
        let color = theme::lit().gamma_multiply(shown);
        ui.painter().rect_filled(lit, theme::RADIUS, color);
        bar(ui, rect, shown);
    }
}

/// Brings it to the middle of what can be seen, unless it is there as it is.
fn go(ui: &Ui, rect: Rect, with: With) {
    /// Between the upper edge of the window and what comes to stand below it.
    const EDGE: f32 = 52.0;
    let seen = ui.clip_rect();
    let free = Rangef::new(
        seen.top() + EDGE,
        seen.bottom() - chrome::COVERED - rect.height(),
    );
    let middle = rect.center().y - free.center();
    let (first, wish) = match with {
        With::Nothing => (rect.top(), middle),
        With::Above(top) => (top, middle),
        With::Below => (rect.top(), f32::INFINITY),
    };
    let is_there = free.contains(first) && free.contains(rect.bottom());
    if is_there && wish.is_finite() {
        return;
    }
    let way = wish.min(first - free.min);
    ui.scroll_with_delta_animation(vec2(0.0, -way), ui.style().scroll_animation);
    let now = Gone(ui.input(|i| i.time));
    ui.data_mut(|data| data.insert_temp(Id::NULL, now));
}

/// Whether a page has gone somewhere by itself since the pointer was moved. Then nobody has
/// pointed at what is below it.
pub fn has_slipped(ctx: &Context) -> bool {
    let gone: Option<Gone> = ctx.data(|data| data.get_temp(Id::NULL));
    gone.is_some_and(|Gone(at)| {
        ctx.input(|i| i.time - f64::from(i.pointer.time_since_last_movement()) < at)
    })
}
