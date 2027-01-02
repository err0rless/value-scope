//! Columns for figures of several years or days.

use std::borrow::Cow;

use eframe::egui::{
    Align2, Color32, CornerRadius, Id, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, pos2, vec2,
};
use vs_core::{Currency, Decimal, is_english, tr, trf};

use crate::format::{self, own};
use crate::theme;
use crate::ui::motion::{self, Spring};
use crate::ui::text;
use crate::ui::widgets::{Trend, paint_step};

/// What is counted.
#[derive(Clone, Copy)]
pub enum Unit {
    Money(Currency),
    /// How many shares there are.
    Shares,
    /// A part of something else, such as a margin.
    Share,
    /// What one share gets.
    PerShare(Currency),
    /// Money of the user, which can be hidden.
    Own(Currency),
}

impl Unit {
    pub fn text(self, value: Decimal) -> String {
        match self {
            Self::Money(currency) => format::amount(currency, value),
            Self::Shares => trf!("{}주", "{} shares", format::count(value)),
            Self::Share => format::percent(value),
            Self::PerShare(currency) => format::per_share(currency, value),
            Self::Own(currency) => own::sum(currency, value),
        }
    }

    /// How much it has changed, without a direction, and that.
    fn change(self, before: Decimal, now: Decimal) -> Option<(String, Trend)> {
        match self {
            Self::Share => {
                let more = now - before;
                let size = format::percent(more.abs());
                let text = match is_english() {
                    true => format!("{}pp", size.trim_end_matches('%')),
                    false => format!("{size}p"),
                };
                Some((text, Trend::of(more.round_dp(3))))
            }
            // A change from or to a loss can't be told in percent.
            _ if before.min(now) <= Decimal::ZERO => None,
            _ => Some(step((now - before).checked_div(before)?)),
        }
    }
}

/// The size of a change and its direction.
fn step(rate: Decimal) -> (String, Trend) {
    let text = format::percent_fine(rate.abs());
    (text, Trend::of(rate.round_dp(4)))
}

/// What is said of a period next to its value.
pub enum About {
    /// How it has changed since the period before.
    Change,
    /// The same as a rate that isn't made from the two values.
    By(Decimal),
    /// Something else, or nothing at all.
    Words(String),
}

/// One figure over time.
#[derive(Clone, Copy)]
pub struct Figure<'a> {
    pub name: &'a str,
    pub unit: Unit,
    /// Periods and values, oldest first.
    pub values: &'a [(String, Option<Decimal>)],
    /// The part of each value that came only once. It stands on the rest in a lighter tone, and is
    /// cut off where it would make that too small to compare. Empty if there is none.
    pub once: &'a [Decimal],
    pub about: &'a dyn Fn(usize) -> About,
    /// How wide the lines above it are. In a wide picture their two ends would be far apart.
    pub head: f32,
}

impl<'a> Figure<'a> {
    pub fn new(name: &'a str, unit: Unit, values: &'a [(String, Option<Decimal>)]) -> Self {
        Self {
            name,
            unit,
            values,
            once: &[],
            about: &|_| About::Change,
            head: f32::INFINITY,
        }
    }

    /// Every period with its value, for who can't point at a column.
    pub fn said(&self) -> String {
        let all = self
            .values
            .iter()
            .map(|(period, value)| (period_name(period), value));
        let all = all.map(|(period, value)| match value {
            Some(value) => format!("{period} {}", self.unit.text(*value)),
            None => trf!("{period} 알 수 없음", "{period} unknown"),
        });
        all.collect::<Vec<_>>().join(", ")
    }

    /// How many columns share a name, as names may not touch. Years are written in full.
    fn every(&self, ui: &Ui, slot: f32) -> usize {
        let is_month = |(period, _): &(String, _)| period.contains('.');
        let (widest, space, steps) = match self.values.last() {
            Some(last) if !is_month(last) => (last.0.as_str(), 8.0, [1, 2, 5, 10, 20]),
            _ => (tr!("12월", "Nov"), 5.0, [1, 2, 3, 6, 12]),
        };
        let width = text::number(ui, widest, theme::regular(12.0)).size().x + space;
        let fits = |every: &usize| *every as f32 * slot >= width;
        steps.into_iter().find(fits).unwrap_or(steps[4])
    }
}

/// A small chart with the latest value above it. The one under the pointer takes its
/// place. An unknown value leaves an empty frame, as a gap could be taken for zero.
pub fn figure(ui: &mut Ui, id: Id, rect: Rect, figure: &Figure) {
    const HEAD: f32 = 44.0;
    const FOOT: f32 = 20.0;
    let count = figure.values.len();
    let plot = Rect::from_min_max(
        pos2(rect.left(), rect.top() + HEAD),
        pos2(rect.right(), rect.bottom() - FOOT),
    );
    let response = ui.interact(rect, id, Sense::hover());
    let slot = plot.width() / count.max(1) as f32;
    let pointed = response.hover_pos().filter(|_| count > 0).map(|at| {
        let index = ((at.x - plot.left()) / slot).floor().max(0.0) as usize;
        index.min(count - 1)
    });
    let shown = pointed.or(count.checked_sub(1));
    let head = rect.width().min(figure.head);
    header(ui, rect.with_max_x(rect.left() + head), figure, shown);
    if count == 0 {
        let font = theme::regular(12.5);
        let at = plot.center();
        text::paint(
            ui,
            at,
            Align2::CENTER_CENTER,
            tr!("자료 없음", "No data"),
            font,
            theme::muted(),
        );
        return;
    }
    let values: Vec<Option<f64>> = figure
        .values
        .iter()
        .map(|(_, value)| value.map(format::float))
        .collect();
    let once = |i: usize| figure.once.get(i).copied().map_or(0.0, format::float);
    let [low, high] = ends_with(&values, once);
    let y = |v: f64| plot.top() + ((high - v.min(high)) / (high - low)) as f32 * plot.height();
    let zero = y(0.0);
    let width = (slot * 0.62).clamp(3.0, 34.0);
    let every = figure.every(ui, slot);
    for (i, value) in values.iter().enumerate() {
        let x = plot.left() + (i as f32 + 0.5) * slot;
        let is_shown = Some(i) == shown;
        let on = motion::on(ui.ctx(), id.with(("bar", i)), is_shown, Spring::QUICK);
        match value {
            Some(value) => {
                // They grow from the line when they appear.
                let target = y(*value) - zero;
                let grown = motion::follow_from(ui.ctx(), id.with(i), 0.0, target, Spring::SMOOTH);
                let least = if *value < 0.0 { 1.5 } else { -1.5 };
                let end = zero + if grown.abs() < 1.5 { least } else { grown };
                let bar =
                    Rect::from_two_pos(pos2(x - width / 2.0, zero), pos2(x + width / 2.0, end));
                let color = theme::data().gamma_multiply(0.42 + 0.58 * on);
                let once = once(i).min(*value);
                if once > 0.0 {
                    let usual = (value - once) / value.min(high);
                    let joint = zero - usual as f32 * bar.height();
                    on_top(ui.painter(), bar, joint, *value > high, color);
                } else {
                    column(ui.painter(), bar, *value < 0.0, color);
                }
            }
            None => {
                // Above the line, unless there only is room below it.
                let height = (plot.height() * 0.34).min(30.0);
                let end = match zero - height < plot.top() {
                    true => zero + height,
                    false => zero - height,
                };
                let half = width / 2.0;
                let bar = Rect::from_two_pos(pos2(x - half, end), pos2(x + half, zero));
                let line = Stroke::new(1.0, theme::faint().gamma_multiply(0.6));
                ui.painter().rect_stroke(bar, 4.0, line, StrokeKind::Inside);
                let font = theme::regular(12.0);
                text::paint(
                    ui,
                    bar.center(),
                    Align2::CENTER_CENTER,
                    "?",
                    font,
                    theme::muted(),
                );
            }
        }
        // With many of them only some have a name.
        if (count - 1 - i).is_multiple_of(every) {
            let at = pos2(x, rect.bottom() - 7.0);
            let color = theme::muted().lerp_to_gamma(theme::text(), on);
            let year = |i: usize| Some(figure.values.get(i)?.0.split_once('.')?.0);
            let month = |i: usize| Some(figure.values.get(i)?.0.split_once('.')?.1);
            let is_yearly = year(0) != year(1) && month(0) == month(1);
            let is_new = match i.checked_sub(every) {
                Some(before) => year(before) != year(i),
                // Two years next to each other would touch, unless there is only one column for
                // each, which leaves room for it.
                None => is_yearly || year(i + every).is_none_or(|next| Some(next) == year(i)),
            };
            let fits = |text: &str| {
                let width = text::number(ui, text, theme::regular(12.0)).size().x;
                width + 5.0 <= slot * every as f32
            };
            let period = short(&figure.values[i].0, is_new, fits);
            text::paint_number(
                ui,
                at,
                Align2::CENTER_CENTER,
                &period,
                theme::regular(12.0),
                color,
            );
        }
    }
    let line = Stroke::new(1.0, theme::thin(0x40));
    let y = ui.painter().round_to_pixel_center(zero);
    ui.painter().hline(plot.x_range(), y, line);
}

/// The lowest and the highest value of the picture, which has the line in it. If there is nothing
/// but zeros, all of it is above the line, so that they stay on that.
fn ends(values: &[Option<f64>]) -> [f64; 2] {
    let known = values.iter().flatten();
    let (low, high) = known.fold((0.0f64, 0.0f64), |(low, high), v| {
        (low.min(*v), high.max(*v))
    });
    match high > low {
        true => [low, high],
        false => [0.0, 1.0],
    }
}

/// The same for values with a part that came only once. That may not make all the others small.
fn ends_with(values: &[Option<f64>], once: impl Fn(usize) -> f64) -> [f64; 2] {
    const MOST: f64 = 1.6;
    let usual = values.iter().enumerate();
    let usual: Vec<_> = usual.map(|(i, v)| v.map(|v| v - once(i))).collect();
    let [low, most] = ends(values);
    let [_, high] = ends(&usual);
    match usual.iter().flatten().any(|v| *v > 0.0) {
        true => [low, most.min(MOST * high)],
        false => [low, most],
    }
}

/// Stands on the line, with what came only once above the joint. What goes on beyond the picture
/// fades out at its upper end.
fn on_top(painter: &Painter, bar: Rect, joint: f32, is_cut: bool, color: Color32) {
    const GAP: f32 = 1.5;
    let light = color.gamma_multiply(0.42);
    painter.rect_filled(bar.with_min_y(joint), CornerRadius::ZERO, color);
    let rest = bar.with_max_y((joint - GAP).max(bar.top()));
    if !is_cut {
        column(painter, rest, false, light);
        return;
    }
    let middle = rest.top() + 0.7 * rest.height();
    let mut mesh = Mesh::default();
    for (y, color) in [
        (rest.top(), Color32::TRANSPARENT),
        (middle, light),
        (rest.bottom(), light),
    ] {
        mesh.colored_vertex(pos2(rest.left(), y), color);
        mesh.colored_vertex(pos2(rest.right(), y), color);
    }
    for first in [0, 2] {
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first + 1, first + 2, first + 3);
    }
    painter.add(Shape::mesh(mesh));
}

/// Stands on the line. A loss is hollow, and hangs below it.
fn column(painter: &Painter, bar: Rect, is_loss: bool, color: Color32) {
    let r = (bar.width() * 0.28).min(5.0) as u8;
    let square = CornerRadius::ZERO;
    if is_loss {
        let round = CornerRadius {
            sw: r,
            se: r,
            ..square
        };
        let line = Stroke::new((bar.width() * 0.3).min(1.5), color);
        painter.rect_stroke(bar, round, line, StrokeKind::Inside);
    } else {
        let round = CornerRadius {
            nw: r,
            ne: r,
            ..square
        };
        painter.rect_filled(bar, round, color);
    }
}

/// `2026.09` takes too much room below a column. The year only stands where a new one starts.
/// In English its month has to do without if both don't fit.
fn short(period: &str, is_new: bool, fits: impl Fn(&str) -> bool) -> String {
    let Some((year, month)) = period.split_once('.') else {
        return period.into();
    };
    let month = month.trim_start_matches('0');
    let year = year.get(2..).unwrap_or(year);
    if !is_english() {
        return match is_new {
            true => format!("{year}.{month}"),
            false => format!("{month}월"),
        };
    }
    let Ok(month) = month.parse() else {
        return period.into();
    };
    let month = format::month(month);
    if !is_new {
        return month;
    }
    let both = format!("{month} ’{year}");
    match fits(&both) {
        true => both,
        false => format!("’{year}"),
    }
}

/// A period as it is read: `2026.09`, which is `Sep 2026` in English.
pub fn period_name(period: &str) -> Cow<'_, str> {
    let parts = period.split_once('.').filter(|_| is_english());
    let month = parts.and_then(|(year, month)| Some((year, month.parse().ok()?)));
    match month {
        Some((year, month @ 1..=12)) => format!("{} {year}", format::month(month)).into(),
        _ => period.into(),
    }
}

/// The name, the value and how it has changed since the period before.
fn header(ui: &Ui, rect: Rect, figure: &Figure, shown: Option<usize>) {
    let at = pos2(rect.left(), rect.top() + 9.0);
    let name = theme::regular(12.5);
    let name = text::paint(
        ui,
        at,
        Align2::LEFT_CENTER,
        figure.name,
        name,
        theme::muted(),
    );
    let Some(index) = shown else { return };
    let (period, value) = &figure.values[index];
    let at = pos2(rect.right(), rect.top() + 9.0);
    if name.right() + 60.0 < rect.right() {
        let font = theme::regular(12.0);
        text::paint_number(
            ui,
            at,
            Align2::RIGHT_CENTER,
            &period_name(period),
            font,
            theme::muted(),
        );
    }
    let at = pos2(rect.left(), rect.top() + 29.0);
    let Some(value) = value else {
        let font = theme::semibold(15.0);
        text::paint(
            ui,
            at,
            Align2::LEFT_CENTER,
            tr!("자료 없음", "No data"),
            font,
            theme::muted(),
        );
        return;
    };
    let text = figure.unit.text(*value);
    let galley = text::fitted_number(ui, &text, theme::semibold, 16.0, 11.0, rect.width());
    let end = text::put(ui.painter(), at, Align2::LEFT_CENTER, galley, theme::text());
    let right = pos2(rect.right(), at.y);
    let change = match (figure.about)(index) {
        About::Change => {
            let before = index.checked_sub(1).and_then(|i| figure.values[i].1);
            before.and_then(|before| figure.unit.change(before, *value))
        }
        About::By(rate) => Some(step(rate)),
        About::Words(words) => {
            let room = rect.right() - end.right() - 12.0;
            let words = text::elided(ui, &words, theme::regular(12.0), room);
            let anchor = Align2::RIGHT_CENTER;
            text::put(ui.painter(), right, anchor, words, theme::muted());
            None
        }
    };
    // The arrow says which way it went.
    if let Some((text, trend)) = change.filter(|_| end.right() + 74.0 < rect.right()) {
        paint_step(ui, right, Align2::RIGHT_CENTER, &text, trend, 12.0);
    }
}

/// Columns next to each other, which end at the right edge. A loss hangs below the line, and
/// the last one counts. What is unknown leaves its place free.
fn columns(painter: &Painter, plot: Rect, slot: f32, width: f32, values: &[Option<f64>]) {
    let [low, high] = ends(values);
    let y = |v: f64| plot.top() + ((high - v) / (high - low)) as f32 * plot.height();
    let zero = y(0.0);
    let last = values.len().saturating_sub(1);
    for (i, value) in values.iter().enumerate() {
        let Some(value) = value else { continue };
        let x = plot.right() - (last - i) as f32 * slot - slot / 2.0;
        let least = if *value < 0.0 { 1.5 } else { -1.5 };
        let way = y(*value) - zero;
        let end = zero + if way.abs() < 1.5 { least } else { way };
        let half = width / 2.0;
        let bar = Rect::from_two_pos(pos2(x - half, zero), pos2(x + half, end));
        let strength = if i == last { 1.0 } else { 0.42 };
        column(
            painter,
            bar,
            *value < 0.0,
            theme::data().gamma_multiply(strength),
        );
    }
}

/// A figure over several years, as small as a word. It only shows a direction.
pub fn marks(painter: &Painter, right: Pos2, values: &[Option<f64>]) {
    const SLOT: f32 = 6.0;
    const HEIGHT: f32 = 14.0;
    let size = vec2(SLOT * values.len() as f32, HEIGHT);
    let plot = Align2::RIGHT_CENTER.anchor_size(right, size);
    columns(painter, plot, SLOT, 3.5, values);
}

/// The same large enough to read every value.
pub fn years(ui: &Ui, rect: Rect, values: &[(String, Option<Decimal>)], is_percent: bool) {
    const TEXT: f32 = 16.0;
    let slot = rect.width() / values.len().max(1) as f32;
    let plot = rect.shrink2(vec2(0.0, TEXT + 2.0));
    let heights: Vec<_> = values.iter().map(|(_, v)| v.map(format::float)).collect();
    columns(ui.painter(), plot, slot, (slot * 0.56).min(24.0), &heights);
    let last = values.len().saturating_sub(1);
    for (i, (name, value)) in values.iter().enumerate() {
        let x = rect.left() + (i as f32 + 0.5) * slot;
        let color = if i == last {
            theme::text()
        } else {
            theme::muted()
        };
        let text = match value {
            Some(value) if is_percent => format::percent(*value),
            Some(value) => format::quantity(*value),
            None => format::UNKNOWN.into(),
        };
        let middle = Align2::CENTER_CENTER;
        let at = pos2(x, rect.top() + TEXT / 2.0);
        let galley = text::fitted_number(ui, &text, theme::regular, 12.0, 9.0, slot - 2.0);
        text::put(ui.painter(), at, middle, galley, color);
        let at = pos2(x, rect.bottom() - TEXT / 2.0);
        text::paint_number(ui, at, middle, name, theme::regular(12.0), color);
    }
}

/// How much more was bought or sold on each day, oldest first. Buying goes up.
pub fn balance(ui: &mut Ui, id: Id, rect: Rect, values: &[Option<Decimal>]) -> Option<usize> {
    let count = values.len();
    if count == 0 {
        return None;
    }
    let response = ui.interact(rect, id, Sense::hover());
    let slot = rect.width() / count as f32;
    let pointed = response.hover_pos().map(|at| {
        let index = ((at.x - rect.left()) / slot).floor().max(0.0) as usize;
        index.min(count - 1)
    });
    let most = values
        .iter()
        .flatten()
        .map(|v| format::float(*v).abs())
        .fold(0.0, f64::max);
    let middle = rect.center().y;
    let half = rect.height() / 2.0;
    let width = (slot * 0.66).clamp(2.0, 12.0);
    for (i, value) in values.iter().enumerate() {
        let x = rect.left() + (i as f32 + 0.5) * slot;
        let is_pointed = pointed == Some(i);
        let Some(value) = value else {
            ui.painter()
                .circle_filled(pos2(x, middle), 1.2, theme::faint());
            continue;
        };
        let share = if most > 0.0 {
            (format::float(*value) / most) as f32
        } else {
            0.0
        };
        let end = middle - share * half;
        let bar = Rect::from_two_pos(pos2(x - width / 2.0, middle), pos2(x + width / 2.0, end));
        let color = Trend::of(*value).mark();
        let strength = match pointed {
            None => 0.6,
            Some(_) if is_pointed => 1.0,
            Some(_) => 0.35,
        };
        ui.painter()
            .rect_filled(bar, 1.5, color.gamma_multiply(strength));
    }
    let line = Stroke::new(1.0, theme::thin(0x40));
    let y = ui.painter().round_to_pixel_center(middle);
    ui.painter().hline(rect.x_range(), y, line);
    pointed
}

/// Where a figure stands on a scale that is fixed for it, so stocks can be compared. What
/// is beyond the scale is at its end.
pub fn place_on_scale(ui: &Ui, rect: Rect, share: f32) {
    let painter = ui.painter();
    let round = CornerRadius::from(rect.height() / 2.0);
    painter.rect_filled(rect, round, theme::well());
    let share = share.clamp(0.0, 1.0);
    let filled = rect.with_max_x(rect.left() + (rect.width() * share).max(rect.height()));
    painter.rect_filled(filled, round, theme::data().gamma_multiply(0.8));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_at_all_has_no_height() {
        // The share of the picture that is above a value.
        let above = |values: &[Option<f64>], value: f64| {
            let [low, high] = ends(values);
            (high - value) / (high - low)
        };
        assert_eq!(above(&[Some(0.0), None, Some(0.0)], 0.0), 1.0);
        assert_eq!(above(&[], 0.0), 1.0);
        assert_eq!(above(&[Some(2.0), Some(4.0)], 4.0), 0.0);
        assert_eq!(above(&[Some(-2.0), None], 0.0), 0.0);
        assert_eq!(above(&[Some(-2.0), Some(2.0)], 0.0), 0.5);
    }

    #[test]
    fn what_came_only_once_doesnt_make_the_others_small() {
        let values = [Some(4.0), Some(20.0), Some(5.0), None];
        let with = |part: f64| ends_with(&values, |i| if i == 1 { part } else { 0.0 });
        assert_eq!(with(0.0), [0.0, 20.0]);
        assert_eq!(with(15.5), [0.0, 8.0]);
        // A little more is no reason to cut it off.
        let near = [Some(4.0), Some(6.0), Some(5.0)];
        let ends = ends_with(&near, |i| if i == 1 { 1.5 } else { 0.0 });
        assert_eq!(ends, [0.0, 6.0]);
        // Nothing else can be compared with it.
        let alone = ends_with(&[Some(0.0), Some(6.0)], |i| if i == 1 { 6.0 } else { 0.0 });
        assert_eq!(alone, [0.0, 6.0]);
    }
}
