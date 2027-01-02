//! Finding stocks by conditions. How many meet them is the one big number, and below it stand
//! all of those. The conditions have a column of their own, and both stay in view while the list
//! scrolls: whoever changes one sees at once what becomes of it.

mod conditions;
mod table;
mod wish;

use std::sync::Arc;

use eframe::egui::{
    Align, Align2, Context, Layout, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{
    Command, Country, Decimal, Filter, Metric, Origin, Preset, Row, ScreenState, is_english, tr,
    trf,
};

use self::conditions::Typing;
use self::wish::Wish;
use super::{Part, choose_part, turn};
use crate::app::Cx;
use crate::format::{self, particle};
use crate::theme;
use crate::ui::clicks;
use crate::ui::inside;
use crate::ui::page::{self, Grid, Hero, Note, Pane};
use crate::ui::range::Scale;
use crate::ui::text;
use crate::ui::widgets::{Button, Choice, Emphasis, ring, words_in_columns};

/// A line of the conditions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Condition {
    Limits(Metric),
    /// The company earns something after a loss in the year before.
    Turned,
}

impl Condition {
    fn name(self) -> &'static str {
        match self {
            Self::Limits(metric) => metric.name(),
            Self::Turned => tr!("흑자 전환", "Turned profitable"),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::Limits(metric) => metric.about(),
            Self::Turned => tr!(
                "최근 1년은 흑자이고, 그 전 1년은 적자였던 기업.",
                "Companies with a profit in the last year and a loss in the year before."
            ),
        }
    }

    /// Whether a stock meets it. One without limits doesn't ask for anything.
    fn is_met(self, filter: &Filter, row: &Row) -> bool {
        match self {
            Self::Turned => row.is_turned,
            Self::Limits(metric) => {
                let range = filter.range(metric);
                let value = row.values.get(metric);
                range.is_open() || value.is_some_and(|value| range.has(value))
            }
        }
    }
}

/// Which stocks somebody looks for, and in which order.
#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    filter: Filter,
    /// In the order in which they were added. One without limits is only here, as it is no part
    /// of the filter.
    lines: Vec<Condition>,
    by: Metric,
    is_rising: bool,
}

/// Everything there is, the largest first.
impl Default for Wanted {
    fn default() -> Self {
        Self::new(Filter::default(), (Metric::MarketCap, false))
    }
}

impl Wanted {
    fn new(filter: Filter, (by, is_rising): (Metric, bool)) -> Self {
        let metrics = filter.ranges.iter();
        let mut lines: Vec<_> = metrics.map(|(m, _)| Condition::Limits(*m)).collect();
        if filter.is_turned {
            lines.push(Condition::Turned);
        }
        Self {
            filter,
            lines,
            by,
            is_rising,
        }
    }

    /// Whether it finds the same as that, in whatever order.
    fn finds(&self, other: &Filter) -> bool {
        let filter = &self.filter;
        let ranges = |filter: &Filter| filter.ranges.len();
        filter.country == other.country
            && filter.is_turned == other.is_turned
            && ranges(filter) == ranges(other)
            && filter.ranges.iter().all(|(m, r)| other.range(*m) == *r)
    }

    fn preset(&self) -> Option<Preset> {
        let mut all = Preset::ALL.into_iter();
        all.find(|preset| self.finds(&preset.filter()))
    }

    /// Somebody has put this together, and would have to do so again.
    fn is_own(&self) -> bool {
        !self.filter.is_empty() && self.preset().is_none()
    }

    fn add(&mut self, line: Condition) {
        if !self.lines.contains(&line) {
            self.lines.push(line);
        }
        if line == Condition::Turned {
            self.filter.is_turned = true;
        }
    }

    fn remove(&mut self, line: Condition) {
        self.lines.retain(|other| *other != line);
        match line {
            Condition::Limits(metric) => self.filter.set(metric, Default::default()),
            Condition::Turned => self.filter.is_turned = false,
        }
    }

    /// The smallest first where those are the ones that people look for. Once more turns it
    /// around.
    fn sort(&mut self, by: Metric) {
        self.is_rising = self.next_way(by);
        self.by = by;
    }

    /// Whether the smallest would come first then.
    fn next_way(&self, by: Metric) -> bool {
        match by == self.by {
            true => !self.is_rising,
            false => by.is_better_low(),
        }
    }
}

/// How one condition divides the stocks that meet all others.
struct Spread {
    /// How many there are at each place between its first and its last stop, as a part of the
    /// most.
    heights: Vec<f32>,
    /// How many there would be without it.
    without: usize,
}

/// What was found. It is looked for again only when something of this has changed.
#[derive(Default)]
struct Found {
    rows: Arc<Vec<Row>>,
    wanted: Option<Wanted>,
    /// Where they are in `rows`.
    list: Vec<usize>,
    /// In the order of the conditions.
    spreads: Vec<Spread>,
    /// Stocks of the other country that meet everything else.
    elsewhere: usize,
    /// All there are in America and in Korea.
    counts: [usize; 2],
    /// The month in which the figures of most companies end.
    month: Option<NaiveDate>,
}

/// Each step between two stops is divided into so many places.
const PLACES: usize = 4;

fn scale(metric: Metric) -> Scale {
    Scale::new(metric.stops(), metric == Metric::MarketCap)
}

impl Found {
    /// Returns whether there is something else now.
    fn look(&mut self, rows: &Arc<Vec<Row>>, wanted: &Wanted) -> bool {
        let has_same_rows = Arc::ptr_eq(&self.rows, rows);
        if has_same_rows && self.wanted.as_ref() == Some(wanted) {
            return false;
        }
        if !has_same_rows {
            self.rows = rows.clone();
            let count = |country| {
                let all = rows.iter().filter(|row| row.symbol.country() == country);
                all.count()
            };
            self.counts = [Country::Us, Country::Kr].map(count);
            self.month = month(rows);
        }
        self.list = wanted.filter.find(rows, wanted.by, wanted.is_rising);
        self.divide(wanted);
        self.wanted = Some(wanted.clone());
        true
    }

    /// Whoever fails only one of the conditions tells something about that one.
    fn divide(&mut self, wanted: &Wanted) {
        let Wanted { filter, lines, .. } = wanted;
        let empty = |line: &Condition| match line {
            Condition::Limits(metric) => vec![0; PLACES * (metric.stops().len() - 1)],
            Condition::Turned => Vec::new(),
        };
        let mut counts: Vec<Vec<u32>> = lines.iter().map(empty).collect();
        let mut without = vec![0; lines.len()];
        self.elsewhere = 0;
        for row in self.rows.iter() {
            let is_here = filter.country.is_none_or(|c| c == row.symbol.country());
            let mut failed = (0..lines.len()).filter(|i| !lines[*i].is_met(filter, row));
            let (first, second) = (failed.next(), failed.next());
            let about = match (is_here, first, second) {
                (true, None, _) => 0..lines.len(),
                (true, Some(only), None) => only..only + 1,
                (false, None, _) => {
                    self.elsewhere += 1;
                    continue;
                }
                _ => continue,
            };
            for i in about {
                without[i] += 1;
                let Condition::Limits(metric) = lines[i] else {
                    continue;
                };
                if let Some(value) = row.values.get(metric) {
                    let last = counts[i].len() - 1;
                    let at = scale(metric).place(value) * counts[i].len() as f32;
                    counts[i][(at as usize).min(last)] += 1;
                }
            }
        }
        let spreads = counts.into_iter().zip(without).map(|(counts, without)| {
            let most = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
            Spread {
                heights: counts.iter().map(|count| *count as f32 / most).collect(),
                without,
            }
        });
        self.spreads = spreads.collect();
    }

    /// Whether nothing is known of the stocks that somebody looks for, so nobody can tell how
    /// many of them there are.
    fn is_unknown(&self, country: Option<Country>) -> bool {
        let [american, korean] = self.counts;
        let count = match country {
            None => american + korean,
            Some(Country::Us) => american,
            Some(Country::Kr) => korean,
        };
        count == 0
    }
}

/// Each company has reported up to another day. This is where most of them end.
fn month(rows: &[Row]) -> Option<NaiveDate> {
    let mut months: Vec<(i32, u32)> = rows
        .iter()
        .filter_map(|row| row.as_of.map(|day| (day.year(), day.month())))
        .collect();
    months.sort_unstable();
    let most = months.chunk_by(|a, b| a == b).max_by_key(|same| same.len());
    let (year, month) = *most?.first()?;
    NaiveDate::from_ymd_opt(year, month, 1)
}

#[derive(Default)]
pub(super) struct State {
    wanted: Wanted,
    /// Own conditions that others have taken the place of.
    before: Option<Wanted>,
    found: Found,
    wish: Wish,
    /// The limits that are being typed.
    typing: Option<Typing>,
    table: table::State,
    /// What is found begins at its top again.
    is_new: bool,
    /// When the engine was asked for the figures, by the clock of egui.
    asked_at: Option<f64>,
    /// When somebody has clicked for that.
    retried_at: Option<f64>,
    /// The last one in which all of this was on the screen.
    frame: u64,
    /// It was so in the one before this as well. What comes now comes to what is there.
    is_there: bool,
}

impl State {
    /// Looks for something else from now on.
    fn want(&mut self, ctx: &Context, wanted: Wanted) {
        if self.wanted.is_own() && self.wanted != wanted {
            self.before = Some(self.wanted.clone());
        }
        self.typing = None;
        self.wish.forget();
        self.change(ctx, |now| *now = wanted);
    }

    /// Changes a part of it.
    fn change(&mut self, ctx: &Context, change: impl FnOnce(&mut Wanted)) {
        let (lines, before) = (self.wanted.lines.len(), self.wanted.clone());
        change(&mut self.wanted);
        if self.wanted.lines.len() != lines {
            // Everything below it has moved.
            clicks::note_change(ctx);
        }
        if self.wanted != before {
            self.is_new = true;
            ctx.request_repaint();
        }
    }

    /// Asks for the figures when somebody comes here, and again while they stay.
    fn ask(&mut self, ctx: &Context, cx: &mut Cx) {
        /// The engine doesn't answer what comes within a minute.
        const EVERY: f64 = 65.0;
        let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
        self.is_there = self.asked_at.is_some() && self.frame + 1 >= frame;
        self.frame = frame;
        let waited = self.asked_at.map_or(EVERY, |at| now - at);
        if !self.is_there || waited >= EVERY {
            cx.send(Command::LoadScreening);
            self.asked_at = Some(now);
        }
        let left = self.asked_at.map_or(EVERY, |at| at + EVERY - now);
        ctx.request_repaint_after_secs(left.max(0.1) as f32);
    }

    /// Asks once more for what has failed. The button says so for a moment, whatever comes.
    fn retry(&mut self, ui: &mut Ui, cx: &mut Cx, emphasis: Emphasis) {
        const ANSWER: f64 = 3.0;
        let now = ui.input(|i| i.time);
        let is_asked = self.retried_at.is_some_and(|at| now - at < ANSWER);
        let text = if is_asked {
            tr!("다시 받는 중", "Trying again")
        } else {
            tr!("다시 시도", "Try again")
        };
        let button = Button::new(text).emphasis(emphasis).enabled(!is_asked);
        if button.show(ui).clicked() {
            cx.send(Command::LoadScreening);
            self.retried_at = Some(now);
        }
        if let Some(at) = self.retried_at.filter(|_| is_asked) {
            let left = (at + ANSWER - now).max(0.05);
            ui.ctx().request_repaint_after_secs(left as f32);
        }
    }

    /// What is looked for, in a few words.
    fn title(&self) -> &'static str {
        let filter = &self.wanted.filter;
        match (self.wanted.preset(), filter.country) {
            (Some(preset), _) => preset.name(),
            _ if !filter.is_empty() => tr!("내 조건", "My filters"),
            (_, None) => tr!("모든 종목", "All stocks"),
            (_, Some(Country::Us)) => tr!("모든 미국 종목", "All US stocks"),
            (_, Some(Country::Kr)) => tr!("모든 국내 종목", "All Korean stocks"),
        }
    }
}

/// Between the lines at the top and the heads of the table.
const BELOW_TOP: f32 = 20.0;

/// The words at the top are the same as those of the other part, and everything else comes and
/// goes with them.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, part: &mut Part, window: Rect) {
    let ctx = &ui.ctx().clone();
    state.ask(ctx, cx);
    wish::take_answer(ctx, cx.store, state);
    let rows = &cx.store.screening.rows;
    let has_changed = state.found.look(rows, &state.wanted);
    let is_new = std::mem::take(&mut state.is_new);
    let (grid, now) = (Grid::of(window), Part::Find);

    let place = Rect::from_x_y_ranges(grid.span(0..2), window.y_range());
    let bottom = inside(ui, "above the table", place, Layout::default(), |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        ui.add_space(grid.above());
        page::columns(ui, &grid, [1, 1], |[main, side]| {
            choose_part(main, &grid, part);
            let below = turn(main, now, *part, |ui| count(ui, cx, &grid, state));
            turn(side, now, *part, |ui| presets(ui, state, below));
        });
        turn(ui, now, *part, |ui| notes(ui, cx, state));
        ui.add_space(BELOW_TOP);
        ui.cursor().top()
    });
    let next = *part;
    // It stays beside the list. Only what doesn't fit into the window scrolls.
    let pane = Pane {
        columns: 2..3,
        top: window.top(),
        wheel: Rect::NOTHING,
        is_new: false,
    };
    let beside = turn(ui, now, next, |ui| {
        pane.scroll(ui, "conditions", window, |ui, grid| {
            ui.add_space(grid.above());
            conditions::show(ui, cx, state);
        })
    });
    let place = Rect::from_x_y_ranges(grid.span(0..2), bottom..=window.bottom());
    turn(ui, now, next, |ui| {
        let rest = inside(ui, "heads", place, Layout::default(), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            table::heads(ui, state);
            ui.cursor().top()
        });
        let wheel = match beside.is_longer {
            true => window.with_max_x(grid.span(0..2).max),
            false => window,
        };
        let pane = Pane {
            columns: 0..2,
            top: rest,
            wheel,
            is_new,
        };
        pane.scroll(ui, "found", window, |ui, _| {
            table::show(ui, cx, state, has_changed);
        });
    });
}

/// How many meet the conditions, and of how many. Returns the place of the last line.
fn count(ui: &mut Ui, cx: &Cx, grid: &Grid, state: &State) -> Rect {
    let screening = &cx.store.screening;
    let is_sample = screening.origin == Origin::Sample;
    let (found, filter) = (&state.found, &state.wanted.filter);
    let has_rows = !found.is_unknown(filter.country);
    let below = match &screening.state {
        ScreenState::Idle | ScreenState::Loading(_) if !has_rows => {
            page::waiting(ui, grid, state.title(), "", 0.0).below
        }
        _ => {
            let number = match has_rows {
                true => count_of(found.list.len()),
                false => format::UNKNOWN.into(),
            };
            let hero = Hero {
                label: state.title(),
                about: "",
                is_sample: is_sample && has_rows,
                number: number.into(),
                taken: 0.0,
            };
            page::hero(ui, grid, &hero).below
        }
    };
    let [american, korean] = found.counts.map(count_of);
    let all = match (filter.country, filter.is_empty()) {
        _ if !has_rows => None,
        (None, true) => Some(match found.counts {
            [_, 0] => tr!("모두 미국 종목", "all US").into(),
            [0, _] => tr!("모두 국내 종목", "all Korean").into(),
            _ => trf!(
                "미국 {american}, 국내 {korean}",
                "US {american}, Korea {korean}"
            ),
        }),
        // The big number says it.
        (Some(_), true) => None,
        (None, _) => Some(trf!("전체 {} 중", "of {}", count_of(screening.rows.len()))),
        (Some(Country::Us), _) => Some(trf!("미국 {american} 중", "of {american} in the US")),
        (Some(Country::Kr), _) => Some(trf!("국내 {korean} 중", "of {korean} in Korea")),
    };
    let (progress, state) = match &screening.state {
        ScreenState::Loading(part) => {
            let part = part.clamp(0.0, 1.0);
            let percent = (100.0 * part).floor();
            (
                Some(part),
                Some(trf!(
                    "재무 정보 모으는 중 {percent}%",
                    "Collecting financials {percent}%"
                )),
            )
        }
        ScreenState::Idle if !has_rows => (
            None,
            Some(tr!("재무 정보를 기다리는 중", "Waiting for financials").into()),
        ),
        ScreenState::Failed(_) if !has_rows => (
            None,
            Some(
                tr!(
                    "재무 정보를 받지 못했습니다",
                    "Financials could not be loaded"
                )
                .into(),
            ),
        ),
        ScreenState::Ready if !has_rows => (None, None),
        _ => {
            let month = |day: NaiveDate| {
                let month = format::year_month(day);
                trf!("{month} 실적 기준", "Results as of {month}")
            };
            (None, found.month.map(month))
        }
    };
    let text: Vec<String> = [all, state].into_iter().flatten().collect();
    let text = text.join(" · ");
    if text.is_empty() {
        return below;
    }
    let mut line = below;
    if let Some(part) = progress {
        /// What the ring takes in front of the words.
        const RING: f32 = 23.0;
        let at = line.left_center() + vec2(7.0, 0.0);
        ring(ui, at, 6.0, part, theme::text());
        line.min.x += RING;
    }
    let response = ui.interact(below, ui.id().with("of how many"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &text));
    let galley = text::fitted_number(ui, &text, theme::regular, 15.0, 11.0, line.width());
    let at = line.left_center();
    text::put(
        ui.painter(),
        at,
        Align2::LEFT_CENTER,
        galley,
        theme::muted(),
    );
    below
}

/// `1,212개`
fn count_of(stocks: usize) -> String {
    format::number(Decimal::from(stocks), 0) + tr!("개", "")
}

/// Conditions that are there already. A click fills them in, where they can be changed.
fn presets(ui: &mut Ui, state: &mut State, below: Rect) {
    const ROW: f32 = 34.0;
    const COLUMNS: usize = 2;
    page::section(ui, tr!("바로 찾기", "Quick screens"), |_| {});
    let rows = Preset::ALL.len().div_ceil(COLUMNS) as f32;
    let size = vec2(ui.available_width(), rows * ROW);
    let (place, _) = ui.allocate_exact_size(size, Sense::hover());
    let choices = Preset::ALL.map(|preset| {
        let text = match preset {
            // All of it is wider than its column.
            Preset::Payer if is_english() => "Low-debt payers",
            preset => preset.name(),
        };
        Choice::new(preset, text).named(preset.name())
    });
    let chosen = state.wanted.preset();
    let pointed = words_in_columns(ui, "presets", place, COLUMNS, chosen, &choices);
    if let Some(preset) = pointed.clicked {
        let wanted = Wanted::new(preset.filter(), preset.order());
        state.want(ui.ctx(), wanted);
    }
    // What it is about, in line with the last one beside it.
    let about = pointed.at.or(chosen).map(Preset::about);
    let about = about.unwrap_or(tr!(
        "누르면 조건이 바로 채워집니다.",
        "Click one to fill in its filters."
    ));
    let line = Rect::from_x_y_ranges(place.x_range(), below.y_range());
    let response = ui.interact(line, ui.id().with("about"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, about));
    let font = theme::regular(14.0);
    let at = line.left_center();
    text::paint_elided(ui, at, line.width(), about, font, theme::muted());
}

/// What is missing, and why. It is about everything below, so it stands above that.
fn notes(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    const ABOVE: f32 = 12.0;
    let store = cx.store;
    for note in &store.screening.notes {
        ui.add_space(ABOVE);
        page::note(ui, note, Note::Hint);
    }
    let ScreenState::Failed(why) = &store.screening.state else {
        return;
    };
    if store.screening.rows.is_empty() {
        return;
    }
    /// The button at the end, whose words end where everything does.
    const BUTTON: Vec2 = vec2(110.0, theme::CONTROL_HEIGHT);
    const PADDING: f32 = 16.0;
    ui.add_space(ABOVE);
    let rest = ui.available_rect_before_wrap();
    let text = trf!(
        "새로 받지 못해 이전 정보를 보여 드립니다. {why}",
        "Showing earlier data, as new data could not be loaded. {why}"
    );
    let place = rest.with_max_x(rest.right() - BUTTON.x);
    let height = inside(ui, "stale", place, Layout::default(), |ui| {
        page::note(ui, &text, Note::Problem);
        ui.min_rect().height()
    });
    ui.add_space(height);
    let corner = pos2(
        rest.right() + PADDING,
        rest.top() + text::leading(14.0) / 2.0,
    );
    let place = Align2::RIGHT_CENTER.anchor_size(corner, BUTTON);
    let layout = Layout::right_to_left(Align::Center);
    inside(ui, "retry", place, layout, |ui| {
        state.retry(ui, cx, Emphasis::Quiet);
    });
}

/// `배당수익률과 FCF 수익률은`, for what Korean companies don't tell.
fn foreign(filter: &Filter) -> Option<String> {
    let names: Vec<&str> = filter.foreign().map(Metric::name).collect();
    let (last, others) = names.split_last()?;
    if is_english() {
        return Some(match others {
            [] => (*last).into(),
            others => format!("{} and {last}", others.join(", ")),
        });
    }
    let mut text = String::new();
    for name in others {
        text += name;
        text += particle(name, "과 ", "와 ");
    }
    Some(text + last + particle(last, "은", "는"))
}

#[cfg(test)]
mod tests {
    use vs_core::{Range, sample};

    use super::*;

    fn of(preset: Preset) -> Wanted {
        Wanted::new(preset.filter(), preset.order())
    }

    /// There are thousands of stocks, so nobody looks through them for the same once more.
    #[test]
    fn it_looks_again_only_if_something_has_changed() {
        let rows = sample::screening().rows;
        let (mut found, mut wanted) = (Found::default(), Wanted::default());
        assert!(found.look(&rows, &wanted));
        assert_eq!(found.list.len(), rows.len());
        assert!(!found.look(&rows, &wanted));
        wanted.sort(Metric::Per);
        assert!(found.look(&rows, &wanted));
        // What has just come may be different.
        assert!(found.look(&Arc::new(rows.to_vec()), &wanted));
        assert!(!found.is_unknown(None) && !found.is_unknown(Some(Country::Kr)));
        assert!(found.look(&Arc::default(), &wanted));
        assert!(found.is_unknown(None) && found.is_unknown(Some(Country::Kr)));
    }

    /// What a slider shows are the stocks that meet everything else.
    #[test]
    fn a_condition_shows_what_it_takes_away() {
        let rows = sample::screening().rows;
        for preset in Preset::ALL {
            let wanted = of(preset);
            let mut found = Found::default();
            found.look(&rows, &wanted);
            assert_eq!(found.spreads.len(), wanted.lines.len());
            for (line, spread) in wanted.lines.iter().zip(&found.spreads) {
                let mut others = wanted.clone();
                others.remove(*line);
                let count = others.filter.find(&rows, Metric::Per, true).len();
                assert_eq!(spread.without, count, "{preset:?} {line:?}");
                let Condition::Limits(metric) = line else {
                    assert!(spread.heights.is_empty());
                    continue;
                };
                assert_eq!(spread.heights.len(), PLACES * (metric.stops().len() - 1));
                let most = spread.heights.iter().copied().fold(0.0, f32::max);
                assert_eq!(most, 1.0, "{preset:?} {line:?}");
            }
        }
    }

    /// Whoever looks for something in Korea that only American companies tell.
    #[test]
    fn stocks_of_the_other_country_are_counted_as_well() {
        let rows = sample::screening().rows;
        let mut wanted = of(Preset::CashRich);
        let american = wanted.filter.find(&rows, Metric::Per, true).len();
        wanted.filter.country = Some(Country::Kr);
        let mut found = Found::default();
        found.look(&rows, &wanted);
        assert!(found.list.is_empty());
        assert_eq!(found.elsewhere, american);
    }

    #[test]
    fn a_ready_made_choice_is_known_whatever_its_order() {
        let mut wanted = of(Preset::Cheap);
        wanted.filter.ranges.reverse();
        wanted.sort(Metric::Roe);
        // One without limits doesn't take anything away.
        wanted.add(Condition::Limits(Metric::Psr));
        assert_eq!(wanted.preset(), Some(Preset::Cheap));
        assert!(!wanted.is_own());
        wanted.filter.country = Some(Country::Us);
        assert_eq!(wanted.preset(), None);
        assert!(wanted.is_own());
        assert!(!Wanted::default().is_own());
    }

    #[test]
    fn what_people_look_for_comes_first() {
        let mut wanted = Wanted::default();
        for (metric, is_rising) in [
            (Metric::Per, true),
            (Metric::Per, false),
            (Metric::Roe, false),
            (Metric::Roe, true),
            (Metric::Per, true),
        ] {
            wanted.sort(metric);
            assert_eq!((wanted.by, wanted.is_rising), (metric, is_rising));
        }
    }

    #[test]
    fn the_month_is_that_of_most_companies() {
        let row = &sample::screening().rows[0];
        let day = NaiveDate::from_ymd_opt;
        let days = [
            day(2026, 9, 30),
            None,
            day(2026, 12, 31),
            day(2026, 9, 26),
            day(2026, 6, 30),
        ];
        let rows = days.map(|as_of| Row {
            as_of,
            ..row.clone()
        });
        assert_eq!(month(&rows), day(2026, 9, 1));
        assert_eq!(month(&rows[1..2]), None);
    }

    #[test]
    fn what_korean_companies_dont_tell_is_named() {
        let mut filter = Preset::Cheap.filter();
        assert_eq!(foreign(&filter), None);
        filter.set(Metric::DividendYield, Range::from(0.03));
        assert_eq!(foreign(&filter).unwrap(), "배당수익률은");
        filter.set(Metric::EvEbitda, Range::up_to(10.0));
        assert_eq!(foreign(&filter).unwrap(), "배당수익률과 EV/EBITDA는");
    }
}
