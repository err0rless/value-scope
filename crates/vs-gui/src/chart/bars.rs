//! Columns for figures of several years or days.

use eframe::egui::{Align2, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2};
use vs_core::{Currency, Decimal};

use crate::format;
use crate::theme;
use crate::ui::motion::{self, Spring};
use crate::ui::text;
use crate::ui::widgets::{Trend, paint_step};

/// One figure over time.
pub struct Figure<'a> {
    pub name: &'a str,
    pub currency: Currency,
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
    let known = values.iter().flatten();
    let (low, high) = known.fold((0.0f64, 0.0f64), |(low, high), v| {
        (low.min(*v), high.max(*v))
    });
    let range = (high - low).max(f64::MIN_POSITIVE);
    let y = |v: f64| plot.top() + ((high - v) / range) as f32 * plot.height();
    let zero = if high > low { y(0.0) } else { plot.bottom() };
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
                let r = (width * 0.28).min(5.0) as u8;
                let round = if *value < 0.0 {
                    CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: r,
                        se: r,
                    }
                } else {
                    CornerRadius {
                        nw: r,
                        ne: r,
                        sw: 0,
                        se: 0,
                    }
                };
                if *value < 0.0 {
                    // A loss is hollow, and hangs below the line.
                    let line = Stroke::new(1.5, color);
                    ui.painter()
                        .rect_stroke(bar, round, line, StrokeKind::Inside);
                } else {
                    ui.painter().rect_filled(bar, round, color);
                }
            }
            None => {
                let height = (plot.height() * 0.34).min(30.0);
                let bar = Rect::from_min_max(
                    pos2(x - width / 2.0, zero - height),
                    pos2(x + width / 2.0, zero),
                );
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
            let is_new = match i.checked_sub(every) {
                Some(before) => year(before) != year(i),
                // Two years next to each other would touch.
                None => year(i + every).is_none_or(|next| Some(next) == year(i)),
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
    let text = format::amount(figure.currency, *value);
    let galley = text::fitted_number(ui, &text, theme::semibold, 16.0, 11.0, rect.width());
    let end = text::put(ui.painter(), at, Align2::LEFT_CENTER, galley, theme::text());
    let before = index.checked_sub(1).and_then(|i| figure.values[i].1);
    // A change from or to a loss can't be told in percent.
    if let Some(before) = before.filter(|b| *b > Decimal::ZERO && *value > Decimal::ZERO) {
        let rate = (value - before) / before;
        // The arrow says which way it went.
        let text = format::percent_fine(rate.abs());
        if end.right() + 74.0 < rect.right() {
            let trend = Trend::of(rate.round_dp(4));
            let at = pos2(rect.right(), at.y);
            paint_step(ui, at, Align2::RIGHT_CENTER, &text, trend, 12.0);
        }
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
