//! What something was on earlier days, the middle of all of them, and where it is now.

use std::sync::Arc;

use eframe::egui::{
    Align2, CornerRadius, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, WidgetInfo,
    WidgetType, pos2, vec2,
};
use vs_core::chrono::NaiveDate;
use vs_core::{Decimal, trf};

use super::candles::{DATES, LEGEND};
use super::curve::{Values, dot, months};
use super::{dashed, places, step};
use crate::format;
use crate::theme;
use crate::ui::motion::{self, Spring};
use crate::ui::text;

/// For the scale beside the plot.
const AXIS: f32 = 46.0;
const SMALL: f32 = 13.0;
/// The end of the line.
const DOT: f32 = 4.5;

pub struct Past<'a> {
    /// What the line is about.
    pub name: &'a str,
    /// Days without a value have NaN. They leave a gap.
    pub values: &'a Values,
    /// What the picture shows, see [`ends`].
    pub ends: [f64; 2],
    pub middle: f64,
    /// Stands above the line as long as the pointer isn't on it.
    pub note: &'a str,
    /// What a day without a value has instead.
    pub gap: &'a dyn Fn(NaiveDate) -> &'static str,
    /// How a value is written at the pointer.
    pub write: &'a dyn Fn(f64) -> String,
}

/// A value with as many places as it takes to tell it from others: `132`, `21.4`, `2.85`.
pub fn short(value: f64) -> String {
    let places = match value.abs() {
        v if v >= 99.95 => 0,
        v if v >= 9.995 => 1,
        _ => 2,
    };
    format::number(Decimal::from_f64_retain(value).unwrap_or_default(), places)
}

/// The lowest and the highest value for the picture, with a little room. Where a few days stand
/// far above all others, as after a year of hardly any earnings, the line leaves the picture
/// for them. Otherwise it would be flat everywhere else.
pub fn ends(values: &Values) -> [f64; 2] {
    /// How much higher than most of them the highest one may be.
    const FAR: f64 = 1.8;
    let known = values.iter().map(|(_, value)| *value);
    let mut known: Vec<f64> = known.filter(|value| value.is_finite()).collect();
    let now = known.last().copied();
    known.sort_by(f64::total_cmp);
    let (Some(low), Some(high), Some(now)) = (known.first(), known.last(), now) else {
        return [0.0, 1.0];
    };
    let most = known[(known.len() - 1) * 19 / 20];
    let high = high.min((FAR * most).max(now));
    let room = (0.06 * (high - low)).max(0.002 * high.abs()).max(1e-9);
    [low - room, high + room]
}

/// Draws the line in the place of a chart, with its dates at the same height. Another one of the
/// same days takes its place by bending into it.
pub fn past(ui: &mut Ui, id: Id, rect: Rect, past: &Past) -> Response {
    let response = ui.interact(rect, id, Sense::hover());
    response.widget_info(|| {
        let text = trf!("{} 추이, {}", "{} over time, {}", past.name, past.note);
        WidgetInfo::labeled(WidgetType::Other, true, text)
    });
    let Some(last) = past.values.len().checked_sub(1).filter(|last| *last > 0) else {
        return response;
    };
    let plot = Rect::from_min_max(rect.min + vec2(0.0, LEGEND), rect.max - vec2(AXIS, DATES));
    let [low, high] = past.ends;
    let share = |value: f64| ((value - low) / (high - low)) as f32;
    let wanted = past.values.iter().map(|(_, value)| share(*value)).collect();
    let (heights, left) = bend(ui, id, id.with(past.name), wanted);
    let x = |i: usize| plot.left() + i as f32 / last as f32 * (plot.width() - DOT);
    let y = |share: f32| plot.bottom() - share * plot.height();

    let end = heights[last];
    let now = (!end.is_nan()).then(|| y(end));
    let middle = share(past.middle);
    let middle = y(motion::follow(
        ui.ctx(),
        id.with("middle"),
        middle,
        Spring::SMOOTH,
    ));
    scale(ui, plot, past.ends, 1.0 - left, [Some(middle), now]);
    let line = Stroke::new(1.0, theme::text().gamma_multiply(0.6));
    dashed(ui.painter(), plot.x_range().into(), middle, line);
    months(ui, plot, past.values, 0.0, &x, plot.right() + 20.0);

    let painter = ui.painter();
    let around = plot.expand2(vec2(DOT, 2.0));
    let clipped = painter.with_clip_rect(around.intersect(painter.clip_rect()));
    let points: Vec<Pos2> = (heights.iter().enumerate())
        .map(|(i, share)| pos2(x(i), y(*share)))
        .collect();
    for part in points.split(|point| point.y.is_nan()) {
        if part.len() > 1 {
            let line = Stroke::new(1.6, theme::text());
            clipped.add(Shape::line(part.to_vec(), line));
        }
    }
    label(
        ui,
        plot,
        middle,
        &trf!("중간 {}", "Median {}", short(past.middle)),
    );
    if let Some(now) = now {
        painter.circle_filled(pos2(x(last), now), DOT, theme::text());
        let font = theme::semibold(SMALL + 0.5);
        let at = pos2(rect.right(), now);
        let text = short(past.values[last].1);
        text::paint_number(ui, at, Align2::RIGHT_CENTER, &text, font, theme::text());
    }
    let pointed = response.hover_pos().map(|at| {
        let share = (at.x - plot.left()) / (plot.width() - DOT);
        ((share * last as f32).round().max(0.0) as usize).min(last)
    });
    if let Some(i) = pointed {
        let line = Stroke::new(1.0, theme::faint());
        let painter = ui.painter();
        painter.vline(painter.round_to_pixel_center(x(i)), plot.y_range(), line);
        let at = pos2(x(i), y(heights[i]));
        if plot.expand(2.0).contains(at) {
            dot(painter, at);
        }
    }
    legend(ui, rect, past, pointed);
    response
}

/// What the line is about, or what it says at the pointer.
fn legend(ui: &Ui, rect: Rect, past: &Past, pointed: Option<usize>) {
    let left = Align2::LEFT_CENTER;
    let at = pos2(rect.left(), rect.top() + 5.0);
    let (quiet, strong) = (theme::regular(SMALL), theme::semibold(SMALL));
    let name = text::paint(ui, at, left, past.name, strong.clone(), theme::text());
    let at = pos2(name.right() + 8.0, at.y);
    let Some(i) = pointed else {
        let room = rect.right() - at.x;
        text::paint_elided(ui, at, room, past.note, quiet, theme::muted());
        return;
    };
    let (day, value) = past.values[i];
    let text = match value.is_nan() {
        true => (past.gap)(day).into(),
        false => (past.write)(value),
    };
    let day = format::short_day(day);
    let end = text::paint_number(ui, at, left, &day, quiet, theme::muted());
    let at = pos2(end.right() + 8.0, at.y);
    text::paint_number(ui, at, left, &text, strong, theme::text());
}

/// Lines at round values, which are named beside the plot. Where the middle or the value of now
/// stands there is no room for another one.
fn scale(ui: &Ui, plot: Rect, [low, high]: [f64; 2], shown: f32, taken: [Option<f32>; 2]) {
    let [middle, now] = taken;
    let is_near = |place: Option<f32>, y: f32, least: f32| {
        place.is_some_and(|place| (place - y).abs() < least)
    };
    let painter = ui.painter();
    let wanted = f64::from(plot.height() / 66.0).clamp(2.0, 5.0);
    let step = step(high - low, wanted);
    let line = Stroke::new(1.0, theme::line().gamma_multiply(shown));
    let first = (low / step).ceil();
    for i in 0..12 {
        let value = (first + f64::from(i)) * step;
        if value > high {
            break;
        }
        let y = plot.bottom() - ((value - low) / (high - low)) as f32 * plot.height();
        if !is_near(middle, y, 5.0) {
            painter.hline(plot.x_range(), painter.round_to_pixel_center(y), line);
        }
        if is_near(now, y, 15.0) {
            continue;
        }
        let value = Decimal::from_f64_retain(value).unwrap_or_default();
        let text = format::number(value, places(step));
        let galley = text::number(ui, &text, theme::regular(SMALL));
        let color = theme::muted().gamma_multiply(shown);
        let at = pos2(plot.right() + AXIS, y);
        text::put(painter, at, Align2::RIGHT_CENTER, galley, color);
    }
}

/// Names a line at its start.
fn label(ui: &Ui, plot: Rect, y: f32, text: &str) {
    let galley = text::number(ui, text, theme::semibold(12.5));
    let size = galley.size() + vec2(14.0, 5.0);
    let place = Align2::LEFT_CENTER.anchor_size(pos2(plot.left() + 4.0, y), size);
    let painter = ui.painter();
    painter.rect_filled(place, CornerRadius::from(7.0), theme::knob());
    let middle = Align2::CENTER_CENTER;
    text::put(painter, place.center(), middle, galley, theme::text());
}

/// A line on its way from another one. Heights are shares of the plot.
#[derive(Clone)]
struct Bent {
    of: Id,
    from: Arc<[f32]>,
    shown: Arc<[f32]>,
    frame: u64,
}

/// The heights that are shown instead of the wanted ones, and how much of the way is left. It
/// begins with what was there before, also if that was on its way itself.
fn bend(ui: &Ui, id: Id, of: Id, wanted: Vec<f32>) -> (Arc<[f32]>, f32) {
    let frame = ui.ctx().cumulative_frame_nr();
    let known: Option<Bent> = ui.data(|data| data.get_temp(id));
    let known = known.filter(|known| known.frame + 1 >= frame);
    let known = known.filter(|known| known.shown.len() == wanted.len());
    let from = match known {
        Some(known) if known.of == of => known.from,
        Some(known) => known.shown,
        None => wanted.as_slice().into(),
    };
    let left = motion::follow_from(ui.ctx(), id.with(("left", of)), 1.0, 0.0, Spring::SMOOTH);
    let heights = wanted.into_iter().zip(from.iter());
    let heights = heights.map(|(wanted, from)| match from.is_nan() {
        true => wanted,
        false => wanted + (from - wanted) * left,
    });
    let shown: Arc<[f32]> = heights.collect();
    let bent = Bent {
        of,
        from,
        shown: shown.clone(),
        frame,
    };
    ui.data_mut(|data| data.insert_temp(id, bent));
    (shown, left.clamp(0.0, 1.0))
}

/// Where a value is between the lowest and the highest one of the past, with a tick for the
/// middle of all of them.
pub fn place(painter: &Painter, line: Rect, [low, middle, high]: [f64; 3], now: Option<f64>) {
    const TICK: f32 = 10.0;
    let x = |value: f64| {
        let share = (value - low) / (high - low).max(f64::MIN_POSITIVE);
        line.left() + share.clamp(0.0, 1.0) as f32 * line.width()
    };
    let round = CornerRadius::from(line.height() / 2.0);
    painter.rect_filled(line, round, theme::track());
    let tick = Rect::from_center_size(pos2(x(middle), line.center().y), vec2(1.5, TICK));
    painter.rect_filled(tick, 0.0, theme::data());
    if let Some(now) = now {
        painter.circle_filled(pos2(x(now), line.center().y), DOT, theme::text());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days(values: impl IntoIterator<Item = f64>) -> Vec<(NaiveDate, f64)> {
        values.into_iter().map(|v| (NaiveDate::MIN, v)).collect()
    }

    #[test]
    fn a_few_far_days_dont_make_the_others_flat() {
        // Twenty days of four hundred.
        let values = (0..400).map(|i| {
            if i < 20 {
                900.0
            } else {
                20.0 + f64::from(i % 10)
            }
        });
        let [low, high] = ends(&days(values));
        assert!(low < 20.0 && low > 15.0, "{low}");
        assert!(high > 40.0 && high < 70.0, "{high}");
        // What it is now can always be seen.
        let values = (0..400).map(|i| if i < 380 { 20.0 } else { 900.0 });
        assert!(ends(&days(values))[1] > 900.0);
        let [low, high] = ends(&days([10.0, 30.0, f64::NAN, 20.0]));
        assert!(low < 10.0 && high > 30.0 && high < 33.0, "{low} {high}");
        assert_eq!(ends(&days([f64::NAN])), [0.0, 1.0]);
    }

    #[test]
    fn three_digits_tell_a_value() {
        let all = [0.456, 2.854, 9.999, 21.44, 99.96, 1234.5].map(short);
        assert_eq!(all, ["0.46", "2.85", "10.0", "21.4", "100", "1,234"]);
    }
}
