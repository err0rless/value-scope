//! A value over time as one line, and the yields of a country by how long they run.

use eframe::egui::{
    Align2, CornerRadius, Id, Painter, Pos2, Rangef, Rect, Response, Sense, Shape, Stroke, Ui,
    WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::{Datelike, Days, Months, NaiveDate};
use vs_core::{Phrase, phrase, trf};

use super::bend::{Bent, bend};
use super::{Scale, step};
use crate::format;
use crate::theme;
use crate::ui::motion::{self, Spring};
use crate::ui::text;
use crate::ui::wheels::Faces;
use crate::ui::within;

/// The line of months below the plot.
pub const FOOT: f32 = 28.0;
/// The scale beside it.
const AXIS: f32 = 60.0;
const SMALL: f32 = 13.0;

/// By day, oldest first.
pub type Values = [(NaiveDate, f64)];

/// A value over time.
pub struct Curve<'a> {
    /// For screen readers.
    pub name: &'a str,
    /// In another unit for the same days.
    pub values: Faces<&'a Values>,
    /// How many of them can be seen, from the newest on.
    pub count: usize,
    /// How a value is written at the pointer.
    pub write: &'a dyn Fn(f64) -> String,
    /// How it is written on the scale. There is none without it.
    pub scale: Option<&'a dyn Fn(f64) -> String>,
    /// At the end of the line of months.
    pub note: &'a str,
}

/// The spans that a curve can show, in months.
const SPANS: [(u32, Phrase); 6] = [
    (1, phrase("1개월", "1M")),
    (3, phrase("3개월", "3M")),
    (6, phrase("6개월", "6M")),
    (12, phrase("1년", "1Y")),
    (36, phrase("3년", "3Y")),
    (60, phrase("5년", "5Y")),
];

/// Those of at least that many months that the values reach back for. The first one is there
/// for anything.
pub fn spans<T>(
    values: &[(NaiveDate, T)],
    least: u32,
) -> impl Iterator<Item = (u32, &'static str)> + use<T> {
    let ends = values.first().zip(values.last());
    let ends = ends.map(|((oldest, _), (newest, _))| (*oldest, *newest));
    let fits = move |months: u32| {
        ends.is_some_and(|(oldest, newest)| {
            // The first day of a span may be a holiday.
            let start = newest.checked_sub_months(Months::new(months));
            let start = start.and_then(|start| start.checked_add_days(Days::new(10)));
            months == least || start.is_some_and(|start| oldest <= start)
        })
    };
    let spans = SPANS
        .into_iter()
        .filter(move |(months, _)| *months >= least);
    let spans = spans.filter(move |(months, _)| fits(*months));
    spans.map(|(months, name)| (months, name.get()))
}

/// The span that was chosen, or else the next shorter one.
pub fn nearest(spans: &[(u32, &str)], chosen: u32) -> u32 {
    let mut months = spans.iter().map(|(months, _)| *months);
    let first = months.next().unwrap_or(1);
    let fits = months.rfind(|months| *months <= chosen);
    fits.unwrap_or(first)
}

/// How many of the values are not older than that many months before the newest one.
pub fn since(values: &Values, months: u32) -> usize {
    let Some((last, _)) = values.last() else {
        return 0;
    };
    let start = last.checked_sub_months(Months::new(months));
    let before = values.partition_point(|(day, _)| start.is_some_and(|start| *day < start));
    values.len() - before
}

/// Draws the line. Another number of values zooms to them, and with another unit it bends.
pub fn curve(ui: &mut Ui, id: Id, rect: Rect, curve: &Curve) -> Response {
    curve_at(ui, None, id, rect, curve)
}

/// The same where other lines may have been before, which bend into this one. `place` is the
/// same for all of them, and `id` is only its own.
pub fn curve_at(ui: &mut Ui, place: Option<Id>, id: Id, rect: Rect, curve: &Curve) -> Response {
    const DOT: f32 = 4.5;
    let response = ui.interact(rect, id, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, curve.name));
    let Faces { both, turn } = &curve.values;
    let all = *curve.values.front();
    let Some(last) = all.len().checked_sub(1).filter(|last| *last > 0) else {
        return response;
    };
    let end = if curve.scale.is_some() { AXIS } else { DOT };
    let plot = Rect::from_min_max(rect.min, rect.max - vec2(end, FOOT));
    let first = all.len() - curve.count.clamp(2, all.len());
    let from = motion::follow(
        ui.ctx(),
        id.with("from"),
        // In shares of a value, as it stops a tenth of a unit before the target.
        first as f32 * 16.0,
        Spring::SMOOTH,
    ) / 16.0;
    let from = within(from, 0.0, last as f32 - 1.0);
    // Every unit has its own.
    let scales = turn.faces([0, 1].map(|i| scale(ui, id.with(i), &both[i][first..])));
    let height = |v: f64, [low, high]: [f64; 2]| {
        plot.bottom() - ((v - low) / (high - low)) as f32 * plot.height()
    };
    let x = |i: usize| plot.left() + (i as f32 - from) / (last as f32 - from) * plot.width();
    let y = |i: usize| turn.place([0, 1].map(|unit| height(both[unit][i].1, scales.both[unit])));

    // One more in front, so the line goes on to the edge while it moves.
    let seen = (from.floor() as usize)..all.len();
    let line: Vec<Pos2> = seen.map(|i| pos2(x(i), y(i))).collect();
    let Bent { line, way } = match place {
        Some(place) => bend(ui, place, id, rect, line),
        None => Bent { line, way: 1.0 },
    };
    let painter = ui.painter().clone();
    let opacity = ui.opacity();
    // What names the values comes with them.
    ui.multiply_opacity(way);
    if let Some(write) = curve.scale {
        let ends = *scales.front();
        levels(ui, plot, ends, &|value| height(value, ends), write);
    }
    let pointed = response.hover_pos().map(|at| {
        let share = ((at.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
        (from + share * (last as f32 - from)).round() as usize
    });
    let note = note(ui, rect, plot, curve.note);
    months(ui, plot, all, from, &x, note);
    ui.set_opacity(opacity);
    let end = line[line.len() - 1];
    let clip = Rect::from_min_max(
        plot.min - vec2(0.0, 12.0),
        pos2(rect.right(), plot.bottom() + 6.0),
    );
    let clipped = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
    clipped.add(Shape::line(line, Stroke::new(2.0, theme::text())));
    clipped.circle_filled(end, DOT, theme::text());
    if let Some(i) = pointed.filter(|i| *i <= last) {
        let (day, value) = all[i];
        let at = pos2(x(i).max(plot.left()), y(i));
        let words = [format::full_day(day), (curve.write)(value)];
        reading(ui, rect, plot, at, &words);
    }
    response
}

/// The values at the lower and the upper edge, on their way to what fits.
fn scale(ui: &Ui, id: Id, seen: &Values) -> [f64; 2] {
    let wanted = fitting(seen.iter().map(|(_, value)| *value));
    let known: Option<Scale> = ui.data(|data| data.get_temp(id));
    let mut scale = known.unwrap_or(Scale::at(wanted));
    scale.follow(ui, wanted);
    ui.data_mut(|data| data.insert_temp(id, scale));
    scale.ends
}

/// The lowest and the highest value with a little room. What hardly moves stays flat.
fn fitting(values: impl Iterator<Item = f64>) -> [f64; 2] {
    let (low, high) = values.fold((f64::MAX, f64::MIN), |(low, high), v| {
        (low.min(v), high.max(v))
    });
    if low > high {
        return [0.0, 1.0];
    }
    let least = (high.abs() * 0.004).max(1e-9);
    let room = (least - (high - low)).max(0.0) / 2.0 + 0.04 * (high - low);
    [low - room, high + room]
}

/// Between two lines. A single one tells nothing about the distance, so there are two at least.
fn level_step([low, high]: [f64; 2], wanted: f64) -> f64 {
    let count = |step: f64| (high / step).floor() - (low / step).ceil() + 1.0;
    let steps = [1.0, 1.5, 2.0, 3.0].map(|more| step(high - low, wanted * more));
    let fits = steps.iter().find(|step| count(**step) >= 2.0);
    *fits.unwrap_or(&steps[0])
}

/// Lines at round values, which are named beside the plot.
fn levels(
    ui: &Ui,
    plot: Rect,
    [low, high]: [f64; 2],
    y: &dyn Fn(f64) -> f32,
    write: &dyn Fn(f64) -> String,
) {
    let wanted = f64::from(plot.height() / 44.0).clamp(2.0, 6.0);
    let step = level_step([low, high], wanted);
    let mut value = (low / step).ceil() * step;
    let line = Stroke::new(1.0, theme::line());
    while value <= high {
        let at = y(value);
        let painter = ui.painter();
        painter.hline(plot.x_range(), painter.round_to_pixel_center(at), line);
        let at = pos2(plot.right() + AXIS, at);
        let galley =
            text::fitted_number(ui, &write(value), theme::regular, SMALL, 10.0, AXIS - 8.0);
        text::put(painter, at, Align2::RIGHT_CENTER, galley, theme::muted());
        value += step;
    }
}

/// Words at the end of the line of months. Returns where they begin.
fn note(ui: &Ui, rect: Rect, plot: Rect, words: &str) -> f32 {
    if words.is_empty() {
        return plot.right() + 20.0;
    }
    let at = pos2(rect.right(), foot(plot));
    let font = theme::regular(SMALL);
    let place = text::paint(ui, at, Align2::RIGHT_CENTER, words, font, theme::muted());
    place.left() - 20.0
}

fn foot(plot: Rect) -> f32 {
    plot.bottom() + FOOT - 8.0
}

/// Every how many months one has a name, if that much room belongs to each. They are always the
/// same ones of a year.
pub(super) fn every(width: f32) -> u32 {
    const BETWEEN: f32 = 52.0;
    let wide = |every: &u32| width * *every as f32 >= BETWEEN;
    [1, 2, 3, 6].into_iter().find(wide).unwrap_or(12)
}

/// Names the months where they begin, as many as fit.
pub(super) fn months(
    ui: &Ui,
    plot: Rect,
    values: &Values,
    from: f32,
    x: &dyn Fn(usize) -> f32,
    end: f32,
) {
    let first = from.ceil() as usize;
    let starts: Vec<usize> = (first.max(1)..values.len())
        .filter(|&i| month(values[i].0) != month(values[i - 1].0))
        .collect();
    let every = every(plot.width() / starts.len().max(1) as f32);
    if every == 12 {
        let mut years: Vec<usize> = starts;
        years.retain(|&i| values[i].0.month() == 1);
        return self::years(ui, plot, values, first, &years, x, end);
    }
    for i in starts {
        let date = values[i].0;
        if !date.month0().is_multiple_of(every) {
            continue;
        }
        // January says which year begins.
        let text = match date.month() {
            1 => trf!("{}년", "{}", date.year()),
            month => format::month(month),
        };
        let galley = text::line(ui, &text, theme::regular(SMALL));
        let half = galley.size().x / 2.0;
        if x(i) - half < plot.left() - 1.0 || x(i) + half > end.min(plot.right() + 20.0) {
            continue;
        }
        let at = pos2(x(i), foot(plot));
        text::put(
            ui.painter(),
            at,
            Align2::CENTER_CENTER,
            galley,
            theme::muted(),
        );
    }
}

/// Names each year below the middle of its days, with a mark where one ends. A name below its
/// first day would seem to belong to both. `starts` are the first days of all but the first.
fn years(
    ui: &Ui,
    plot: Rect,
    values: &Values,
    first: usize,
    starts: &[usize],
    x: &dyn Fn(usize) -> f32,
    end: f32,
) {
    let Some(last) = values.len().checked_sub(1) else {
        return;
    };
    let painter = ui.painter();
    let line = Stroke::new(1.0, theme::faint());
    // At the very end there is no year that it would begin.
    for &i in starts.iter().filter(|&&i| x(last) - x(i) > 6.0) {
        let at = painter.round_to_pixel_center(x(i));
        painter.vline(at, foot(plot) - 5.0..=foot(plot) + 5.0, line);
    }
    let begins = [first.min(last)].into_iter().chain(starts.iter().copied());
    let ends = starts.iter().copied().chain([last]);
    for (from, to) in begins.zip(ends) {
        let text = format!("’{:02}", values[from].0.year().rem_euclid(100));
        let galley = text::line(ui, &text, theme::regular(SMALL));
        let (left, right) = (x(from).max(plot.left()), x(to));
        let middle = (left + right) / 2.0;
        // A year that has only begun has no room for a name.
        if right - left < galley.size().x + 16.0 || middle + galley.size().x / 2.0 > end {
            continue;
        }
        let at = pos2(middle, foot(plot));
        text::put(painter, at, Align2::CENTER_CENTER, galley, theme::muted());
    }
}

fn month(date: NaiveDate) -> (i32, u32) {
    (date.year(), date.month())
}

/// What the line says at the pointer: a dot on it, and the day and the value above.
fn reading(ui: &Ui, rect: Rect, plot: Rect, at: Pos2, [day, value]: &[String; 2]) {
    const HEIGHT: f32 = 26.0;
    let painter = ui.painter();
    let day = text::number(ui, day, theme::regular(SMALL));
    let value = text::number(ui, value, theme::semibold(SMALL + 0.5));
    let width = day.size().x + value.size().x + 8.0 + 20.0;
    let room = Rangef::new(rect.left() + width / 2.0, rect.right() - width / 2.0);
    let middle = within(at.x, room.min, room.max);
    // Over the plot, or in it where the line leaves the place free.
    let top = plot.top() - HEIGHT - 2.0;
    let chip = Rect::from_center_size(pos2(middle, top + HEIGHT / 2.0), vec2(width, HEIGHT));
    let line = Stroke::new(1.0, theme::faint());
    let x = painter.round_to_pixel_center(at.x);
    painter.vline(x, chip.bottom()..=plot.bottom(), line);
    dot(painter, at);
    painter.rect_filled(chip, CornerRadius::from(HEIGHT / 2.0), theme::knob());
    let left = chip.left_center() + vec2(10.0, 0.0);
    let end = text::put(painter, left, Align2::LEFT_CENTER, day, theme::muted());
    let left = pos2(end.right() + 8.0, left.y);
    text::put(painter, left, Align2::LEFT_CENTER, value, theme::text());
}

/// A point that stands out from the lines that go through it.
pub(super) fn dot(painter: &Painter, at: Pos2) {
    painter.circle_filled(at, 6.5, theme::knob());
    painter.circle_filled(at, 4.0, theme::text());
}

/// Yields of one country on a day.
pub struct Yields {
    /// What the line is called.
    pub name: String,
    /// One for each term, the shortest first. Some may be unknown.
    pub values: Vec<Option<f64>>,
}

/// How strong and how thick the lines are, the newest first.
const LOOKS: [(f32, f32); 3] = [(1.0, 2.0), (0.5, 1.5), (0.28, 1.5)];

/// The yields by term, now and before. The newest line comes first and is the one to read.
/// `chosen` is the term that the page is about. Another line with the same `place` bends into the
/// newest one.
pub fn yields(
    ui: &mut Ui,
    place: Id,
    id: Id,
    rect: Rect,
    terms: &[&str],
    lines: &[Yields],
    chosen: Option<usize>,
) -> Response {
    /// For the names of the lines.
    const END: f32 = 76.0;
    let response = ui.interact(rect, id, Sense::hover());
    let now = lines.first().map_or(&[][..], |line| &line.values);
    response.widget_info(|| {
        let all = terms.iter().zip(now);
        let all = all.map(|(term, value)| match value {
            Some(value) => format!("{term} {value:.2}%"),
            None => format!("{term} {}", format::UNKNOWN),
        });
        let text = trf!(
            "금리 곡선 {}",
            "Yield curve {}",
            all.collect::<Vec<_>>().join(", ")
        );
        WidgetInfo::labeled(WidgetType::Other, true, text)
    });
    // The values stand above the line, and the first term has room beside it.
    let plot = Rect::from_min_max(
        rect.min + vec2(18.0, 20.0),
        rect.max - vec2(END, FOOT + 2.0),
    );
    let known = lines.iter().flat_map(|line| line.values.iter().flatten());
    let [low, high] = fitting(known.copied());
    let last = terms.len().max(2) - 1;
    let x = |i: usize| plot.left() + i as f32 / last as f32 * plot.width();
    let y = |v: f64| plot.bottom() - ((v - low) / (high - low)) as f32 * plot.height();
    let points = |line: &Yields| -> Vec<Pos2> {
        let points = line.values.iter().enumerate();
        let points = points.filter_map(|(i, value)| Some(pos2(x(i), y((*value)?))));
        points.collect()
    };
    let newest = lines.first().map(points).unwrap_or_default();
    let Bent { line: newest, way } = bend(ui, place, id, rect, newest);
    let above = ui.painter().clone();
    let opacity = ui.opacity();
    ui.multiply_opacity(way);
    let painter = ui.painter();
    // The older ones below the newest.
    for (line, (strength, width)) in lines.iter().zip(LOOKS).skip(1).rev() {
        let color = theme::text().gamma_multiply(strength);
        painter.add(Shape::line(points(line), Stroke::new(width, color)));
    }
    let (_, width) = LOOKS[0];
    above.add(Shape::line(newest, Stroke::new(width, theme::text())));
    for (i, term) in terms.iter().enumerate() {
        let is_chosen = chosen == Some(i);
        let (color, font) = if is_chosen {
            (theme::text(), theme::semibold(SMALL))
        } else {
            (theme::muted(), theme::regular(SMALL))
        };
        let at = pos2(x(i), rect.bottom() - 8.0);
        text::paint(ui, at, Align2::CENTER_CENTER, term, font.clone(), color);
        let Some(value) = now.get(i).copied().flatten() else {
            continue;
        };
        let at = pos2(x(i), y(value));
        if is_chosen {
            dot(painter, at);
        } else {
            painter.circle_filled(at, 3.0, theme::text());
        }
        let text = format!("{value:.2}%");
        let at = at - vec2(0.0, 18.0);
        text::paint_number(ui, at, Align2::CENTER_CENTER, &text, font, color);
    }
    // Every line has its name where it ends, moved apart where they end close together.
    let ends = lines.iter().zip(LOOKS);
    let mut names: Vec<(f32, &str, f32)> = ends
        .filter_map(|(line, (strength, _))| {
            let value = line.values.iter().rev().find_map(|value| *value)?;
            Some((y(value), line.name.as_str(), strength))
        })
        .collect();
    names.sort_by(|a, b| a.0.total_cmp(&b.0));
    spread(&mut names, plot);
    for (y, name, strength) in names {
        let at = pos2(plot.right() + 16.0, y);
        let (font, color) = if strength == 1.0 {
            (theme::semibold(SMALL), theme::text())
        } else {
            (theme::regular(SMALL), theme::muted())
        };
        text::paint(ui, at, Align2::LEFT_CENTER, name, font, color);
    }
    ui.set_opacity(opacity);
    response
}

/// Moves names apart that would cover each other. They come from above.
fn spread(names: &mut [(f32, &str, f32)], plot: Rect) {
    const LINE: f32 = 17.0;
    for i in 1..names.len() {
        names[i].0 = names[i].0.max(names[i - 1].0 + LINE);
    }
    // What was pushed out below goes up again, and takes the others with it.
    let mut lowest = plot.bottom() + 6.0;
    for name in names.iter_mut().rev() {
        name.0 = name.0.min(lowest);
        lowest = name.0 - LINE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_hardly_moves_stays_flat() {
        let [low, high] = fitting([100.0, 100.01].into_iter());
        assert!(high - low > 0.3, "{low} {high}");
        let [low, high] = fitting([50.0, 150.0].into_iter());
        assert!(low < 50.0 && high > 150.0 && high - low < 120.0);
        assert_eq!(fitting(std::iter::empty()), [0.0, 1.0]);
    }

    #[test]
    fn as_many_months_have_names_as_there_is_room_for() {
        let named = [100.0, 52.0, 30.0, 18.0, 9.0, 2.0].map(every);
        assert_eq!(named, [1, 1, 2, 3, 6, 12]);
    }

    #[test]
    fn a_scale_has_two_lines_at_least() {
        assert_eq!(level_step([2.6, 3.0], 3.0), 0.2);
        // Only 600 is a multiple of 200 in there.
        assert_eq!(level_step([410.0, 660.0], 2.3), 100.0);
        assert_eq!(level_step([0.0, 0.0], 3.0), 1.0);
    }

    #[test]
    fn names_of_lines_never_cover_each_other() {
        let plot = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 60.0));
        let mut names = [(50.0, "a", 1.0), (52.0, "b", 0.5), (59.0, "c", 0.3)];
        spread(&mut names, plot);
        assert!(names.windows(2).all(|two| two[1].0 - two[0].0 >= 17.0));
        assert!(names[2].0 <= plot.bottom() + 6.0);
    }
}
