//! A slider with two ends, for what has to lie between two values. Above it stands how much
//! there is at each place, so nobody has to guess where to put them.

use eframe::egui::{
    Context, CornerRadius, CursorIcon, Id, Pos2, Rangef, Rect, Sense, Ui, Vec2, WidgetInfo, lerp,
    pos2, vec2,
};
use vs_core::{Range, tr};

use super::motion::{self, Spring};
use super::widgets::{arrows, focus_ring, knob};
use crate::theme;

/// Where values stand between the first and the last stop. All stops have the same distance,
/// although the values between them don't.
#[derive(Clone, Copy)]
pub struct Scale {
    stops: &'static [f64],
    /// Each value is several times the one before, and not only some more.
    is_steep: bool,
}

impl Scale {
    pub const fn new(stops: &'static [f64], is_steep: bool) -> Self {
        Self { stops, is_steep }
    }

    fn last(&self) -> usize {
        self.stops.len().saturating_sub(1).max(1)
    }

    /// From 0 to 1. What is beyond the stops stands at the end.
    pub fn place(&self, value: f64) -> f32 {
        let after = self.stops.partition_point(|stop| *stop <= value);
        let Some(before) = after.checked_sub(1) else {
            return 0.0;
        };
        let (low, Some(high)) = (self.stops[before], self.stops.get(after)) else {
            return 1.0;
        };
        let share = match self.is_steep && low > 0.0 {
            true => (value / low).ln() / (high / low).ln(),
            false => (value - low) / (high - low),
        };
        (before as f32 + share as f32) / self.last() as f32
    }

    fn nearest(&self, place: f32) -> usize {
        let last = self.last() as f32;
        (place * last).round().clamp(0.0, last) as usize
    }
}

/// One of the two ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum End {
    Least,
    Most,
}

impl End {
    const BOTH: [Self; 2] = [Self::Least, Self::Most];

    fn name(self) -> &'static str {
        match self {
            Self::Least => tr!("최소", "minimum"),
            Self::Most => tr!("최대", "maximum"),
        }
    }

    fn of(self, range: &Range) -> Option<f64> {
        match self {
            Self::Least => range.least,
            Self::Most => range.most,
        }
    }

    fn place(self, scale: &Scale, range: &Range) -> f32 {
        let free = match self {
            Self::Least => 0.0,
            Self::Most => 1.0,
        };
        self.of(range).map_or(free, |value| scale.place(value))
    }

    /// Moves it to a stop, but never to the other end or beyond. Where it would be of no
    /// consequence there is no limit.
    fn put(self, scale: &Scale, range: &mut Range, stop: usize) {
        let (stops, last) = (scale.stops, scale.last());
        match self {
            Self::Least => {
                let most = match range.most {
                    Some(most) => stops.partition_point(|stop| *stop < most).saturating_sub(1),
                    None => last - 1,
                };
                let stop = stop.min(most);
                range.least = (stop > 0).then(|| stops[stop]);
            }
            Self::Most => {
                let least = match range.least {
                    Some(least) => stops.partition_point(|stop| *stop <= least),
                    None => 1,
                };
                let stop = stop.max(least.min(last));
                range.most = (stop < last).then(|| stops[stop]);
            }
        }
    }

    /// Goes that many stops on, from between two of them as well.
    fn step(self, scale: &Scale, range: &mut Range, steps: i32) {
        let stops = scale.stops;
        for _ in 0..steps.unsigned_abs() {
            let from = match (self.of(range), self) {
                (Some(value), _) if steps > 0 => stops.partition_point(|stop| *stop <= value),
                (Some(value), _) => {
                    let before = stops.partition_point(|stop| *stop < value);
                    before.saturating_sub(1)
                }
                (None, Self::Least) => usize::from(steps > 0),
                (None, Self::Most) => scale.last() - usize::from(steps < 0),
            };
            self.put(scale, range, from);
        }
    }
}

/// What the pointer has taken hold of.
#[derive(Clone, Copy)]
struct Held {
    end: End,
    /// Where the pointer was pressed, and how far from the middle of the knob.
    from: f32,
    shift: f32,
    /// A click on a knob alone doesn't change a value between two stops.
    has_moved: bool,
}

pub struct Slider<'a> {
    /// What it is about.
    pub name: &'a str,
    pub scale: Scale,
    pub range: Range,
    pub write: &'a dyn Fn(f64) -> String,
    /// How much there is at each place, from 0 to 1. All of them are as wide.
    pub heights: &'a [f32],
}

const KNOB: Vec2 = vec2(24.0, 18.0);
const LINE: f32 = 3.0;
/// The highest of what stands above the line.
const ABOVE: f32 = 26.0;

impl Slider<'_> {
    pub const HEIGHT: f32 = ABOVE + KNOB.y / 2.0 + 4.0;

    /// Returns what it was changed to.
    pub fn show(self, ui: &mut Ui, id: Id) -> Option<Range> {
        let size = vec2(ui.available_width(), Self::HEIGHT);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        // The knobs at both ends reach up to the edges.
        let line = Rect::from_x_y_ranges(
            rect.left() + KNOB.x / 2.0..=rect.right() - KNOB.x / 2.0,
            rect.top() + ABOVE - LINE / 2.0..=rect.top() + ABOVE + LINE / 2.0,
        );
        let mut range = self.range;
        let response = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
        let is_down = response.is_pointer_button_down_on();
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let held = self.hold(ui.ctx(), id, line, pointer.filter(|_| is_down), &mut range);
        let knobs = End::BOTH.map(|end| {
            let at = line.left() + end.place(&self.scale, &range) * line.width();
            let place = Rect::from_center_size(pos2(at, line.center().y), KNOB);
            let id = id.with(end);
            let knob = ui.interact(place, id, Sense::focusable_noninteractive());
            let steps = arrows(ui, id, [true, false]).x as i32;
            if steps != 0 {
                end.step(&self.scale, &mut range, steps);
            }
            knob.widget_info(|| {
                let value = end.of(&range);
                let text = value.map_or(tr!("제한 없음", "no limit").into(), |value| {
                    (self.write)(value)
                });
                let name = format!("{} {} {text}", self.name, end.name());
                WidgetInfo::slider(true, value.unwrap_or_default(), name)
            });
            knob
        });
        let places = self.paint(ui, id, rect, line, &range, held);
        for (knob, place) in knobs.iter().zip(places) {
            focus_ring(ui, knob, place, KNOB.y / 2.0);
        }
        if response.hovered() || is_down {
            response.on_hover_cursor(match is_down {
                true => CursorIcon::Grabbing,
                false => CursorIcon::Grab,
            });
        }
        (range != self.range).then_some(range)
    }

    /// The nearest end follows the pointer, and stands at the stop that is nearest to it.
    fn hold(
        &self,
        ctx: &Context,
        id: Id,
        line: Rect,
        pointer: Option<Pos2>,
        range: &mut Range,
    ) -> Option<End> {
        /// How far the pointer goes before that means something.
        const SLACK: f32 = 3.0;
        let id = id.with("held");
        let Some(at) = pointer else {
            ctx.data_mut(|data| data.remove::<Held>(id));
            return None;
        };
        let known: Option<Held> = ctx.data(|data| data.get_temp(id));
        let mut held = known.unwrap_or_else(|| {
            let places = End::BOTH.map(|end| {
                let place = end.place(&self.scale, range);
                line.left() + place * line.width()
            });
            let end = nearest_end(line.x_range(), places, at.x);
            let shift = at.x - places[end as usize];
            let is_on_it = shift.abs() < KNOB.x / 2.0 + 2.0;
            Held {
                end,
                from: at.x,
                shift: if is_on_it { shift } else { 0.0 },
                has_moved: !is_on_it,
            }
        });
        held.has_moved |= (at.x - held.from).abs() > SLACK;
        if held.has_moved {
            let place = (at.x - held.shift - line.left()) / line.width().max(1.0);
            let stop = self.scale.nearest(place);
            held.end.put(&self.scale, range, stop);
        }
        ctx.data_mut(|data| data.insert_temp(id, held));
        Some(held.end)
    }

    /// Returns where both knobs are on their way.
    fn paint(
        &self,
        ui: &Ui,
        id: Id,
        rect: Rect,
        line: Rect,
        range: &Range,
        held: Option<End>,
    ) -> [Rect; 2] {
        const GAP: f32 = 2.0;
        /// Fine enough for what comes to rest.
        const PARTS: f32 = 1000.0;
        let (ctx, painter) = (ui.ctx(), ui.painter());
        // A place of its own in every width, so it doesn't move when the window changes.
        let places = End::BOTH.map(|end| {
            let place = PARTS * end.place(&self.scale, range);
            let spring = Spring::SNAPPY;
            let place = motion::follow(ctx, id.with((end, "place")), place, spring) / PARTS;
            let x = line.left() + place.clamp(0.0, 1.0) * line.width();
            Rect::from_center_size(pos2(x, line.center().y), KNOB)
        });
        if !ui.is_rect_visible(rect) {
            return places;
        }
        let [least, most] = places.map(|place| place.center().x);
        let width = line.width() / self.heights.len().max(1) as f32;
        for (i, height) in self.heights.iter().enumerate() {
            let height = motion::follow(ctx, id.with(("height", i)), *height, Spring::SMOOTH);
            if height <= 0.0 {
                continue;
            }
            // What there is at all can be seen.
            let height = (height * (ABOVE - 2.0)).max(2.0);
            let left = line.left() + i as f32 * width;
            let bar = Rect::from_x_y_ranges(
                left + GAP / 2.0..=left + width - GAP / 2.0,
                line.top() - height..=line.top(),
            );
            let inside = (bar.right().min(most) - bar.left().max(least)).max(0.0);
            let share = inside / bar.width().max(1.0);
            let color = theme::track().lerp_to_gamma(theme::data(), share.min(1.0));
            painter.rect_filled(bar, 1.0, color);
        }
        let round = CornerRadius::from(LINE / 2.0);
        painter.rect_filled(line, round, theme::track());
        let chosen = Rect::from_x_y_ranges(least.min(most)..=most, line.y_range());
        painter.rect_filled(chosen, round, theme::text());
        // The one under the finger is above the other one.
        let mut order = End::BOTH;
        if held == Some(End::Least) {
            order.reverse();
        }
        for end in order {
            let id = id.with((end, "held"));
            let held = motion::on(ctx, id, held == Some(end), Spring::QUICK);
            knob(ui, places[end as usize], held, theme::slider());
        }
        places
    }
}

/// Of two at the same place the one that can go to where the pointer is.
fn nearest_end(line: Rangef, places: [f32; 2], at: f32) -> End {
    let [least, most] = places;
    if (most - least).abs() < 1.0 {
        let middle = lerp(line.min..=line.max, 0.5);
        let is_left = match at - least {
            // Right on both, so the one with more room.
            way if way.abs() < 1.0 => least > middle,
            way => way < 0.0,
        };
        return if is_left { End::Least } else { End::Most };
    }
    match (at - least).abs() < (at - most).abs() {
        true => End::Least,
        false => End::Most,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALE: Scale = Scale::new(&[0.0, 5.0, 10.0, 20.0, 60.0], false);

    fn between(least: f64, most: f64) -> Range {
        Range {
            least: Some(least),
            most: Some(most),
        }
    }

    #[test]
    fn stops_have_the_same_distance() {
        for (value, place) in [
            (-3.0, 0.0),
            (0.0, 0.0),
            (5.0, 0.25),
            (7.5, 0.375),
            (40.0, 0.875),
            (60.0, 1.0),
            (900.0, 1.0),
        ] {
            assert!((SCALE.place(value) - place).abs() < 1e-6, "{value}");
        }
        let steep = Scale::new(&[1.0, 100.0, 10_000.0], true);
        assert!((steep.place(10.0) - 0.25).abs() < 1e-6);
        assert!((steep.place(1_000.0) - 0.75).abs() < 1e-6);
        assert_eq!(SCALE.nearest(0.6), 2);
        assert_eq!(SCALE.nearest(-4.0), 0);
        assert_eq!(SCALE.nearest(9.0), 4);
    }

    #[test]
    fn an_end_at_the_outer_stop_is_no_limit() {
        let mut range = between(5.0, 20.0);
        End::Least.put(&SCALE, &mut range, 0);
        assert_eq!(range, Range::up_to(20.0));
        End::Most.put(&SCALE, &mut range, 4);
        assert!(range.is_open());
    }

    #[test]
    fn the_ends_never_pass_each_other() {
        let mut range = between(5.0, 20.0);
        End::Least.put(&SCALE, &mut range, 4);
        assert_eq!(range, between(10.0, 20.0));
        End::Most.put(&SCALE, &mut range, 0);
        assert_eq!(range, between(10.0, 20.0));
        // Also with values between two stops.
        let mut range = between(6.0, 7.0);
        End::Least.put(&SCALE, &mut range, 3);
        assert_eq!(range, between(5.0, 7.0));
        End::Most.put(&SCALE, &mut range, 1);
        assert_eq!(range, between(5.0, 10.0));
        // Each leaves some room for the other one.
        let mut range = Range::default();
        End::Least.put(&SCALE, &mut range, 4);
        assert_eq!(range, Range::from(20.0));
        let mut range = Range::default();
        End::Most.put(&SCALE, &mut range, 0);
        assert_eq!(range, Range::up_to(5.0));
    }

    #[test]
    fn a_key_goes_on_to_the_next_stop() {
        let mut range = Range::default();
        End::Most.step(&SCALE, &mut range, -1);
        assert_eq!(range, Range::up_to(20.0));
        End::Most.step(&SCALE, &mut range, 1);
        assert!(range.is_open());
        End::Least.step(&SCALE, &mut range, 2);
        assert_eq!(range, Range::from(10.0));
        End::Least.step(&SCALE, &mut range, -2);
        assert!(range.is_open());
        // From between two of them it goes to the one on that side.
        for (steps, wanted) in [(1, 10.0), (-1, 5.0)] {
            let mut range = Range::up_to(7.0);
            End::Most.step(&SCALE, &mut range, steps);
            assert_eq!(range, Range::up_to(wanted));
        }
    }

    #[test]
    fn the_pointer_takes_the_end_that_can_move() {
        let line = Rangef::new(0.0, 100.0);
        assert_eq!(nearest_end(line, [20.0, 80.0], 30.0), End::Least);
        assert_eq!(nearest_end(line, [20.0, 80.0], 60.0), End::Most);
        assert_eq!(nearest_end(line, [100.0, 100.0], 100.0), End::Least);
        assert_eq!(nearest_end(line, [0.0, 0.0], 0.0), End::Most);
        assert_eq!(nearest_end(line, [50.0, 50.0], 40.0), End::Least);
        assert_eq!(nearest_end(line, [50.0, 50.0], 60.0), End::Most);
    }
}
