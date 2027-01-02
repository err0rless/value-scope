//! Columns for figures of several years or days.

use eframe::egui::{
    Align2, Color32, CornerRadius, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};
use vs_core::{Currency, Decimal};

use crate::format;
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
}

impl Unit {
    pub fn text(self, value: Decimal) -> String {
        match self {
            Self::Money(currency) => format::amount(currency, value),
            Self::Shares => format!("{}주", format::count(value)),
            Self::Share => format::percent(value),
        }
    }

    /// How much it has changed, without a direction, and that.
    fn change(self, before: Decimal, now: Decimal) -> Option<(String, Trend)> {
        match self {
            // A change from or to a loss can't be told in percent.
            Self::Money(_) | Self::Shares if before.min(now) <= Decimal::ZERO => None,
            Self::Money(_) | Self::Shares => {
                let rate = (now - before) / before;
                let text = format::percent_fine(rate.abs());
                Some((text, Trend::of(rate.round_dp(4))))
            }
            Self::Share => {
                let more = now - before;
                let text = format!("{}p", format::percent(more.abs()));
                Some((text, Trend::of(more.round_dp(3))))
            }
        }
    }
}

/// One figure over time.
pub struct Figure<'a> {
    pub name: &'a str,
    pub unit: Unit,
    /// Periods and values, oldest first.
    pub values: &'a [(String, Option<Decimal>)],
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
    header(ui, rect, figure, shown);
    if count == 0 {
        let font = theme::regular(12.5);
        let at = plot.center();
        text::paint(
            ui,
            at,
            Align2::CENTER_CENTER,
            "자료 없음",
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
    let [low, high] = ends(&values);
    let y = |v: f64| plot.top() + ((high - v) / (high - low)) as f32 * plot.height();
    let zero = y(0.0);
    let width = (slot * 0.62).clamp(3.0, 34.0);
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
                column(ui.painter(), bar, *value < 0.0, color);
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
        // With many of them only every second period has a name.
        let every = if slot < 26.0 { 2 } else { 1 };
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
            let period = short(&figure.values[i].0, is_new);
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
fn short(period: &str, is_new: bool) -> String {
    match period.split_once('.') {
        Some((year, month)) => {
            let month = month.trim_start_matches('0');
            match is_new {
                true => format!("{}.{month}", year.get(2..).unwrap_or(year)),
                false => format!("{month}월"),
            }
        }
        None => period.into(),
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
        text::paint_number(ui, at, Align2::RIGHT_CENTER, period, font, theme::muted());
    }
    let at = pos2(rect.left(), rect.top() + 29.0);
    let Some(value) = value else {
        let font = theme::semibold(15.0);
        text::paint(
            ui,
            at,
            Align2::LEFT_CENTER,
            "자료 없음",
            font,
            theme::muted(),
        );
        return;
    };
    let text = figure.unit.text(*value);
    let galley = text::fitted_number(ui, &text, theme::semibold, 16.0, 11.0, rect.width());
    let end = text::put(ui.painter(), at, Align2::LEFT_CENTER, galley, theme::text());
    let before = index.checked_sub(1).and_then(|i| figure.values[i].1);
    let change = before.and_then(|before| figure.unit.change(before, *value));
    // The arrow says which way it went.
    if let Some((text, trend)) = change.filter(|_| end.right() + 74.0 < rect.right()) {
        let at = pos2(rect.right(), at.y);
        paint_step(ui, at, Align2::RIGHT_CENTER, &text, trend, 12.0);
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
}
