//! The chart of a stock: candles, averages and volume, which can be moved and zoomed.

use std::sync::Arc;

use eframe::egui::emath::GuiRounding;
use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Galley, Key, Mesh, Painter, Pos2, Rect, Response,
    Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::{Datelike, NaiveDate, Timelike};
use vs_core::{Candle, Currency, Decimal, Interval, Symbol, Time};

use super::step;
use crate::format;
use crate::theme;
use crate::ui::motion::{self, Bob, Spring};
use crate::ui::text;
use crate::ui::widgets::{Trend, arrows, focus_ring, paint_change};
use crate::ui::{glass, within};

/// Over how many candles the averages go.
pub const AVERAGES: [usize; 4] = [5, 20, 60, 120];

/// A price that matters to the user, drawn as a line.
pub struct Line {
    pub price: Decimal,
    pub name: String,
    pub color: Color32,
}

/// Something that happened on a day.
pub struct Mark {
    pub date: NaiveDate,
    pub text: String,
    pub is_critical: bool,
}

/// What the chart is about.
pub struct Subject<'a> {
    pub symbol: &'a Symbol,
    pub currency: Currency,
    pub candles: &'a [Candle],
    pub lines: &'a [Line],
    pub marks: &'a [Mark],
}

/// What a series was made from. Another one has to be made when it changes.
#[derive(Clone, PartialEq)]
struct Content {
    symbol: Symbol,
    interval: Interval,
    count: usize,
    first: Option<Time>,
    last: Option<Candle>,
}

struct Bar {
    at: Time,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
}

/// The numbers of the candles for drawing.
struct Series {
    key: Content,
    bars: Vec<Bar>,
    averages: [Vec<Option<f64>>; 4],
}

impl Series {
    fn new(key: Content, candles: &[Candle]) -> Self {
        let bars: Vec<Bar> = candles
            .iter()
            .map(|c| Bar {
                at: c.at,
                open: format::float(c.open),
                high: format::float(c.high),
                low: format::float(c.low),
                close: format::float(c.close),
                volume: format::float(c.volume),
            })
            .collect();
        let averages = AVERAGES.map(|length| {
            let mut sum = 0.0;
            let mut average = Vec::with_capacity(bars.len());
            for (i, bar) in bars.iter().enumerate() {
                sum += bar.close;
                if i >= length {
                    sum -= bars[i - length].close;
                }
                average.push((i + 1 >= length).then(|| sum / length as f64));
            }
            average
        });
        Self {
            key,
            bars,
            averages,
        }
    }
}

/// Which prices are at the lower and the upper edge, on its way to what fits.
#[derive(Clone, Copy)]
struct Scale {
    ends: [f64; 2],
    speed: [f64; 2],
}

impl Scale {
    /// The range is the unit, as prices can be of any size.
    fn follow(&mut self, ui: &Ui, wanted: [f64; 2]) {
        let range = (wanted[1] - wanted[0]).max(f64::MIN_POSITIVE);
        let step = Spring::SNAPPY.step(ui.ctx());
        let is_still = motion::is_still(ui.ctx());
        let ends = self.ends.iter_mut().zip(&mut self.speed);
        for ((end, speed), wanted) in ends.zip(wanted) {
            let place = ((*end - wanted) / range) as f32;
            let mut bob = Bob::moving(place, (*speed / range) as f32);
            bob.follow(step);
            if is_still || !place.is_finite() || bob.is_at_rest(0.0008) {
                bob = Bob::default();
            } else {
                ui.ctx().request_repaint();
            }
            *end = wanted + f64::from(bob.place) * range;
            *speed = f64::from(bob.speed()) * range;
        }
    }
}

/// What the user has made of the chart. Lengths are numbers of candles.
pub struct Chart {
    pub interval: Interval,
    pub averages: [bool; 4],
    /// How many candles are visible.
    span: f32,
    /// What is at the right edge.
    right: f32,
    series: Option<Series>,
    scale: Option<Scale>,
    /// Where the pointer has taken the chart.
    grabbed: Option<(f32, f32)>,
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            interval: Interval::Day,
            averages: [true, true, true, false],
            span: 0.0,
            right: 0.0,
            series: None,
            scale: None,
            grabbed: None,
        }
    }
}

const AXIS: f32 = 66.0;
const DATES: f32 = 24.0;
const LEGEND: f32 = 24.0;
/// Share of the height for the volume.
const VOLUME: f32 = 0.17;
/// Shares of a candle move in steps this small.
const FINE: f32 = 16.0;

impl Chart {
    /// Starts over with the latest candles.
    fn reset(&mut self, count: usize) {
        let count = count as f32;
        self.span = count.clamp(30.0, 110.0);
        self.right = count + self.span * 0.03;
    }

    fn limits(&self, count: usize) -> (f32, f32) {
        let count = count as f32;
        (self.span.min(count) * 0.25, count + self.span * 0.35)
    }

    pub fn show(&mut self, ui: &mut Ui, rect: Rect, subject: &Subject) {
        let key = Content {
            symbol: subject.symbol.clone(),
            interval: self.interval,
            count: subject.candles.len(),
            first: subject.candles.first().map(|c| c.at),
            last: subject.candles.last().cloned(),
        };
        let known = self.series.as_ref().map(|s| &s.key);
        if known != Some(&key) {
            let is_other = known.is_none_or(|k| {
                k.symbol != key.symbol || k.interval != key.interval || k.count == 0
            });
            // New candles move the view along if it shows the latest ones.
            let more = known.map_or(0, |k| key.count as i64 - k.count as i64);
            if is_other {
                self.reset(key.count);
                self.scale = None;
            } else if more != 0 {
                self.right = (self.right + more as f32).max(1.0);
            }
            self.series = Some(Series::new(key, subject.candles));
        }
        let plot = Rect::from_min_max(
            pos2(rect.left(), rect.top() + LEGEND),
            pos2(rect.right() - AXIS, rect.bottom() - DATES),
        );
        let id = ui.id().with("chart");
        let response = ui.interact(plot, id, Sense::click_and_drag());
        response.widget_info(|| {
            let text = format!("{} 차트", subject.symbol);
            WidgetInfo::labeled(WidgetType::Other, true, text)
        });
        let count = subject.candles.len();
        if count > 0 {
            self.control(ui, &response, plot, count);
        }
        let Some(series) = &self.series else {
            return;
        };
        if series.bars.is_empty() {
            return;
        }
        let is_held = self.grabbed.is_some();
        let glide = |name: &str, target: f32| {
            let id = id.with((name, subject.symbol, self.interval));
            motion::glide(ui.ctx(), id, target * FINE, is_held, Spring::SNAPPY) / FINE
        };
        let view = View {
            plot,
            span: glide("span", self.span).max(1.0),
            right: glide("right", self.right),
        };
        let seen = view.seen(series.bars.len());
        let wanted = fitting(&series.bars[seen.clone()]);
        let scale = self.scale.get_or_insert(Scale {
            ends: wanted,
            speed: [0.0; 2],
        });
        scale.follow(ui, wanted);
        let drawing = Drawing {
            ui,
            view,
            series,
            seen,
            ends: scale.ends,
            subject,
            interval: self.interval,
        };
        drawing.grid(drawing.pointer_price(&response, is_held));
        let pointed = drawing.pointed(&response).filter(|_| !is_held);
        drawing.dates(pointed.map(|index| drawing.date_label(index).0));
        drawing.candles();
        drawing.averages(self.averages);
        let price = subject.candles.last().map(|c| c.close);
        drawing.lines(price);
        let pointed = drawing.pointer(&response, is_held);
        drawing.marks(&response, pointed);
        drawing.legend(rect, pointed);
        focus_ring(ui, &response, plot, 6.0);
    }

    /// The wheel zooms around the pointer, dragging moves.
    fn control(&mut self, ui: &Ui, response: &Response, plot: Rect, count: usize) {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let width = |chart: &Self| plot.width() / chart.span.max(1.0);
        if response.drag_started()
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            self.grabbed = Some((at.x, self.right));
        }
        let (least, most) = self.limits(count);
        if let (Some((start, right)), Some(at)) = (self.grabbed, pointer) {
            let wanted = right - (at.x - start) / width(self);
            // It can be pulled a little too far, and comes back.
            let beyond = (wanted - most).max(0.0) + (wanted - least).min(0.0);
            self.right = wanted - beyond * 0.72;
        }
        if !response.dragged() && self.grabbed.take().is_some() {
            self.right = self.right.clamp(least, most);
            ui.ctx().request_repaint();
        }
        let wheel = wheel(ui, response);
        let keys = arrows(ui, response.id, [true, true]);
        let zoomed = |key| response.has_focus() && ui.input(|i| i.key_pressed(key));
        let mut notches = wheel.y + 2.0 * keys.y;
        notches += 2.0 * f32::from(u8::from(zoomed(Key::Plus) || zoomed(Key::Equals)));
        notches -= 2.0 * f32::from(u8::from(zoomed(Key::Minus)));
        if notches != 0.0 {
            let around = pointer
                .filter(|_| wheel.y != 0.0)
                .map_or(0.0, |at| plot.right() - at.x);
            let index = self.right - around / width(self);
            let longest = (count as f32 * 1.15).max(30.0);
            self.span = (self.span * (-0.13 * notches).exp()).clamp(12.0, longest);
            self.right = index + around / width(self);
        }
        let way = wheel.x * 4.0 + keys.x * self.span * 0.1;
        if notches != 0.0 || way != 0.0 {
            let (least, most) = self.limits(count);
            self.right = (self.right + way).clamp(least, most);
        }
        if response.double_clicked() {
            self.reset(count);
        }
    }
}

/// Movement of the wheel in notches that belongs to the chart. A page that scrolls below a
/// resting pointer goes on scrolling when the chart arrives there.
fn wheel(ui: &Ui, response: &Response) -> eframe::egui::Vec2 {
    const PAUSE: f64 = 0.3;
    #[derive(Clone, Copy)]
    struct Turn {
        at: Pos2,
        time: f64,
        is_ours: bool,
    }
    let id = response.id.with("wheel");
    let (delta, now, pointer) =
        ui.input(|i| (i.smooth_scroll_delta, i.time, i.pointer.hover_pos()));
    let (Some(at), true) = (pointer, delta != eframe::egui::Vec2::ZERO) else {
        return eframe::egui::Vec2::ZERO;
    };
    let last: Option<Turn> = ui.data(|d| d.get_temp(id));
    let goes_on = last.filter(|turn| now - turn.time < PAUSE && turn.at.distance(at) < 4.0);
    let is_ours = goes_on.map_or_else(|| response.hovered(), |turn| turn.is_ours);
    let at = goes_on.map_or(at, |turn| turn.at);
    let turn = Turn {
        at,
        time: now,
        is_ours,
    };
    ui.data_mut(|d| d.insert_temp(id, turn));
    if !is_ours {
        return eframe::egui::Vec2::ZERO;
    }
    ui.input_mut(|i| i.smooth_scroll_delta = eframe::egui::Vec2::ZERO);
    delta / 40.0
}

/// The lowest and the highest price with a little room.
fn fitting(bars: &[Bar]) -> [f64; 2] {
    let (low, high) = bars.iter().fold((f64::MAX, f64::MIN), |(low, high), b| {
        (low.min(b.low), high.max(b.high))
    });
    if low > high {
        return [0.0, 1.0];
    }
    let range = (high - low).max(high.abs() * 0.002).max(1e-9);
    [low - 0.05 * range, high + 0.07 * range]
}

#[derive(Clone, Copy)]
struct View {
    plot: Rect,
    span: f32,
    right: f32,
}

impl View {
    fn width(&self) -> f32 {
        self.plot.width() / self.span
    }

    /// The middle of a candle.
    fn x(&self, index: usize) -> f32 {
        self.plot.right() - (self.right - index as f32 - 0.5) * self.width()
    }

    fn index(&self, x: f32) -> f32 {
        self.right - (self.plot.right() - x) / self.width()
    }

    fn seen(&self, count: usize) -> std::ops::Range<usize> {
        let start = (self.right - self.span).floor().max(0.0) as usize;
        let end = (self.right.ceil().max(1.0) as usize).min(count);
        let start = start.min(end.saturating_sub(1));
        start..end.max(start + 1).min(count)
    }
}

struct Drawing<'a> {
    ui: &'a Ui,
    view: View,
    series: &'a Series,
    seen: std::ops::Range<usize>,
    ends: [f64; 2],
    subject: &'a Subject<'a>,
    interval: Interval,
}

impl Drawing<'_> {
    /// Where prices are, above the volume.
    fn prices(&self) -> Rect {
        let plot = self.view.plot;
        plot.with_max_y(plot.bottom() - plot.height() * VOLUME)
    }

    fn y(&self, price: f64) -> f32 {
        let area = self.prices();
        let [low, high] = self.ends;
        area.bottom() - ((price - low) / (high - low).max(1e-12)) as f32 * area.height()
    }

    fn price(&self, y: f32) -> f64 {
        let area = self.prices();
        let [low, high] = self.ends;
        low + f64::from((area.bottom() - y) / area.height()) * (high - low)
    }

    fn label(&self, price: f64) -> String {
        let price = Decimal::from_f64_retain(price).unwrap_or_default();
        format::price(self.subject.currency, price)
    }

    fn painter(&self) -> Painter {
        let clip = self.ui.painter().clip_rect();
        self.ui
            .painter()
            .with_clip_rect(clip.intersect(self.view.plot))
    }

    /// Where the pointer names a price on the scale.
    fn pointer_price(&self, response: &Response, is_held: bool) -> Option<f32> {
        let at = response.hover_pos().filter(|_| !is_held)?;
        self.prices().contains(at).then_some(at.y)
    }

    /// The candle at the pointer.
    fn pointed(&self, response: &Response) -> Option<usize> {
        let at = response.hover_pos()?;
        let end = self.seen.end.min(self.series.bars.len());
        let index = self.view.index(at.x).floor().max(0.0) as usize;
        let is_inside = self.view.plot.contains(at) && self.seen.start < end;
        is_inside.then(|| index.clamp(self.seen.start, end - 1))
    }

    /// Its day or minute below the chart.
    fn date_label(&self, index: usize) -> (Rect, Arc<Galley>) {
        let plot = self.view.plot;
        let time = self.series.bars[index].at;
        let text = match self.interval {
            Interval::Day => format::short_day(time.date_naive()),
            Interval::Minute => format!("{}.{} {}", time.month(), time.day(), format::clock(time)),
        };
        let galley = text::number(self.ui, &text, theme::semibold(12.0));
        let size = vec2(galley.size().x + 14.0, 20.0);
        let room = plot.x_range().shrink(size.x / 2.0);
        let middle = within(self.view.x(index), room.min, room.max);
        let at = pos2(middle, plot.bottom() + DATES / 2.0 + 2.0);
        (Rect::from_center_size(at, size), galley)
    }

    fn grid(&self, pointer: Option<f32>) {
        let (painter, plot) = (self.ui.painter(), self.view.plot);
        let area = self.prices();
        // The labels of the pointer and of the price of now cover what is close to them.
        let now = self.series.bars.last().map(|bar| self.y(bar.close));
        let is_covered = |y: f32| {
            [pointer, now]
                .into_iter()
                .flatten()
                .any(|other| (other - y).abs() < 17.0)
        };
        let wanted = f64::from(area.height() / 58.0).clamp(2.0, 7.0);
        let step = step(self.ends[1] - self.ends[0], wanted);
        let mut price = (self.ends[0] / step).ceil() * step;
        let line = Stroke::new(1.0, theme::LINE);
        for _ in 0..12 {
            if price > self.ends[1] {
                break;
            }
            let y = self.y(price);
            let y_line = painter.round_to_pixel_center(y);
            painter.hline(plot.x_range(), y_line, line);
            let at = pos2(plot.right() + AXIS - 2.0, y);
            let text = self.label(price);
            let font = theme::regular(12.0);
            if y > plot.top() + 6.0 && !is_covered(y) {
                text::paint_number(self.ui, at, Align2::RIGHT_CENTER, &text, font, theme::QUIET);
            }
            price += step;
        }
    }

    /// Names the days or the hours where a new month, day or hour starts. The label of the
    /// pointer would cover a part of those next to it.
    fn dates(&self, pointer: Option<Rect>) {
        let (painter, plot) = (self.ui.painter(), self.view.plot);
        let bars = &self.series.bars;
        let mut last = f32::NEG_INFINITY;
        let y = plot.bottom() + DATES / 2.0 + 2.0;
        for i in self.seen.clone() {
            let at = bars[i].at;
            let before = i.checked_sub(1).map(|i| bars[i].at);
            let Some(text) = self.date_mark(before, at) else {
                continue;
            };
            let x = self.view.x(i);
            let galley = text::number(self.ui, &text, theme::regular(12.0));
            let half = galley.size().x / 2.0;
            if x - half < last + 14.0 || x - half < plot.left() || x + half > plot.right() + 8.0 {
                continue;
            }
            last = x + half;
            let line = Stroke::new(1.0, theme::LINE.gamma_multiply(0.7));
            let x_line = painter.round_to_pixel_center(x);
            painter.vline(x_line, plot.y_range(), line);
            let is_covered =
                |label: Rect| (label.center().x - x).abs() < label.width() / 2.0 + half;
            if !pointer.is_some_and(is_covered) {
                let at = pos2(x, y);
                text::put(painter, at, Align2::CENTER_CENTER, galley, theme::QUIET);
            }
        }
    }

    fn date_mark(&self, before: Option<Time>, at: Time) -> Option<String> {
        match self.interval {
            Interval::Day => {
                let before = before?;
                if before.month() == at.month() && before.year() == at.year() {
                    return None;
                }
                Some(if before.year() == at.year() {
                    format!("{}월", at.month())
                } else {
                    format!("{}년", at.year())
                })
            }
            Interval::Minute => {
                let before = before?;
                if before.date_naive() != at.date_naive() {
                    return Some(format!("{}월 {}일", at.month(), at.day()));
                }
                let every = match self.view.span {
                    s if s < 45.0 => 5,
                    s if s < 100.0 => 10,
                    s if s < 260.0 => 30,
                    _ => 60,
                };
                let slot = |t: Time| (t.hour() * 60 + t.minute()) / every;
                (slot(before) != slot(at)).then(|| {
                    let minute = slot(at) * every;
                    format!("{:02}:{:02}", minute / 60, minute % 60)
                })
            }
        }
    }

    fn candles(&self) {
        let (plot, width) = (self.view.plot, self.view.width());
        let painter = self.painter();
        let bars = &self.series.bars[self.seen.clone()];
        let loudest = bars.iter().fold(0.0, |most: f64, b| most.max(b.volume));
        let pixel = 1.0 / self.ui.pixels_per_point();
        let body = (width * 0.7).clamp(pixel, 26.0);
        let wick = pixel.max((width * 0.1).min(1.5));
        let mut mesh = Mesh::default();
        mesh.reserve_triangles(bars.len() * 6);
        mesh.reserve_vertices(bars.len() * 12);
        let scale = self.ui.pixels_per_point();
        let round = |v: f32| v.round_to_pixels(scale);
        let room = plot.height() * VOLUME - 8.0;
        for (i, bar) in self.seen.clone().zip(bars) {
            let x = self.view.x(i);
            let is_up = bar.close >= bar.open;
            let color = if is_up {
                theme::UP_MARK
            } else {
                theme::DOWN_MARK
            };
            let left = round(x - body / 2.0);
            let right = round(x + body / 2.0).max(left + pixel);
            if loudest > 0.0 {
                let height = ((bar.volume / loudest) as f32 * room).max(pixel);
                let place = Rect::from_x_y_ranges(
                    left..=right,
                    round(plot.bottom() - height)..=plot.bottom(),
                );
                // The candle above it says which way the price went.
                mesh.add_colored_rect(place, theme::DATA.gamma_multiply(0.3));
            }
            let middle = (left + right) / 2.0;
            let thin = Rect::from_x_y_ranges(
                round(middle - wick / 2.0)..=round(middle - wick / 2.0) + wick,
                self.y(bar.high)..=self.y(bar.low).max(self.y(bar.high) + pixel),
            );
            mesh.add_colored_rect(thin, color);
            let (top, bottom) = (
                self.y(bar.open.max(bar.close)),
                self.y(bar.open.min(bar.close)),
            );
            let top = round(top);
            let place = Rect::from_x_y_ranges(left..=right, top..=round(bottom).max(top + pixel));
            mesh.add_colored_rect(place, color);
        }
        painter.add(Shape::mesh(mesh));
    }

    fn averages(&self, shown: [bool; 4]) {
        let painter = self.painter();
        // One more on each side, so the lines go on to the edges.
        let start = self.seen.start.saturating_sub(1);
        let end = (self.seen.end + 1).min(self.series.bars.len());
        for (i, average) in self.series.averages.iter().enumerate() {
            if !shown[i] {
                continue;
            }
            let points: Vec<Pos2> = (start..end)
                .filter_map(|i| Some(pos2(self.view.x(i), self.y(average[i]?))))
                .collect();
            if points.len() > 1 {
                let (color, width) = theme::AVERAGES[i];
                painter.add(Shape::line(points, Stroke::new(width, color)));
            }
        }
    }

    /// The price of now, and what else matters to the user.
    fn lines(&self, price: Option<Decimal>) {
        let plot = self.view.plot;
        let painter = self.painter();
        let heights = self.prices().y_range();
        let lines = self.subject.lines.iter();
        let lines = lines.map(|line| (line, self.y(format::float(line.price))));
        let lines: Vec<_> = lines.filter(|(_, y)| heights.contains(*y)).collect();
        let now = price.zip(self.series.bars.last());
        let now = now.map(|(price, bar)| (price, self.y(bar.close)));
        let now = now.filter(|(_, y)| heights.contains(*y));
        // All of them first, so none goes through the name of another one.
        for (line, y) in &lines {
            let color = line.color.gamma_multiply(0.75);
            dashed(&painter, plot.x_range().into(), *y, color);
        }
        if let Some((_, y)) = now {
            let color = theme::TEXT.gamma_multiply(0.55);
            dashed(&painter, plot.x_range().into(), y, color);
        }
        // Names that would cover each other stand side by side.
        let mut taken: Vec<Rect> = Vec::new();
        for (line, y) in lines {
            let text = format!(
                "{} {}",
                line.name,
                format::price(self.subject.currency, line.price)
            );
            let galley = text::number(self.ui, &text, theme::semibold(12.0));
            let size = galley.size() + vec2(12.0, 3.0);
            let close = taken.iter().filter(|o| (o.center().y - y).abs() < size.y);
            let left = close.map(|o| o.right()).fold(plot.left(), f32::max);
            let place = Align2::LEFT_CENTER.anchor_size(pos2(left + 4.0, y), size);
            if place.right() > plot.right() {
                continue;
            }
            taken.push(place);
            painter.rect_filled(place, CornerRadius::from(6.0), theme::TRAY);
            text::put(
                &painter,
                place.center(),
                Align2::CENTER_CENTER,
                galley,
                line.color,
            );
        }
        if let Some((price, y)) = now {
            let text = format::price(self.subject.currency, price);
            self.axis_label(y, &text, theme::CHIP, theme::TEXT);
        }
    }

    /// A price on the scale.
    fn axis_label(&self, y: f32, text: &str, fill: Color32, color: Color32) {
        let plot = self.view.plot;
        let width = AXIS + 2.0;
        let galley = text::fitted_number(self.ui, text, theme::semibold, 12.0, 9.0, width - 6.0);
        let place =
            Rect::from_center_size(pos2(plot.right() + width / 2.0 + 2.0, y), vec2(width, 20.0));
        let painter = self.ui.painter();
        painter.rect_filled(place, CornerRadius::from(7.0), fill);
        let at = pos2(place.right() - 4.0, y);
        text::put(painter, at, Align2::RIGHT_CENTER, galley, color);
    }

    /// A ruler of glass over the candle at the pointer. Returns its index.
    fn pointer(&self, response: &Response, is_held: bool) -> Option<usize> {
        let ui = self.ui;
        let plot = self.view.plot;
        let id = response.id;
        let index = self.pointed(response);
        let strength = motion::on(
            ui.ctx(),
            id.with("ruler"),
            index.is_some() && !is_held,
            Spring::QUICK,
        );
        // Where it was last, while it fades.
        let last: Option<f32> = ui.data(|d| d.get_temp(id.with("last")));
        let x = index.map(|index| self.view.x(index)).or(last)?;
        ui.data_mut(|d| d.insert_temp(id.with("last"), x));
        if strength > 0.01 {
            // It slides from candle to candle, like a ruler on a table.
            let shown = motion::follow(ui.ctx(), id.with("slide"), x, Spring::QUICK);
            let width = (self.view.width() + 12.0).clamp(20.0, 44.0);
            let ruler = Rect::from_center_size(
                pos2(shown, plot.center().y),
                vec2(width, plot.height() + 6.0),
            );
            glass::ruler(ui.painter(), ruler, width.min(20.0) / 2.0, strength);
        }
        let index = index?;
        if is_held {
            return Some(index);
        }
        if let Some(y) = self.pointer_price(response, is_held) {
            let line = theme::MUTED.gamma_multiply(0.7);
            dashed(&self.painter(), plot.x_range().into(), y, line);
            let text = self.label(self.price(y));
            self.axis_label(y, &text, theme::KNOB, theme::ON_ACCENT);
        }
        let (place, galley) = self.date_label(index);
        let painter = ui.painter();
        painter.rect_filled(place, CornerRadius::from(7.0), theme::KNOB);
        text::put(
            painter,
            place.center(),
            Align2::CENTER_CENTER,
            galley,
            theme::ON_ACCENT,
        );
        response.clone().on_hover_cursor(CursorIcon::Crosshair);
        Some(index)
    }

    /// Filings on their days, above the dates.
    fn marks(&self, response: &Response, pointed: Option<usize>) {
        if self.interval != Interval::Day || self.subject.marks.is_empty() {
            return;
        }
        let bars = &self.series.bars;
        let painter = self.painter();
        let y = self.prices().bottom() - 2.0;
        let mut texts: Vec<&str> = Vec::new();
        for mark in self.subject.marks {
            let after = bars.partition_point(|b| b.at.date_naive() <= mark.date);
            let Some(index) = after.checked_sub(1) else {
                continue;
            };
            if !self.seen.contains(&index) {
                continue;
            }
            let at = pos2(self.view.x(index), y);
            let (size, color) = if mark.is_critical {
                (4.0, theme::KNOB)
            } else {
                (2.4, theme::FAINT)
            };
            painter.circle_filled(at, size + 1.5, theme::TRAY);
            painter.circle_filled(at, size, color);
            if pointed == Some(index) {
                texts.push(&mark.text);
            }
        }
        if texts.is_empty() {
            return;
        }
        texts.truncate(4);
        let text = texts.join("\n");
        response
            .clone()
            .on_hover_text_at_pointer(format!("공시·공지\n{text}"));
    }

    /// The numbers of a candle above the chart.
    fn legend(&self, rect: Rect, pointed: Option<usize>) {
        let bars = &self.series.bars;
        let Some(index) = pointed.or(bars.len().checked_sub(1)) else {
            return;
        };
        let (ui, bar) = (self.ui, &bars[index]);
        let y = rect.top() + 9.0;
        let mut x = rect.left();
        let when = match self.interval {
            Interval::Day => format::short_day(bar.at.date_naive()),
            Interval::Minute => format::clock(bar.at),
        };
        let quiet = theme::QUIET;
        let small = || theme::regular(12.5);
        let end = text::paint_number(ui, pos2(x, y), Align2::LEFT_CENTER, &when, small(), quiet);
        x = end.right() + 12.0;
        for (name, value) in [
            ("시", bar.open),
            ("고", bar.high),
            ("저", bar.low),
            ("종", bar.close),
        ] {
            let end = text::paint(ui, pos2(x, y), Align2::LEFT_CENTER, name, small(), quiet);
            let at = pos2(end.right() + 4.0, y);
            let text = self.label(value);
            let font = theme::semibold(12.5);
            let end = text::paint_number(ui, at, Align2::LEFT_CENTER, &text, font, theme::TEXT);
            x = end.right() + 10.0;
        }
        if let Some(before) = index.checked_sub(1).map(|i| bars[i].close)
            && before > 0.0
        {
            let rate = Decimal::from_f64_retain(bar.close / before - 1.0).unwrap_or_default();
            let text = format::signed_percent(rate);
            let trend = Trend::of(rate.round_dp(4));
            let at = pos2(x, y);
            let end = paint_change(ui, at, Align2::LEFT_CENTER, &text, trend, 12.5);
            x = end.right() + 12.0;
        }
        let volume = Decimal::from_f64_retain(bar.volume).unwrap_or_default();
        let text = format!("거래량 {}", format::count(volume));
        if x + 90.0 < rect.right() {
            text::paint_number(ui, pos2(x, y), Align2::LEFT_CENTER, &text, small(), quiet);
        }
    }
}

fn dashed(painter: &Painter, x: std::ops::RangeInclusive<f32>, y: f32, color: Color32) {
    let y = painter.round_to_pixel_center(y);
    let ends = [pos2(*x.start(), y), pos2(*x.end(), y)];
    painter.extend(Shape::dashed_line(&ends, Stroke::new(1.0, color), 4.0, 4.0));
}

/// Used by tests and by the page to know where the chart is.
#[cfg(test)]
mod tests {
    use vs_core::sample;

    use super::*;

    #[test]
    fn averages_start_when_there_are_enough_candles() {
        let symbol = Symbol::new("005930");
        let candles = sample::candles(&symbol, Interval::Day);
        let key = Content {
            symbol,
            interval: Interval::Day,
            count: candles.len(),
            first: None,
            last: None,
        };
        let series = Series::new(key, &candles);
        assert_eq!(series.averages[0][3], None);
        let expected = series.bars[..5].iter().map(|b| b.close).sum::<f64>() / 5.0;
        assert!((series.averages[0][4].unwrap() - expected).abs() < 1e-6);
        let expected = series.bars[80..200].iter().map(|b| b.close).sum::<f64>() / 120.0;
        assert!((series.averages[3][199].unwrap() - expected).abs() < 1e-3);
    }

    #[test]
    fn the_view_never_leaves_the_candles() {
        let plot = Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 200.0));
        for (span, right) in [(10.0, 0.0), (100.0, 3.0), (30.0, 900.0), (1.0, 1.0)] {
            let view = View { plot, span, right };
            for count in [1, 2, 50] {
                let seen = view.seen(count);
                assert!(seen.start < seen.end && seen.end <= count, "{seen:?}");
            }
        }
    }
}
