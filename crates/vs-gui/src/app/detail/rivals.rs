//! The stock among others in the same business: how it compares in a sentence, where it stands by
//! a few figures, and next to companies of about its size by the chosen one.

use eframe::egui::{
    Align2, CornerRadius, Painter, Rect, RectAlign, Response, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::screen::{self, Row};
use vs_core::{
    Country, Decimal, Link, Metric, Origin, Phrase, ScreenState, Source, Store, Symbol, is_english,
    phrase, tr, trf,
};

use super::find::{Entry, Turn};
use super::peers::{self, Group, Peers, Standing};
use crate::app::{Act, Cx, is_cut_off};
use crate::chart::past;
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, Grid, Note};
use crate::ui::spot;
use crate::ui::text;
use crate::ui::widgets::{Touch, focus_ring, skeleton, whole_on_hover};

#[derive(Default)]
pub struct State {
    /// The narrowest line of business until the user chooses another one.
    business: Option<String>,
    metric: Option<Metric>,
    /// What somebody looks for, which is like a click on it.
    wanted: Option<Metric>,
    peers: Peers,
}

impl State {
    /// For another stock. By what they are compared stays.
    pub fn start_over(&mut self) {
        self.business = None;
    }

    pub fn turn_to(&mut self, metric: Metric) {
        self.wanted = Some(metric);
    }

    /// Which of the lines of business is shown.
    fn at(&self) -> usize {
        let chosen = |group: &Group| Some(&group.name) == self.business.as_ref();
        self.peers.groups().iter().position(chosen).unwrap_or(0)
    }

    /// All that stands here, for who looks for something of it.
    pub fn entries(&self) -> Vec<Entry> {
        let start = Entry::start(TITLE.get(), spot::name(("label", TITLE.get())));
        let group = self.peers.groups().get(self.at());
        let standings = group.into_iter().flat_map(|group| &group.standings);
        let lines = standings.map(|s| {
            let id = spot::name(("standing", s.metric));
            let rank = s.own.map(|own| own.rank());
            Entry::line(s.metric.name(), TITLE.get(), rank, id).after(Turn::Metric(s.metric))
        });
        [start].into_iter().chain(lines).collect()
    }
}

const TITLE: Phrase = phrase("같은 업종과 비교", "Industry comparison");
/// Of a line of the table, and of the small words in it.
const ROW: f32 = 40.0;
const SMALL: f32 = 13.0;

pub fn show(ui: &mut Ui, cx: &mut Cx, grid: &Grid, state: &mut State, symbol: &Symbol) {
    let store = cx.store;
    let businesses = store.sectors.get(symbol).map_or(&[][..], |all| all);
    let peers = &mut state.peers;
    peers.update(symbol, businesses, &store.screening.rows);
    let at = state.at();
    let State {
        business,
        metric,
        wanted: looked_for,
        peers,
    } = state;
    let groups = peers.groups();
    let Some(group) = groups.get(at) else {
        return missing(ui, grid, store, symbol);
    };
    let known = metric.and_then(|metric| group.standing(metric));
    let Some(standing) = known.or(group.standings.first()) else {
        return;
    };
    page::columns(ui, grid, [2, 1], |[main, side]| {
        let wanted = head(main, groups, at, store.screening.origin == Origin::Sample);
        let other = table(main, group, standing.metric).or(looked_for.take());
        below(main, store, group);
        let now = 16 * at + standing.metric as usize;
        let next = 16 * wanted.unwrap_or(at) + other.unwrap_or(standing.metric) as usize;
        motion::swap(side, side.id().with("near"), [now, next], |ui| {
            near(ui, cx, symbol, group, standing);
        });
        if let Some(wanted) = wanted {
            *business = Some(groups[wanted].name.clone());
        }
        if other.is_some() {
            *metric = other;
        }
    });
}

// --- Where it stands --------------------------------------------------------------

/// The name of the part, and at the other end the line of business with a way to the others.
/// Returns which one was chosen.
fn head(ui: &mut Ui, groups: &[Group], at: usize, is_sample: bool) -> Option<usize> {
    let mut wanted = None;
    page::section_about(
        ui,
        &TITLE,
        tr!("최근 1년 실적", "Last 12 months' results"),
        is_sample,
        |ui| {
            let group = &groups[at];
            let count = companies(group.count);
            if groups.len() == 1 {
                business(ui, &group.name, &count, false);
                return;
            }
            let button = business(ui, &group.name, &count, true);
            menus::menu(
                &button,
                tr!("업종", "Industry"),
                RectAlign::BOTTOM_END,
                |ui| {
                    for (i, group) in groups.iter().enumerate() {
                        let note = companies(group.count);
                        if menus::choice(ui, &group.name, &note, i == at).clicked() && i != at {
                            wanted = Some(i);
                        }
                    }
                },
            );
        },
    );
    wanted
}

fn companies(count: usize) -> String {
    trf!("{count}곳", "{count} companies")
}

/// The name of a line of business and how many companies it has. With a sign if it opens the
/// others.
fn business(ui: &mut Ui, name: &str, count: &str, has_others: bool) -> Response {
    const AROUND: f32 = 10.0;
    const SIGN: f32 = 19.0;
    const MOST: f32 = 300.0;
    let count = text::line(ui, count, theme::regular(14.0));
    let sign = if has_others { SIGN } else { 0.0 };
    let name_text = text::elided(ui, name, theme::semibold(14.0), MOST);
    let is_cut = name_text.elided;
    let inner = name_text.size().x + 6.0 + count.size().x + sign;
    let around = if has_others { AROUND } else { 0.0 };
    let (sense, height) = match has_others {
        true => (Sense::click(), 30.0),
        false => (Sense::hover(), 20.0),
    };
    let size = vec2(inner + around, height);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let spoken = format!("{name} {}", count.text());
    response.widget_info(|| match has_others {
        true => WidgetInfo::labeled(
            WidgetType::Button,
            true,
            trf!(
                "업종 고르기, 지금 {spoken}",
                "Choose an industry, now {spoken}"
            ),
        ),
        false => WidgetInfo::labeled(WidgetType::Label, true, &spoken),
    });
    let touch = Touch::of(ui, &response);
    let lit = rect.with_max_x(rect.right() + around);
    let round = lit.height() / 2.0;
    if has_others {
        let fill = touch.veil();
        ui.painter()
            .rect_filled(lit, CornerRadius::from(round), fill);
    }
    let left = Align2::LEFT_CENTER;
    let at = pos2(rect.left() + around, rect.center().y);
    let end = text::put(ui.painter(), at, left, name_text, theme::text());
    let at = pos2(end.right() + 6.0, at.y);
    let end = text::put(ui.painter(), at, left, count, theme::muted());
    if has_others {
        let at = pos2(end.right() + 12.0, at.y);
        paint_icon(ui.painter(), at, 12.0, Icon::Choose, theme::muted());
        focus_ring(ui, &response, lit.shrink(2.0), round - 2.0);
    }
    whole_on_hover(response, is_cut, name)
}

/// How much longer names in English are.
const LONGER: f32 = 22.0;

/// The places of the columns, from the left end of a row.
struct Columns {
    /// Where the values of the stock end.
    own: f32,
    /// Where the line from the lowest to the highest one begins and ends.
    line: [f32; 2],
    /// Where the values of the middle end.
    middle: f32,
    end: f32,
}

impl Columns {
    fn of(width: f32) -> Self {
        // Longer lines would only be harder to follow.
        let end = width.min(820.0);
        let more = if is_english() { LONGER } else { 0.0 };
        Self {
            own: 188.0 + more,
            line: [214.0 + more, end - 236.0],
            middle: end - 148.0,
            end,
        }
    }
}

/// How it compares with the middle of all, in a sentence and figure by figure. Returns another
/// figure that was chosen.
fn table(ui: &mut Ui, group: &Group, chosen: Metric) -> Option<Metric> {
    if let Some(words) = group.words() {
        let width = ui.available_width();
        let galley = text::prose(ui, &words, theme::semibold(18.0), width);
        let size = vec2(width, galley.size().y);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &words));
        ui.painter().galley(rect.min, galley, theme::text());
        ui.add_space(14.0);
    }
    let columns = Columns::of(ui.available_width());
    let (low, high): (Vec<&Standing>, Vec<&Standing>) = group
        .standings
        .iter()
        .partition(|s| s.metric.is_better_low());
    let mut wanted = None;
    let mut is_first = true;
    for (all, is_low) in [(high, false), (low, true)] {
        if all.is_empty() {
            continue;
        }
        if !is_first {
            ui.add_space(10.0);
        }
        heading(ui, &columns, is_low, is_first);
        is_first = false;
        for standing in all {
            if row(ui, group, standing, &columns, standing.metric == chosen) {
                wanted = Some(standing.metric);
            }
        }
    }
    wanted
}

/// What the columns are, and above the lines the end that people usually look for.
fn heading(ui: &mut Ui, columns: &Columns, is_low: bool, has_names: bool) {
    let size = vec2(ui.available_width(), 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let title = match is_low {
        true => tr!("보통 낮을수록 좋게 봅니다", "Lower is usually better"),
        false => tr!("보통 높을수록 좋게 봅니다", "Higher is usually better"),
    };
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title));
    let y = rect.center().y;
    let [start, end] = columns.line.map(|x| rect.left() + x);
    let (x, icon, way, anchor) = match is_low {
        true => (start + 4.0, Icon::Back, 1.0, Align2::LEFT_CENTER),
        false => (end - 4.0, Icon::Forward, -1.0, Align2::RIGHT_CENTER),
    };
    let font = || theme::regular(SMALL);
    paint_icon(ui.painter(), pos2(x, y), 10.0, icon, theme::muted());
    let at = pos2(x + 10.0 * way, y);
    text::paint(ui, at, anchor, title, font(), theme::muted());
    if !has_names {
        return;
    }
    for (x, name) in [
        (columns.own, tr!("이 회사", "Company")),
        (columns.middle, tr!("업종 중간", "Median")),
    ] {
        let at = pos2(rect.left() + x, y);
        text::paint(ui, at, Align2::RIGHT_CENTER, name, font(), theme::muted());
    }
}

/// A figure of the stock, its place from the lowest to the highest of all, and the middle.
fn row(ui: &mut Ui, group: &Group, s: &Standing, columns: &Columns, is_chosen: bool) -> bool {
    let own = match s.own {
        Some(own) => write(s.metric, own.value),
        None if s.metric == Metric::Per && is_own_loss(group) => tr!("적자", "Loss").into(),
        None => format::UNKNOWN.into(),
    };
    let middle = write(s.metric, s.middle);
    // Where some of them don't tell it, there are fewer to compare with.
    let rank = s.own.map(|own| match s.count == group.count {
        true => own.rank(),
        false => trf!(
            "{count}곳 중 {rank}",
            "{rank} of {count}",
            count = s.count,
            rank = own.rank()
        ),
    });
    let spoken = {
        let own = match own.as_str() {
            format::UNKNOWN => tr!("알 수 없음", "unknown"),
            own => own,
        };
        let rank = rank
            .as_deref()
            .map_or(String::new(), |rank| format!(", {rank}"));
        trf!(
            "{} {own}{rank}, 업종 중간 {middle}",
            "{} {own}{rank}, industry median {middle}",
            s.metric.name()
        )
    };
    let id = ("standing", s.metric);
    let response = page::choice_row(ui, id, ROW, &spoken, is_chosen, |ui, rect, on| {
        let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
        let y = rect.center().y;
        let x = |x: f32| rect.left() + x;
        let room = if is_english() { 110.0 + LONGER } else { 110.0 };
        let name = s.metric.name();
        let (name, _) = text::paint_choice(ui, rect.left_center(), room, name, 15.0, on);
        let at = pos2(x(columns.own), y);
        let room = at.x - name.right() - 8.0;
        let galley = text::fitted_number(ui, &own, theme::semibold, 15.5, 10.0, room);
        text::put(ui.painter(), at, right, galley, color_of(&own));
        let [start, end] = columns.line.map(x);
        let line = Rect::from_x_y_ranges(start..=end, y - 1.5..=y + 1.5);
        let place = s.own.map(|own| {
            let id = ui.id().with(("place", s.metric));
            f64::from(motion::follow(ui.ctx(), id, own.place, Spring::SMOOTH))
        });
        past::place(ui.painter(), line, [0.0, 0.5, 1.0], place);
        let font = theme::regular(14.0);
        text::paint_number(
            ui,
            pos2(x(columns.middle), y),
            right,
            &middle,
            font,
            theme::muted(),
        );
        if let Some(rank) = &rank {
            let at = pos2(x(columns.middle) + 24.0, y);
            let room = rect.right() - at.x;
            let galley = text::fitted_number(ui, rank, theme::regular, 14.0, 11.0, room);
            text::put(ui.painter(), at, left, galley, theme::text());
        }
    });
    response.clicked()
}

fn is_own_loss(group: &Group) -> bool {
    group.own.as_ref().is_some_and(peers::is_loss)
}

fn color_of(text: &str) -> eframe::egui::Color32 {
    match text {
        format::UNKNOWN => theme::muted(),
        _ => theme::text(),
    }
}

fn write(metric: Metric, value: f64) -> String {
    let Some(value) = Decimal::from_f64_retain(value) else {
        return format::UNKNOWN.into();
    };
    match metric.unit() {
        // Nothing at all is no small amount.
        screen::Unit::Percent if value.is_zero() => "0%".into(),
        screen::Unit::Won => format::amount(Country::Kr.currency(), value),
        screen::Unit::Times => format::times(value),
        screen::Unit::Percent => match metric {
            Metric::DividendYield | Metric::CashYield => format::percent_fine(value),
            Metric::RevenueGrowth | Metric::IncomeGrowth | Metric::LongGrowth => {
                format::growth(value)
            }
            _ => format::percent(value),
        },
    }
}

/// What the comparison is made from, and how much of it is still missing.
fn below(ui: &mut Ui, store: &Store, group: &Group) {
    let mut words = tr!(
        "모든 회사의 최근 1년 실적을 같은 방법으로 계산한 값입니다.",
        "All companies are calculated in the same way from their results of the last 12 months."
    )
    .to_owned();
    if group.all > group.count {
        words += &trf!(
            " 이 업종의 {}종목 가운데 실적을 아는 {}곳을 견줍니다.",
            " Of the {} stocks in this industry, the {} with known results are compared.",
            group.all,
            group.count
        );
    }
    if let ScreenState::Loading(share) = &store.screening.state {
        words += &trf!(
            " 다른 회사의 실적을 더 모으고 있습니다({}).",
            " Results of more companies are still being collected ({}).",
            percent(*share)
        );
    }
    ui.add_space(14.0);
    text::paragraph(ui, &words, 13.5, theme::muted());
}

fn percent(share: f32) -> String {
    format!("{:.0}%", 100.0 * share.clamp(0.0, 1.0))
}

// --- Who is near ------------------------------------------------------------------

/// Where zero, the largest value and the middle of the business are on a line.
struct Scale {
    low: f64,
    high: f64,
    middle: f64,
}

impl Scale {
    /// One that is far beyond all others doesn't make them too small to see.
    fn of(values: impl Iterator<Item = f64>, middle: f64) -> Self {
        const FAR: f64 = 2.5;
        let mut values: Vec<f64> = values.chain([middle]).collect();
        values.sort_by(|a, b| b.total_cmp(a));
        let high = match values.as_slice() {
            [first, second, ..] if *second > 0.0 => first.min(FAR * second),
            [first, ..] => first.max(0.0),
            [] => 0.0,
        };
        let low = values.last().map_or(0.0, |low| low.min(0.0));
        // A deep loss gets half of it at most.
        let low = if high > 0.0 { low.max(-high) } else { low };
        Self { low, high, middle }
    }

    /// From 0 to 1, and a little more for what is beyond.
    fn share(&self, value: f64) -> f32 {
        let range = (self.high - self.low).max(f64::MIN_POSITIVE);
        ((value - self.low) / range) as f32
    }
}

/// The stock and others of about its size, each with the chosen figure. They lead to their pages.
fn near(ui: &mut Ui, cx: &mut Cx, symbol: &Symbol, group: &Group, standing: &Standing) {
    const HEIGHT: f32 = 46.0;
    let metric = standing.metric;
    page::section_about(
        ui,
        metric.name(),
        tr!("규모가 비슷한 회사", "Companies of similar size"),
        false,
        |_| {},
    );
    text::paragraph(ui, metric.about(), 13.5, theme::muted());
    ui.add_space(12.0);
    let values = group.near.iter().filter_map(|row| row.values.get(metric));
    let scale = Scale::of(values, standing.middle);
    for rival in &group.near {
        let is_own = rival.symbol == *symbol;
        let value = rival.values.get(metric);
        let text = match value {
            Some(value) => write(metric, value),
            None if metric == Metric::Per && peers::is_loss(rival) => tr!("적자", "Loss").into(),
            None => format::UNKNOWN.into(),
        };
        let spoken = match text.as_str() {
            format::UNKNOWN => tr!("알 수 없음", "unknown"),
            text => text,
        };
        let name = format!("{} {spoken}", rival.name);
        let paint = |ui: &mut Ui, rect: Rect| {
            one(ui, rect, rival, is_own, &text, value, &scale);
        };
        if is_own {
            let size = vec2(ui.available_width(), HEIGHT);
            let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &name));
            paint(ui, rect);
            continue;
        }
        let id = ("near", &rival.symbol);
        let name = trf!("{name}, 종목 화면 열기", "{name}, open stock page");
        if page::row(ui, id, HEIGHT, &name, |ui, rect, _| paint(ui, rect)).clicked() {
            cx.act(Act::Open(rival.symbol.clone()));
        }
    }
    legend(ui, &write(metric, standing.middle));
}

fn one(
    ui: &Ui,
    rect: Rect,
    rival: &Row,
    is_own: bool,
    text: &str,
    value: Option<f64>,
    scale: &Scale,
) {
    let y = rect.top() + 15.0;
    let font = match is_own {
        true => theme::semibold(14.5),
        false => theme::regular(14.5),
    };
    let number = text::number(ui, text, theme::semibold(14.5));
    let room = rect.width() - number.size().x - 16.0;
    let at = pos2(rect.left(), y);
    text::paint_elided(ui, at, room, &rival.name, font, theme::text());
    let at = pos2(rect.right(), y);
    text::put(
        ui.painter(),
        at,
        Align2::RIGHT_CENTER,
        number,
        color_of(text),
    );
    let track = Rect::from_min_size(
        pos2(rect.left(), rect.top() + 29.0),
        vec2(rect.width(), 5.0),
    );
    bar(ui.painter(), track, value, scale, is_own);
    tick(ui.painter(), track, scale.share(scale.middle));
}

/// A value from zero on. A loss goes the other way and is hollow, as everywhere.
fn bar(painter: &Painter, track: Rect, value: Option<f64>, scale: &Scale, is_own: bool) {
    let round = CornerRadius::from(track.height() / 2.0);
    painter.rect_filled(track, round, theme::track());
    let Some(value) = value else { return };
    let x = |share: f32| track.left() + share.clamp(0.0, 1.0) * track.width();
    let (zero, end) = (x(scale.share(0.0)), x(scale.share(value)));
    let color = match is_own {
        true => theme::text(),
        false => theme::data(),
    };
    let bar = track.with_min_x(zero.min(end)).with_max_x(zero.max(end));
    if bar.width() < 1.0 {
        return;
    }
    if value < 0.0 {
        painter.rect_stroke(bar, round, Stroke::new(1.2, color), StrokeKind::Inside);
        return;
    }
    painter.rect_filled(bar, round, color);
    // The rest of it isn't there.
    if scale.share(value) > 1.01 {
        let gap = Rect::from_center_size(
            pos2(track.right() - 12.0, track.center().y),
            vec2(4.0, track.height() + 1.0),
        );
        painter.rect_filled(gap, 0.0, theme::canvas()[1]);
    }
}

/// The middle of the business.
fn tick(painter: &Painter, track: Rect, share: f32) {
    let x = track.left() + share.clamp(0.0, 1.0) * track.width();
    let tick = Rect::from_center_size(pos2(x, track.center().y), vec2(1.5, 13.0));
    painter.rect_filled(tick, 0.0, theme::text());
}

fn legend(ui: &mut Ui, middle: &str) {
    let size = vec2(ui.available_width(), 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let words = trf!("업종 중간 {middle}", "Industry median {middle}");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &words));
    let at = rect.left_center() + vec2(1.0, 2.0);
    let tick = Rect::from_center_size(at, vec2(1.5, 13.0));
    ui.painter().rect_filled(tick, 0.0, theme::text());
    let at = at + vec2(9.0, 0.0);
    let font = theme::regular(SMALL);
    text::paint_number(ui, at, Align2::LEFT_CENTER, &words, font, theme::muted());
}

// --- While there is nothing to compare with ---------------------------------------

/// What is still on its way, or why nothing is.
fn missing(ui: &mut Ui, grid: &Grid, store: &Store, symbol: &Symbol) {
    page::section(ui, &TITLE, |_| {});
    let is_connecting = store.link(Source::Toss) == &Link::Connecting;
    let businesses = store.sectors.get(symbol);
    if businesses.is_none_or(Vec::is_empty) {
        if is_cut_off(store) {
            let why = tr!(
                "토스증권에 연결하지 못해 어느 업종인지 알 수 없습니다.",
                "Not connected to Toss Securities, so the industry is unknown."
            );
            page::empty(ui, why, None);
        } else if businesses.is_none() || is_connecting {
            waiting(
                ui,
                grid,
                tr!("어느 업종인지 찾고 있습니다.", "Looking up the industry."),
            );
        } else {
            page::empty(
                ui,
                tr!(
                    "토스증권에 이 종목의 업종 정보가 없습니다.",
                    "Toss Securities has no industry for this stock."
                ),
                None,
            );
        }
        return;
    }
    let screening = &store.screening;
    match &screening.state {
        ScreenState::Failed(why) => page::note(ui, why, Note::Problem),
        ScreenState::Idle if is_cut_off(store) => {
            let why = tr!(
                "토스증권에 연결하지 못해 다른 회사의 실적을 모으지 못했습니다.",
                "Not connected to Toss Securities, so the results of other companies couldn't be collected."
            );
            page::empty(ui, why, None);
        }
        ScreenState::Idle => waiting(
            ui,
            grid,
            tr!(
                "같은 업종 회사의 실적을 모으고 있습니다.",
                "Collecting the results of companies in this industry."
            ),
        ),
        ScreenState::Loading(share) => {
            let words = trf!(
                "같은 업종 회사의 실적을 모으고 있습니다. 처음에는 1분쯤 걸립니다. {}",
                "Collecting the results of companies in this industry. The first time takes about a minute. {}",
                percent(*share)
            );
            waiting(ui, grid, &words);
        }
        ScreenState::Ready => {
            let least = peers::FEWEST;
            let words = trf!(
                "실적을 아는 같은 업종 회사가 {least}곳보다 적어 견줄 수 없습니다.",
                "Fewer than {least} companies in this industry have known results, so there is nothing to compare with."
            );
            page::empty(ui, &words, None);
            for note in about(&screening.notes, symbol.country()) {
                ui.add_space(10.0);
                page::note(ui, note, Note::Hint);
            }
        }
    }
}

/// Those that may be the reason. They are about the companies of one country.
fn about(notes: &[String], country: Country) -> impl Iterator<Item = &String> {
    let other = match country {
        Country::Kr => [tr!("미국", "US "), "SEC"],
        Country::Us => [tr!("국내", "Korea"), "DART"],
    };
    let is_other = move |note: &String| other.iter().any(|word| note.contains(word));
    notes.iter().filter(move |note| !is_other(note))
}

/// The lines of the table before there is anything in them.
fn waiting(ui: &mut Ui, grid: &Grid, words: &str) {
    const ROWS: usize = 5;
    page::empty(ui, words, None);
    ui.add_space(10.0);
    page::columns(ui, grid, [2, 1], |[main, side]| {
        let columns = Columns::of(main.available_width());
        for i in 0..ROWS {
            let size = vec2(main.available_width(), ROW);
            let (rect, _) = main.allocate_exact_size(size, Sense::hover());
            let wide = 58.0 + ((i * 23) % 34) as f32;
            skeleton(main, rect.left_center(), wide, 12.0);
            let [start, end] = columns.line;
            let at = rect.left_center() + vec2(start, 0.0);
            skeleton(main, at, end - start, 5.0);
            let at = rect.left_center() + vec2(columns.end - 90.0, 0.0);
            skeleton(main, at, 90.0, 12.0);
        }
        for i in 0..ROWS {
            let size = vec2(side.available_width(), ROW);
            let (rect, _) = side.allocate_exact_size(size, Sense::hover());
            let share = 0.5 + 0.1 * ((i * 3) % 5) as f32;
            skeleton(side, rect.left_center(), share * rect.width(), 12.0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_far_beyond_the_others_doesnt_hide_them() {
        let scale = Scale::of([50.0, 1.2, 1.0].into_iter(), 1.1);
        assert!((scale.share(1.2) - 0.4).abs() < 1e-6);
        assert!(scale.share(50.0) > 1.01);
        // Of two that are about as large, both are there as a whole.
        let scale = Scale::of([50.0, 40.0, 1.0].into_iter(), 1.1);
        assert_eq!(scale.share(50.0), 1.0);
    }

    #[test]
    fn a_deep_loss_takes_half_of_the_line_at_most() {
        let scale = Scale::of([0.2, 0.1, -9.0].into_iter(), 0.1);
        assert_eq!((scale.share(0.0), scale.share(0.2)), (0.5, 1.0));
        // Where all have one, the largest of them takes it all.
        let scale = Scale::of([-1.0, -2.0].into_iter(), -1.5);
        assert_eq!((scale.share(-2.0), scale.share(0.0)), (0.0, 1.0));
    }

    #[test]
    fn what_no_number_can_hold_is_unknown() {
        assert_eq!(write(Metric::Per, 20.884), "20.88배");
        assert_eq!(write(Metric::DividendYield, 0.0134), "1.34%");
        assert_eq!(write(Metric::RevenueGrowth, -0.053), "−5.3%");
        assert_eq!(write(Metric::RevenueGrowth, 0.0), "0%");
        for value in [1e300, f64::NAN, f64::INFINITY] {
            assert_eq!(write(Metric::Roe, value), format::UNKNOWN);
        }
    }
}
