//! The chart of a stock: candles, averages and volume, which can be moved and zoomed.

use std::sync::Arc;

use eframe::egui::emath::GuiRounding;
use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Galley, Id, Key, Mesh, Painter, Pos2, Rect,
    Response, Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::{Datelike, Duration, NaiveDate, Timelike};
use vs_core::{
    Candle, Country, Currency, Decimal, Interval, Language, Symbol, Time, language, tr,
    trading_date, trf,
};

use super::{Scale, curve, dashed, places, step};
use crate::format;
use crate::theme;
use crate::ui::motion::{self, Spring};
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

/// How much of the past can be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    /// Minutes of the newest trading day, which has two dates in Korea if it is an American one.
    Day,
    Month,
    Quarter,
    Half,
    Year,
    /// As many [`years`] as there are.
    Years,
}

/// `1.2 09:30`, `Jan 2 09:30`.
fn minute(at: Time) -> String {
    let day = match language() {
        Language::Korean => format!("{}.{}", at.month(), at.day()),
        Language::English => format::month_day(at.date_naive()),
    };
    format!("{day} {}", format::clock(at))
}

/// How many whole years these days go back, five at most. A few days may be missing.
pub fn years(days: &[Candle]) -> i64 {
    let ends = days.first().zip(days.last());
    let time = ends.map_or(0, |(first, last)| (last.at - first.at).num_days());
    ((time + 10) / 365).min(5)
}

impl Range {
    pub fn interval(self) -> Interval {
        match self {
            Self::Day => Interval::Minute,
            _ => Interval::Day,
        }
    }

    /// How many candles it has.
    fn count(self, candles: &[Candle], country: Country) -> usize {
        match self {
            Self::Day => {
                let day = |c: &Candle| trading_date(country, c.at);
                let last = candles.last().map(day);
                candles
                    .iter()
                    .rev()
                    .take_while(|c| Some(day(c)) == last)
                    .count()
            }
            Self::Month => 21,
            Self::Quarter => 63,
            Self::Half => 126,
            Self::Year => 252,
            Self::Years => {
                let time = Duration::days(365 * years(candles).max(1));
                let start = candles.last().map(|c| c.at - time);
                candles.iter().filter(|c| Some(c.at) >= start).count()
            }
        }
    }
}

/// What the chart is about.
pub struct Subject<'a> {
    pub symbol: &'a Symbol,
    pub currency: Currency,
    pub candles: &'a [Candle],
    pub lines: &'a [Line],
    pub marks: &'a [Mark],
    /// Whether the volume stands below the candles.
    pub has_volume: bool,
    /// What something else takes at the end of the line of dates.
    pub taken: f32,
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

/// What the user has made of the chart. Lengths are numbers of candles.
pub struct Chart {
    /// What was chosen last, and whether the chart has been moved or zoomed since then.
    range: Range,
    is_moved: bool,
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
            range: Range::Half,
            is_moved: false,
            averages: [false, true, true, false],
            span: 0.0,
            right: 0.0,
            series: None,
            scale: None,
            grabbed: None,
        }
    }
}

const AXIS: f32 = 60.0;
pub const DATES: f32 = 28.0;
/// Above the candles, for the numbers of the one at the pointer.
pub const LEGEND: f32 = 20.0;
/// Share of the height for the volume.
const VOLUME: f32 = 0.17;
const SMALL: f32 = 13.0;
/// Shares of a candle move in steps this small.
const FINE: f32 = 16.0;
/// What the name of the highest or the lowest price needs beyond it.
const NAMED: f32 = 20.0;
/// What the dots of the filings need at the lower edge.
const MARKS: f32 = 8.0;
/// Nobody can tell one from the next one below that width. A line says more.
const THINNEST: f32 = 2.0;

impl Chart {
    pub fn interval(&self) -> Interval {
        self.range.interval()
    }

    /// What can be seen, if it is exactly one of them.
    pub fn range(&self) -> Option<Range> {
        (!self.is_moved).then_some(self.range)
    }

    pub fn choose(&mut self, range: Range) {
        self.range = range;
        self.is_moved = false;
        if let Some(series) = &self.series
            && series.key.interval == range.interval()
        {
            // The others are not there yet.
            self.span = 0.0;
        }
    }

    /// Starts over with the latest candles.
    fn reset(&mut self, subject: &Subject) {
        let country = subject.symbol.country();
        let chosen = self.range.count(subject.candles, country) as f32;
        let count = subject.candles.len() as f32;
        self.span = chosen.min(count).max(12.0);
        self.right = count + self.span * 0.008;
        self.is_moved = false;
    }

    fn limits(&self, count: usize) -> (f32, f32) {
        let count = count as f32;
        (self.span.min(count) * 0.25, count + self.span * 0.35)
    }

    pub fn show(&mut self, ui: &mut Ui, rect: Rect, subject: &Subject) {
        let key = Content {
            symbol: subject.symbol.clone(),
            interval: self.interval(),
            count: subject.candles.len(),
            first: subject.candles.first().map(|c| c.at),
            last: subject.candles.last().cloned(),
        };
        let known = self.series.as_ref().map(|s| &s.key);
        if known != Some(&key) {
            let is_other = known.is_none_or(|k| {
                k.symbol != key.symbol || k.interval != key.interval || k.count == 0
            });
            // New candles move the view along, and what was chosen gets all of its own.
            let more = known.map_or(0, |k| key.count as i64 - k.count as i64);
            if is_other {
                self.reset(subject);
                self.scale = None;
            } else if more != 0 && !self.is_moved {
                self.reset(subject);
            } else if more != 0 {
                self.right = (self.right + more as f32).max(1.0);
            }
            self.series = Some(Series::new(key, subject.candles));
        }
        if self.span == 0.0 {
            self.reset(subject);
        }
        let plot = Rect::from_min_max(
            pos2(rect.left(), rect.top() + LEGEND),
            pos2(rect.right() - AXIS, rect.bottom() - DATES),
        );
        let id = ui.id().with("chart");
        let response = ui.interact(plot, id, Sense::click_and_drag());
        response.widget_info(|| {
            let text = trf!("{} 차트", subject.symbol);
            WidgetInfo::labeled(WidgetType::Other, true, text)
        });
        let count = subject.candles.len();
        if count > 0 {
            self.control(ui, &response, plot, subject);
        }
        let Some(series) = &self.series else {
            return;
        };
        if series.bars.is_empty() {
            return;
        }
        let is_held = self.grabbed.is_some();
        let glide = |name: &str, target: f32| {
            let id = id.with((name, subject.symbol, self.interval()));
            motion::glide(ui.ctx(), id, target * FINE, is_held, Spring::SNAPPY) / FINE
        };
        let view = View {
            plot,
            span: glide("span", self.span).max(1.0),
            right: glide("right", self.right),
        };
        let seen = view.seen(series.bars.len());
        let below = if subject.marks.is_empty() { 0.0 } else { MARKS };
        let height = plot.height()
            * if subject.has_volume {
                1.0 - VOLUME
            } else {
                1.0
            };
        let wanted = fitting(&series.bars[seen.clone()], [NAMED + below, NAMED], height);
        let scale = self.scale.get_or_insert(Scale::at(wanted));
        scale.follow(ui, wanted);
        let is_far = view.width() < THINNEST;
        let drawing = Drawing {
            ui,
            view,
            series,
            seen,
            ends: scale.ends,
            far: motion::on(ui.ctx(), id.with("far"), is_far, Spring::QUICK),
            subject,
            interval: self.range.interval(),
        };
        drawing.grid(drawing.pointer_price(&response, is_held));
        let pointed = drawing.pointed(&response).filter(|_| !is_held);
        drawing.dates(pointed.map(|index| drawing.date_label(index).0));
        drawing.volumes();
        drawing.candles();
        drawing.averages(self.averages);
        drawing.closes();
        let price = subject.candles.last().map(|c| c.close);
        let names = drawing.lines(price);
        drawing.extremes(&names, id);
        let pointed = drawing.pointer(&response, is_held);
        drawing.marks(&response, pointed);
        drawing.legend(rect, pointed);
        focus_ring(ui, &response, plot.expand(2.0), 8.0);
    }

    /// The wheel zooms around the pointer, dragging moves.
    fn control(&mut self, ui: &Ui, response: &Response, plot: Rect, subject: &Subject) {
        let count = subject.candles.len();
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let width = |chart: &Self| plot.width() / chart.span.max(1.0);
        if response.drag_started()
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            self.grabbed = Some((at.x, self.right));
            self.is_moved = true;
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
            self.is_moved = true;
        }
        if response.double_clicked() {
            self.reset(subject);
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

/// Where the lowest and the highest of these prices are. Of equal ones the newest counts.
fn extremes(bars: &[Bar]) -> Option<[usize; 2]> {
    let all = || bars.iter().enumerate();
    let low = all().min_by(|(i, a), (j, b)| a.low.total_cmp(&b.low).then(j.cmp(i)))?;
    let high = all().max_by(|(i, a), (j, b)| a.high.total_cmp(&b.high).then(i.cmp(j)))?;
    Some([low.0, high.0])
}

/// The lowest and the highest price with room for their names, `below` and `above` of `height`.
fn fitting(bars: &[Bar], [below, above]: [f32; 2], height: f32) -> [f64; 2] {
    let Some([low, high]) = extremes(bars) else {
        return [0.0, 1.0];
    };
    let (low, high) = (bars[low].low, bars[high].high);
    let range = (high - low).max(high.abs() * 0.002).max(1e-9);
    // A chart that is not high leaves most of itself to the prices.
    let share = |room: f32| f64::from((room / height.max(1.0)).clamp(0.05, 0.2));
    let (below, above) = (share(below), share(above));
    let whole = range / (1.0 - below - above);
    [low - below * whole, high + above * whole]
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
    /// 1 when it is so much of the past that a line stands for the candles.
    far: f32,
    subject: &'a Subject<'a>,
    interval: Interval,
}

impl Drawing<'_> {
    /// The height that the volume takes.
    fn volume(&self) -> f32 {
        if self.subject.has_volume {
            self.view.plot.height() * VOLUME
        } else {
            0.0
        }
    }

    /// Where prices are, above the volume.
    fn prices(&self) -> Rect {
        let plot = self.view.plot;
        plot.with_max_y(plot.bottom() - self.volume())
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
            Interval::Minute => minute(time),
        };
        let galley = text::number(self.ui, &text, theme::semibold(SMALL));
        let size = vec2(galley.size().x + 18.0, 24.0);
        let room = plot.x_range().shrink(size.x / 2.0);
        let middle = within(self.view.x(index), room.min, room.max);
        let at = pos2(middle, self.foot());
        (Rect::from_center_size(at, size), galley)
    }

    /// The middle of the line of dates.
    fn foot(&self) -> f32 {
        self.view.plot.bottom() + DATES - 8.0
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
        let wanted = f64::from(area.height() / 76.0).clamp(2.0, 7.0);
        let step = step(self.ends[1] - self.ends[0], wanted);
        let mut price = (self.ends[0] / step).ceil() * step;
        let line = Stroke::new(1.0, theme::line());
        for _ in 0..12 {
            if price > self.ends[1] {
                break;
            }
            let y = self.y(price);
            let y_line = painter.round_to_pixel_center(y);
            painter.hline(plot.x_range(), y_line, line);
            let at = pos2(plot.right() + AXIS, y);
            if y > plot.top() + 6.0 && !is_covered(y) {
                // Whole steps need no places.
                let text = match places(step) {
                    0 => format::number(Decimal::from_f64_retain(price).unwrap_or_default(), 0),
                    _ => self.label(price),
                };
                let (size, room) = (SMALL, AXIS - 8.0);
                let galley = text::fitted_number(self.ui, &text, theme::regular, size, 10.0, room);
                text::put(painter, at, Align2::RIGHT_CENTER, galley, theme::muted());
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
        let y = self.foot();
        let end = (plot.right() + AXIS - self.subject.taken).min(plot.right() + 8.0);
        let months = self.months();
        for i in self.seen.clone() {
            let at = bars[i].at;
            let before = i.checked_sub(1).map(|i| bars[i].at);
            let Some(text) = self.date_mark(before, at, months) else {
                continue;
            };
            let x = self.view.x(i);
            let galley = text::number(self.ui, &text, theme::regular(SMALL));
            let half = galley.size().x / 2.0;
            if x - half < last + 22.0 || x - half < plot.left() || x + half > end {
                continue;
            }
            last = x + half;
            let is_covered =
                |label: Rect| (label.center().x - x).abs() < label.width() / 2.0 + half;
            if !pointer.is_some_and(is_covered) {
                let at = pos2(x, y);
                text::put(painter, at, Align2::CENTER_CENTER, galley, theme::muted());
            }
        }
    }

    /// Every how many months one has a name.
    fn months(&self) -> u32 {
        let bars = &self.series.bars[self.seen.clone()];
        let ends = bars.first().zip(bars.last());
        let days = ends.map_or(0, |(first, last)| (last.at - first.at).num_days());
        let width = bars.len() as f32 * self.view.width();
        curve::every(width * 30.0 / days.max(1) as f32)
    }

    fn date_mark(&self, before: Option<Time>, at: Time, months: u32) -> Option<String> {
        match self.interval {
            Interval::Day => {
                let before = before?;
                if before.month() == at.month() && before.year() == at.year() {
                    return None;
                }
                let text = if before.year() == at.year() {
                    format::month(at.month())
                } else {
                    trf!("{}년", at.year())
                };
                at.month0().is_multiple_of(months).then_some(text)
            }
            Interval::Minute => {
                let before = before?;
                if before.date_naive() != at.date_naive() {
                    return Some(format::month_day(at.date_naive()));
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

    /// Below the candles, where there is room for it. Of many days a column is their average.
    fn volumes(&self) {
        let (plot, width) = (self.view.plot, self.view.width());
        if !self.subject.has_volume {
            return;
        }
        let scale = self.ui.pixels_per_point();
        let round = |v: f32| v.round_to_pixels(scale);
        let many = (THINNEST / width).ceil().max(1.0) as usize;
        // The same days stay together while the chart moves.
        let start = self.seen.start / many * many;
        let all = &self.series.bars[start..self.seen.end];
        let volumes = all.chunks(many).map(|bars| {
            let sum: f64 = bars.iter().map(|bar| bar.volume).sum();
            sum / bars.len() as f64
        });
        let volumes: Vec<f64> = volumes.collect();
        let loudest = volumes.iter().copied().fold(0.0, f64::max);
        if loudest <= 0.0 {
            return;
        }
        let room = self.volume() - 8.0;
        let body = (width * many as f32 * 0.62).clamp(1.0 / scale, 24.0);
        let mut mesh = Mesh::default();
        for (i, volume) in volumes.into_iter().enumerate() {
            let middle = (start + i * many) as f32 + (many - 1) as f32 / 2.0;
            let x = plot.right() - (self.view.right - middle - 0.5) * width;
            let left = round(x - body / 2.0);
            let right = round(x + body / 2.0).max(left + 1.0 / scale);
            let height = ((volume / loudest) as f32 * room).max(1.0 / scale);
            let top = round(plot.bottom() - height);
            let place = Rect::from_x_y_ranges(left..=right, top..=plot.bottom());
            // The candle above it says which way the price went.
            mesh.add_colored_rect(place, theme::thin(0x2c));
        }
        self.painter().add(Shape::mesh(mesh));
    }

    /// What is left of the candles of so much time: a line through their last prices.
    fn closes(&self) {
        if self.far <= 0.0 {
            return;
        }
        let bars = &self.series.bars;
        // One more on each side, so the line goes on to the edges.
        let start = self.seen.start.saturating_sub(1);
        let end = (self.seen.end + 1).min(bars.len());
        let at = |i: usize| pos2(self.view.x(i), self.y(bars[i].close));
        let points: Vec<Pos2> = (start..end).map(at).collect();
        let mut painter = self.painter();
        painter.multiply_opacity(self.far);
        painter.add(Shape::line(points, Stroke::new(1.6, theme::text())));
    }

    fn candles(&self) {
        if self.far >= 1.0 {
            return;
        }
        let width = self.view.width();
        let bars = &self.series.bars[self.seen.clone()];
        let pixel = 1.0 / self.ui.pixels_per_point();
        let body = (width * 0.62).clamp(pixel, 24.0);
        let wick = pixel.max((width * 0.1).min(1.5));
        let mut mesh = Mesh::default();
        mesh.reserve_triangles(bars.len() * 4);
        mesh.reserve_vertices(bars.len() * 8);
        let scale = self.ui.pixels_per_point();
        let round = |v: f32| v.round_to_pixels(scale);
        for (i, bar) in self.seen.clone().zip(bars) {
            let x = self.view.x(i);
            let is_up = bar.close >= bar.open;
            let color = if is_up {
                theme::up_mark()
            } else {
                theme::down_mark()
            };
            let color = color.gamma_multiply(1.0 - self.far);
            let left = round(x - body / 2.0);
            let right = round(x + body / 2.0).max(left + pixel);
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
        self.painter().add(Shape::mesh(mesh));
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
                let (color, width) = theme::average(i);
                painter.add(Shape::line(points, Stroke::new(width, color)));
            }
        }
    }

    /// The price of now, and what else matters to the user. Returns where the names are.
    fn lines(&self, price: Option<Decimal>) -> Vec<Rect> {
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
            dashed(&painter, plot.x_range().into(), *y, Stroke::new(1.0, color));
        }
        if let Some((_, y)) = now {
            let color = theme::text().gamma_multiply(0.6);
            dashed(&painter, plot.x_range().into(), y, Stroke::new(1.2, color));
        }
        // Names that would cover each other stand side by side.
        let mut taken: Vec<Rect> = Vec::new();
        for (line, y) in lines {
            let text = format!(
                "{} {}",
                line.name,
                format::price(self.subject.currency, line.price)
            );
            let galley = text::number(self.ui, &text, theme::semibold(12.5));
            let size = galley.size() + vec2(14.0, 5.0);
            let close = taken.iter().filter(|o| (o.center().y - y).abs() < size.y);
            let left = close.map(|o| o.right()).fold(plot.left(), f32::max);
            let place = Align2::LEFT_CENTER.anchor_size(pos2(left + 4.0, y), size);
            if place.right() > plot.right() {
                continue;
            }
            taken.push(place);
            painter.rect_filled(place, CornerRadius::from(7.0), theme::knob());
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
            self.axis_label(y, &text, None);
            let x = self.view.x(self.series.bars.len() - 1);
            if self.far > 0.0 && plot.x_range().contains(x) {
                let mut painter = self.ui.painter().clone();
                painter.multiply_opacity(self.far);
                curve::dot(&painter, pos2(x, y));
            }
        }
        taken
    }

    /// Names the highest and the lowest price of what can be seen, with its day or minute, right
    /// at the candle. `taken` is where other names are.
    fn extremes(&self, taken: &[Rect], id: Id) {
        let bars = &self.series.bars;
        let Some([low, high]) = extremes(&bars[self.seen.clone()]) else {
            return;
        };
        let [low, high] = [low, high].map(|i| self.seen.start + i);
        if bars[low].low >= bars[high].high {
            return;
        }
        let area = self.prices();
        for (name, index, price, way) in [
            (tr!("최고"), high, bars[high].high, -1.0),
            (tr!("최저"), low, bars[low].low, 1.0),
        ] {
            let ui = self.ui;
            let quiet = || theme::regular(12.5);
            let name = text::line(ui, name, quiet());
            let price_text = text::number(ui, &self.label(price), theme::semibold(12.5));
            let day = text::number(ui, &self.moment(index), quiet());
            let parts = [
                (name, theme::muted()),
                (price_text, theme::text()),
                (day, theme::muted()),
            ];
            let width = parts.iter().map(|(part, _)| part.size().x).sum::<f32>() + 2.0 * 5.0;
            let size = vec2(width, 16.0);
            let x = area.x_range().shrink(size.x / 2.0);
            let y = area.y_range().shrink(size.y / 2.0);
            let middle = pos2(
                within(self.view.x(index), x.min, x.max),
                within(self.y(price) + way * 11.0, y.min, y.max),
            );
            let mut place = Rect::from_center_size(middle, size);
            for other in taken {
                if other.intersects(place) {
                    let left = other.right() + 6.0;
                    place = place.translate(vec2(left - place.left(), 0.0));
                }
            }
            if place.right() > area.right() + 1.0 {
                continue;
            }
            // It fades in at another candle, and goes along with its own.
            let mut painter = self.painter();
            let id = id.with(("extreme", self.subject.symbol, way as i8, index));
            painter.multiply_opacity(motion::appear(ui.ctx(), id, Spring::QUICK).clamp(0.0, 1.0));
            let mut left = place.left();
            for (part, color) in parts {
                let width = part.size().x;
                let at = pos2(left, place.center().y);
                text::put(&painter, at, Align2::LEFT_CENTER, part, color);
                left += width + 5.0;
            }
        }
    }

    /// `10월 13일`, with the year if more than one can be seen, or the minute.
    fn moment(&self, index: usize) -> String {
        let bars = &self.series.bars;
        let at = bars[index].at;
        let ends = [self.seen.start, self.seen.end - 1].map(|i| bars[i].at);
        match self.interval {
            Interval::Minute if ends[0].date_naive() == ends[1].date_naive() => format::clock(at),
            Interval::Minute => {
                let (date, clock) = (at.date_naive(), format::clock(at));
                match language() {
                    Language::Korean => format!("{}일 {clock}", at.day()),
                    Language::English => format!("{} {clock}", format::month_day(date)),
                }
            }
            Interval::Day if (ends[1] - ends[0]).num_days() > 300 => {
                format::short_day(at.date_naive())
            }
            Interval::Day => format::month_day(at.date_naive()),
        }
    }

    /// A price on the scale, on a surface of its own if it covers others.
    fn axis_label(&self, y: f32, text: &str, fill: Option<Color32>) {
        let plot = self.view.plot;
        let end = plot.right() + AXIS;
        let room = AXIS - 4.0;
        let galley = text::fitted_number(self.ui, text, theme::semibold, SMALL + 0.5, 9.0, room);
        let painter = self.ui.painter();
        if let Some(fill) = fill {
            let size = vec2(galley.size().x + 16.0, 24.0);
            let place = Align2::RIGHT_CENTER.anchor_size(pos2(end + 8.0, y), size);
            painter.rect_filled(place, CornerRadius::from(size.y / 2.0), fill);
        }
        let at = pos2(end, y);
        text::put(painter, at, Align2::RIGHT_CENTER, galley, theme::text());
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
            let line = Stroke::new(1.0, theme::muted().gamma_multiply(0.7));
            dashed(&self.painter(), plot.x_range().into(), y, line);
            let text = self.label(self.price(y));
            self.axis_label(y, &text, Some(theme::knob()));
        }
        let (place, galley) = self.date_label(index);
        let painter = ui.painter();
        painter.rect_filled(
            place,
            CornerRadius::from(place.height() / 2.0),
            theme::knob(),
        );
        text::put(
            painter,
            place.center(),
            Align2::CENTER_CENTER,
            galley,
            theme::text(),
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
        let y = self.prices().bottom() - 4.5;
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
                (3.6, theme::text())
            } else {
                (2.0, theme::faint())
            };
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
            .on_hover_text_at_pointer(trf!("공시·공지\n{text}"));
    }

    /// The numbers of the candle at the pointer, above the chart.
    fn legend(&self, rect: Rect, pointed: Option<usize>) {
        let bars = &self.series.bars;
        let Some(index) = pointed else {
            return;
        };
        let (ui, bar) = (self.ui, &bars[index]);
        let y = rect.top() + 5.0;
        let mut x = rect.left();
        let quiet = theme::muted();
        let small = || theme::regular(SMALL);
        for (name, value) in [
            (tr!("시"), bar.open),
            (tr!("고"), bar.high),
            (tr!("저"), bar.low),
            (tr!("종"), bar.close),
        ] {
            let end = text::paint(ui, pos2(x, y), Align2::LEFT_CENTER, name, small(), quiet);
            let at = pos2(end.right() + 4.0, y);
            let text = self.label(value);
            let font = theme::semibold(SMALL);
            let end = text::paint_number(ui, at, Align2::LEFT_CENTER, &text, font, theme::text());
            x = end.right() + 12.0;
        }
        if let Some(before) = index.checked_sub(1).map(|i| bars[i].close)
            && before > 0.0
        {
            let rate = Decimal::from_f64_retain(bar.close / before - 1.0).unwrap_or_default();
            // The arrow says which way it went.
            let text = format::percent_fine(rate.abs());
            let trend = Trend::of(rate.round_dp(4));
            let at = pos2(x, y);
            let end = paint_change(ui, at, Align2::LEFT_CENTER, &text, trend, SMALL);
            x = end.right() + 14.0;
        }
        let volume = Decimal::from_f64_retain(bar.volume).unwrap_or_default();
        let text = trf!("거래량 {}", format::count(volume));
        if x + 90.0 < rect.right() {
            text::paint_number(ui, pos2(x, y), Align2::LEFT_CENTER, &text, small(), quiet);
        }
    }
}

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

    fn bar(low: f64, high: f64) -> Bar {
        let at = vs_core::chrono::DateTime::default();
        let (open, close, volume) = (low, high, 1.0);
        Bar {
            at,
            open,
            high,
            low,
            close,
            volume,
        }
    }

    #[test]
    fn the_newest_of_equal_extremes_counts() {
        let bars = [(3.0, 9.0), (1.0, 5.0), (1.0, 9.0), (2.0, 4.0)];
        let bars = bars.map(|(low, high)| bar(low, high));
        assert_eq!(extremes(&bars), Some([2, 2]));
        assert_eq!(extremes(&bars[..2]), Some([1, 0]));
        assert_eq!(extremes(&[]), None);
    }

    #[test]
    fn names_have_room_beyond_the_extremes() {
        let bars = [bar(100.0, 120.0), bar(90.0, 110.0)];
        for height in [150.0, 240.0, 600.0] {
            let [low, high] = fitting(&bars, [NAMED + MARKS, NAMED], height);
            let size = |price: f64| price / (high - low) * f64::from(height);
            assert!(size(high - 120.0) >= f64::from(NAMED) - 0.01, "{height}");
            assert!(
                size(90.0 - low) >= f64::from(NAMED + MARKS) - 0.01,
                "{height}"
            );
            assert!(size(30.0) > 0.6 * f64::from(height), "{height}");
        }
    }

    #[test]
    fn a_longer_past_has_whole_years() {
        let mut days = sample::candles(&Symbol::new("005930"), Interval::Day);
        // There is one for every day, and a few of them may be missing.
        let newest = |count: usize| years(&days[days.len() - count..]);
        assert_eq!([0, 1, 300, 360, 725, 1300].map(newest), [0, 0, 0, 1, 2, 3]);
        assert_eq!(Range::Years.count(&days, Country::Kr), 3 * 365 + 1);
        // All there is, if that is less than one.
        assert_eq!(Range::Years.count(&days[1200..], Country::Kr), 100);
        days[0].at -= Duration::days(4000);
        assert_eq!(years(&days), 5);
    }

    #[test]
    fn a_day_goes_on_past_midnight_while_america_trades() {
        let minute = |text: &str| Candle {
            at: text.parse().unwrap(),
            ..sample::candles(&Symbol::new("AAPL"), Interval::Minute).remove(0)
        };
        let minutes: Vec<Candle> = [
            // The end of the session before, and one that has begun at 23:30.
            "2026-12-10T05:58:00+09:00",
            "2026-12-10T05:59:00+09:00",
            "2026-12-10T23:30:00+09:00",
            "2026-12-10T23:59:00+09:00",
            "2026-12-11T00:00:00+09:00",
        ]
        .map(minute)
        .into();
        assert_eq!(Range::Day.count(&minutes, Country::Us), 3);
        assert_eq!(Range::Day.count(&minutes[..4], Country::Us), 2);
        // Korea never trades at that time.
        assert_eq!(Range::Day.count(&minutes, Country::Kr), 1);
        assert_eq!(Range::Day.count(&[], Country::Us), 0);
    }

    #[test]
    fn a_minute_says_its_day_in_both_languages() {
        let at = "2027-01-02T09:30:00+09:00".parse().unwrap();
        assert_eq!(minute(at), "1.2 09:30");
        vs_core::speak_here(Language::English);
        assert_eq!(minute(at), "Jan 2 09:30");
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
