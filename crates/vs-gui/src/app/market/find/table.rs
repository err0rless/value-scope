//! All stocks that meet the conditions, in the order of one of their figures. The heads stay
//! where they are, and only the rows that can be seen are laid out: there may be thousands.

use std::collections::HashMap;

use eframe::egui::style::ScrollAnimation;
use eframe::egui::{
    Align2, CursorIcon, Id, Key, Pos2, Rangef, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{Command, Country, Metric, Row, ScreenState, Symbol, Unit, is_english, tr, trf};

use super::{Condition, Wanted, count_of};
use crate::app::{Act, Cx};
use crate::format::{self, metric};
use crate::theme;
use crate::ui::icons::paint_arrow;
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page;
use crate::ui::text;
use crate::ui::widgets::{Emphasis, Touch, arrows, focus_ring, skeleton, star_button};

const ROW: f32 = 40.0;
/// Of the names and the numbers, and of the heads above them.
const SIZE: f32 = 15.0;
const HEAD: f32 = 13.5;

#[derive(Default)]
pub(super) struct State {
    /// The stock that the arrow keys go on from.
    at: Option<Symbol>,
    /// Where they lead to. It may take a few frames until its row is there, and nothing else can
    /// have the focus.
    next: Option<Symbol>,
    /// How high those rows stood that could be seen in the last frame.
    places: HashMap<Symbol, f32>,
}

/// A figure, and where its numbers end.
struct Column {
    metric: Metric,
    right: f32,
    width: f32,
}

/// Where everything stands.
struct Table {
    name: Rangef,
    /// The right end of the prices.
    price: f32,
    columns: Vec<Column>,
}

/// What an arrow takes in front of a head.
const ARROW: f32 = 13.0;
const PRICE: f32 = 98.0;

impl Table {
    /// The figures of the conditions come first, and then those that are useful with any. There
    /// are as many as there is room for, and always the one that decides the order.
    fn of(ui: &Ui, place: Rangef, wanted: &Wanted) -> Self {
        use Metric::*;
        const USUAL: [Metric; 7] = [
            Per,
            Pbr,
            Roe,
            RevenueGrowth,
            OperatingMargin,
            DividendYield,
            DebtRatio,
        ];
        /// With the star at its end. In the least window there is just room for the size and
        /// three other figures, which is as many as the ready-made conditions ask for.
        const NAME: f32 = 206.0;
        /// What is between two numbers. In front of an arrow it may be half of that.
        const SPACE: f32 = 16.0;
        let wide = |metric: Metric| {
            let head = text::line(ui, short(metric), theme::regular(HEAD));
            let value = if metric == MarketCap { 96.0 } else { 62.0 };
            let head = head.size().x + ARROW + SPACE / 2.0;
            head.max(value + SPACE).ceil()
        };
        let own = wanted.lines.iter().filter_map(|line| match line {
            Condition::Limits(metric) => Some(*metric),
            Condition::Turned => None,
        });
        let mut room = place.span() - NAME - PRICE - wide(MarketCap);
        let mut metrics = vec![(MarketCap, wide(MarketCap))];
        for metric in own.chain(USUAL).chain(Metric::ALL) {
            if metrics.iter().any(|(known, _)| *known == metric) {
                continue;
            }
            let width = wide(metric);
            if width > room {
                break;
            }
            room -= width;
            metrics.push((metric, width));
        }
        if metrics.iter().all(|(known, _)| *known != wanted.by) {
            let width = wide(wanted.by);
            while room < width && metrics.len() > 1 {
                room += metrics.pop().map_or(0.0, |(_, width)| width);
            }
            room -= width;
            metrics.push((wanted.by, width));
        }
        let name = Rangef::new(place.min, place.min + NAME + room);
        let price = name.max + PRICE;
        let mut right = price;
        let columns = metrics.into_iter().map(|(metric, width)| {
            right += width;
            Column {
                metric,
                right,
                width,
            }
        });
        Self {
            name,
            price,
            columns: columns.collect(),
        }
    }

    fn has(&self, metric: Metric) -> bool {
        self.columns.iter().any(|column| column.metric == metric)
    }
}

/// A name that isn't much wider than the numbers below it.
fn short(metric: Metric) -> &'static str {
    match metric {
        Metric::RevenueGrowth => tr!("매출 성장", "Rev. growth"),
        Metric::IncomeGrowth => tr!("순이익 성장", "NI growth"),
        Metric::LongGrowth => tr!("3년 성장", "3Y growth"),
        Metric::OperatingMargin if is_english() => "Op. margin",
        Metric::DividendYield if is_english() => "Div. yield",
        Metric::DebtRatio if is_english() => "Liab./equity",
        other => other.name(),
    }
}

/// What comes first then.
fn way(metric: Metric, is_rising: bool) -> &'static str {
    match (metric.unit(), is_rising) {
        (Unit::Won, true) => tr!("작은 순", "smallest first"),
        (Unit::Won, false) => tr!("큰 순", "largest first"),
        (_, true) => tr!("낮은 순", "lowest first"),
        (_, false) => tr!("높은 순", "highest first"),
    }
}

/// A click on the head of a figure sorts by it, and another one turns the order around.
pub(super) fn heads(ui: &mut Ui, state: &mut super::State) {
    const HEIGHT: f32 = 30.0;
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if state.found.list.is_empty() {
        return;
    }
    let table = Table::of(ui, rect.x_range(), &state.wanted);
    let (y, font) = (rect.center().y, theme::regular(HEAD));
    for (x, anchor, name) in [
        (table.name.min, Align2::LEFT_CENTER, tr!("종목", "Stock")),
        (table.price, Align2::RIGHT_CENTER, tr!("현재가", "Price")),
    ] {
        text::paint(ui, pos2(x, y), anchor, name, font.clone(), theme::muted());
    }
    for column in &table.columns {
        let metric = column.metric;
        let left = column.right - column.width;
        let place = Rect::from_x_y_ranges(left + 8.0..=column.right + 8.0, rect.y_range());
        let response = ui.interact(place, ui.id().with(("head", metric)), Sense::click());
        let wanted = &state.wanted;
        let is_chosen = wanted.by == metric;
        let is_rising = match is_chosen {
            true => wanted.is_rising,
            false => wanted.next_way(metric),
        };
        response.widget_info(|| {
            let name = format!("{} {}", metric.name(), way(metric, is_rising));
            WidgetInfo::selected(WidgetType::RadioButton, true, is_chosen, name)
        });
        let touch = Touch::of(ui, &response);
        let on = motion::on(ui.ctx(), response.id, is_chosen, Spring::QUICK);
        let color = theme::muted().lerp_to_gamma(theme::text(), touch.hover.max(on));
        let at = pos2(column.right, y);
        let right = Align2::RIGHT_CENTER;
        let name = text::paint(ui, at, right, short(metric), font.clone(), color);
        if on > 0.0 {
            let at = pos2(name.left() - ARROW + 4.0, y);
            let color = theme::text().gamma_multiply(on);
            paint_arrow(ui.painter(), at, 7.5, is_rising, color);
        }
        let ring = place.shrink2(vec2(0.0, 3.0));
        focus_ring(ui, &response, ring, ring.height() / 2.0);
        menus::explain(&response, 300.0, |ui| {
            text::title(ui, metric.name());
            text::paragraph(ui, metric.about(), 14.0, theme::text());
        });
        if response.clicked() {
            state.change(ui.ctx(), |now| now.sort(metric));
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut super::State, has_changed: bool) {
    if state.found.rows.is_empty() {
        return waiting(ui, cx, state);
    }
    if state.found.list.is_empty() {
        return nothing(ui, cx, state);
    }
    let has_moved = has_changed && state.is_there;
    let super::State {
        found,
        wanted,
        table: own,
        ..
    } = state;
    let count = found.list.len();
    let row_of = |i: usize| &found.rows[found.list[i]];
    let place = ui.max_rect().x_range();
    let table = Table::of(ui, place, wanted);
    let top = ui.cursor().top();
    let near = page::near(ui, count, ROW);
    let find = |symbol: &Option<Symbol>| {
        let symbol = symbol.as_ref()?;
        near.clone().find(|i| row_of(*i).symbol == *symbol)
    };
    if has_changed {
        own.next = None;
    }
    let has_arrived = find(&own.next).is_some();
    if has_arrived {
        own.at = own.next.take();
    }
    // Tab stops where the arrow keys have been, or else at the first one that can be seen.
    let hidden = ((ui.clip_rect().top() - top) / ROW).ceil().max(0.0);
    let stop = find(&own.at).unwrap_or((hidden as usize).min(count - 1));
    let id = ui.id().with(&row_of(stop).symbol);
    if has_arrived {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let steps = steps(ui, id, count);
    if steps != 0.0 {
        let next = (stop as f32 + steps).clamp(0.0, (count - 1) as f32) as usize;
        own.next = Some(row_of(next).symbol.clone());
        let y = top + next as f32 * ROW;
        let around = Rect::from_x_y_ranges(place, y - 2.0 * ROW..=y + 3.0 * ROW);
        ui.scroll_to_rect_animation(around, None, ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
    let window = ui.clip_rect().y_range();
    let seen = near.filter_map(|i| {
        let y = top + i as f32 * ROW;
        let is_seen = y + ROW > window.min && y < window.max;
        is_seen.then(|| (row_of(i).symbol.clone(), y))
    });
    let seen: HashMap<Symbol, f32> = seen.collect();
    let change = has_moved.then(|| {
        let is_held = ui.input(|i| i.pointer.any_down());
        Change::of(&own.places, &seen, is_held)
    });
    own.places = seen;
    page::rows(ui, count, ROW, |ui, i| {
        let row = row_of(i);
        let id = ui.id().with(&row.symbol);
        let change = change.as_ref().map(|change| change.to(&row.symbol));
        let (jump, less) = change.unwrap_or_default();
        let ctx = ui.ctx().clone();
        let way = motion::arrive(&ctx, id.with("way"), jump, Spring::SNAPPY);
        let less = motion::arrive(&ctx, id.with("less"), less, Spring::QUICK);
        let shown = (1.0 - less).clamp(0.0, 1.0);
        let is_clicked = motion::coming(ui, vec2(0.0, way), shown, |ui| {
            stock(ui, cx, &table, wanted, row, i == stop)
        });
        if is_clicked {
            own.at = Some(row.symbol.clone());
        }
    });
}

/// How the rows get to their places when others are found, or in another order.
struct Change {
    /// How far each one was from its new place, if it wasn't far.
    ways: HashMap<Symbol, f32>,
    /// Most of what can be seen is about where it was. So that goes over, and what is new comes
    /// in between. Otherwise all of it is replaced where it stands: rows that cross each other
    /// can't be read, and those that come from far away leave everything empty until then.
    goes_over: bool,
    /// What follows the finger is there at once, as it would flicker if it always came anew.
    is_held: bool,
}

impl Change {
    /// The places are those of the rows that could be seen, and of those that can be seen now.
    fn of(before: &HashMap<Symbol, f32>, now: &HashMap<Symbol, f32>, is_held: bool) -> Self {
        const FAR: f32 = 3.0 * ROW;
        let ways = now.iter().filter_map(|(symbol, y)| {
            let way = before.get(symbol)? - y;
            (way.abs() <= FAR).then(|| (symbol.clone(), way))
        });
        let ways: HashMap<Symbol, f32> = ways.collect();
        Self {
            goes_over: 2 * ways.len() >= now.len(),
            ways,
            is_held,
        }
    }

    /// How far a row jumps, and how much less of it is there at first.
    fn to(&self, symbol: &Symbol) -> (f32, f32) {
        /// Enough is left of everything that the table never looks empty.
        const LESS: f32 = 0.5;
        match self.ways.get(symbol) {
            Some(way) if self.goes_over => (*way, 0.0),
            None if self.goes_over => (0.0, 1.0),
            Some(0.0) => (0.0, 0.0),
            _ if self.is_held => (0.0, 0.0),
            _ => (0.0, LESS),
        }
    }
}

/// How many rows the keys go on, if the one with that id has the focus.
fn steps(ui: &Ui, id: Id, count: usize) -> f32 {
    if !ui.memory(|m| m.has_focus(id)) {
        return 0.0;
    }
    let page = (ui.clip_rect().height() / ROW).floor() - 3.0;
    let presses = |key| ui.input(|i| i.num_presses(key)) as f32;
    let pages = presses(Key::PageDown) - presses(Key::PageUp);
    let ends = presses(Key::End) - presses(Key::Home);
    let step = -arrows(ui, id, [false, true]).y;
    step + pages * page.max(1.0) + ends * count as f32
}

/// A stock. Returns whether it was opened.
fn stock(
    ui: &mut Ui,
    cx: &mut Cx,
    table: &Table,
    wanted: &Wanted,
    row: &Row,
    is_stop: bool,
) -> bool {
    let name = spoken(table, row);
    let has_focus = ui.memory(|m| m.has_focus(ui.id().with(&row.symbol)));
    let mut is_cut = false;
    let response = page::list_row(ui, &row.symbol, ROW, &name, is_stop, |ui, rect, touch| {
        is_cut = cells(ui, table, wanted, row, rect);
        let right = pos2(table.name.max, rect.center().y);
        let shown = if has_focus { 1.0 } else { touch.hover };
        star(ui, cx, row, right, is_stop, shown);
    });
    let hidden = wanted.filter.ranges.iter().map(|(metric, _)| *metric);
    let hidden: Vec<Metric> = hidden.filter(|metric| !table.has(*metric)).collect();
    if is_cut || !hidden.is_empty() {
        menus::explain(&response, 300.0, |ui| {
            text::title(ui, &format!("{} {}", row.name, row.symbol));
            for metric in hidden {
                let value = metric::value(metric, row.values.get(metric));
                page::fact(ui, metric.name(), &value, theme::text());
            }
        });
    }
    let is_clicked = response.clicked();
    if is_clicked {
        cx.act(Act::Open(row.symbol.clone()));
    }
    is_clicked
}

fn price(row: &Row) -> String {
    format::money(row.symbol.country().currency(), row.price)
}

fn spoken(table: &Table, row: &Row) -> String {
    let mut name = trf!("{}, 현재가 {}", "{}, price {}", row.name, price(row));
    for column in &table.columns {
        let metric = column.metric;
        let value = match row.values.get(metric) {
            None => tr!("알 수 없음", "unknown").into(),
            value => metric::value(metric, value),
        };
        name += &format!(", {} {value}", metric.name());
    }
    name
}

/// What the star takes at the end of the name.
const STAR: f32 = 40.0;

/// Returns whether there is no room for all of the name, or for the code behind it.
fn cells(ui: &mut Ui, table: &Table, wanted: &Wanted, row: &Row, rect: Rect) -> bool {
    const BETWEEN: f32 = 8.0;
    let y = rect.center().y;
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let code = text::line(ui, row.symbol.as_str(), theme::regular(13.0));
    let (at, font) = (pos2(table.name.min, y), theme::semibold(SIZE));
    let whole = table.name.span() - STAR;
    let room = whole - code.size().x - BETWEEN;
    // A name that is whole without the code tells more than both with a part of it.
    let width = text::line(ui, &row.name, font.clone()).size().x;
    let has_code = width <= room || width > whole;
    let room = if has_code { room } else { whole };
    let (name, is_cut) = text::paint_elided(ui, at, room, &row.name, font, theme::text());
    if has_code {
        let at = pos2(name.right() + BETWEEN, y);
        text::put(ui.painter(), at, left, code, theme::muted());
    }

    let room = PRICE - 10.0;
    let galley = text::fitted_number(ui, &price(row), theme::regular, SIZE, 10.0, room);
    let at = pos2(table.price, y);
    text::put(ui.painter(), at, right, galley, theme::text());
    for column in &table.columns {
        let at = pos2(column.right, y);
        let value = row.values.get(column.metric);
        let text = metric::value(column.metric, value);
        let font = match column.metric == wanted.by {
            true => theme::semibold,
            false => theme::regular,
        };
        let galley = text::fitted_number(ui, &text, font, SIZE, 10.0, column.width - 8.0);
        let color = match value {
            Some(_) => theme::text(),
            None => theme::muted(),
        };
        let place = text::put(ui.painter(), at, right, galley, color);
        if value.is_none() {
            let id = ui.id().with(("unknown", &row.symbol, column.metric));
            let place = place.expand2(vec2(12.0, 8.0));
            let response = ui.interact(place, id, Sense::hover());
            response.on_hover_text(unknown(row, column.metric));
        }
    }
    is_cut || !has_code
}

/// Why a figure isn't there.
fn unknown(row: &Row, metric: Metric) -> &'static str {
    let is_korean = row.symbol.country() == Country::Kr;
    match metric {
        _ if is_korean && !metric.is_korean() => tr!(
            "국내 기업에는 없는 자료입니다.",
            "Not available for Korean companies."
        ),
        Metric::Per => tr!(
            "적자이거나 아직 자료가 없습니다.",
            "A loss, or no data yet."
        ),
        Metric::IncomeGrowth => tr!(
            "그 전 1년이 적자였거나 아직 자료가 없습니다.",
            "A loss in the year before, or no data yet."
        ),
        _ => tr!("아직 자료가 없습니다.", "No data yet."),
    }
}

/// On the list of the user it can always be seen, and otherwise as far as somebody is there.
fn star(ui: &mut Ui, cx: &mut Cx, row: &Row, right: Pos2, is_stop: bool, shown: f32) {
    let is_watched = cx.store.watched.contains(&row.symbol);
    let id = ui.id().with(("star", &row.symbol));
    let is_clicked = page::at_end(ui, id, right, STAR - 6.0, |ui| {
        let star = ui.next_auto_id();
        let shown = match is_watched || ui.memory(|m| m.has_focus(star)) {
            true => 1.0,
            false => shown.clamp(0.0, 1.0),
        };
        // Tab finds it on its way back as well, before anything of it can be seen.
        if shown <= 0.0 && !is_stop {
            return false;
        }
        ui.multiply_opacity(shown);
        let name = &row.name;
        let label = match is_watched {
            true => trf!("{name} 관심 해제", "Remove {name} from watchlist"),
            false => trf!("{name} 관심 등록", "Add {name} to watchlist"),
        };
        star_button(ui, &label, is_watched, theme::muted()).clicked()
    });
    if is_clicked {
        cx.send(Command::Watch(row.symbol.clone(), !is_watched));
    }
}

/// Nothing is there yet, or nothing will be.
fn waiting(ui: &mut Ui, cx: &mut Cx, state: &mut super::State) {
    let screening = &cx.store.screening;
    let why = match &screening.state {
        ScreenState::Idle | ScreenState::Loading(_) => {
            let text = tr!(
                "하루에 한 번 모든 종목의 재무 정보를 모읍니다. 1분쯤 걸립니다.",
                "The financials of all stocks are collected once a day. This takes about a minute."
            );
            page::empty(ui, text, None);
            ui.add_space(8.0);
            lines(ui);
            return;
        }
        ScreenState::Failed(why) => why.as_str(),
        ScreenState::Ready => tr!(
            "재무 정보가 있는 종목이 없습니다.",
            "No stock has financials."
        ),
    };
    page::empty(ui, why, None);
    ui.add_space(12.0);
    state.retry(ui, cx, Emphasis::Normal);
}

/// Where the stocks will stand.
fn lines(ui: &mut Ui) {
    const COUNT: usize = 7;
    for i in 0..COUNT {
        let size = vec2(ui.available_width(), ROW);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        // Names are not as long as each other.
        let width = [132.0, 96.0, 158.0][i % 3];
        skeleton(ui, rect.left_center(), width, 13.0);
        for (end, width) in [(0.0, 62.0), (0.17, 54.0), (0.34, 76.0)] {
            let right = rect.right() - end * rect.width();
            skeleton(ui, pos2(right - width, rect.center().y), width, 13.0);
        }
    }
}

/// Why no stock meets all of it, and the way out that leaves most.
fn nothing(ui: &mut Ui, cx: &Cx, state: &mut super::State) {
    let (wanted, found) = (&state.wanted, &state.found);
    let country = wanted.filter.country;
    if found.is_unknown(country) {
        let name = match country {
            Some(Country::Kr) => tr!("국내", "Korean"),
            _ => tr!("미국", "US"),
        };
        let text = match cx.store.screening.state {
            ScreenState::Loading(_) => trf!(
                "{name} 종목의 재무 정보를 아직 모으고 있습니다.",
                "The financials of {name} stocks are still being collected."
            ),
            _ => trf!(
                "{name} 종목의 재무 정보는 아직 없습니다.",
                "There are no financials of {name} stocks yet."
            ),
        };
        if page::empty(ui, &text, Some(tr!("모든 나라 보기", "Show all countries"))) {
            state.change(ui.ctx(), |now| now.filter.country = None);
        }
        return;
    }
    if country == Some(Country::Kr)
        && found.elsewhere > 0
        && let Some(names) = super::foreign(&wanted.filter)
    {
        let count = count_of(found.elsewhere);
        let text = trf!(
            "{names} 국내 기업에는 없는 자료라 맞는 종목이 없습니다. \
             미국에는 조건에 맞는 종목이 {count} 있습니다.",
            "Nothing matches, as there is no data on {names} for Korean companies. \
             In the US, {count} match."
        );
        if page::empty(ui, &text, Some(tr!("미국 종목 보기", "Show US stocks"))) {
            state.change(ui.ctx(), |now| now.filter.country = Some(Country::Us));
        }
        return;
    }
    let ways = wanted.lines.iter().zip(&found.spreads);
    let best = ways.max_by_key(|(_, spread)| spread.without);
    let best = best.map(|(line, spread)| (*line, spread.without));
    if let Some((line, count)) = best.filter(|(_, count)| *count > 0) {
        let name = line.name();
        let count = count_of(count);
        let text = trf!(
            "모든 조건에 맞는 종목이 없습니다. {name} 조건을 빼면 {count}가 맞습니다.",
            "No stock matches all filters. Without {name}, {count} match."
        );
        if page::empty(
            ui,
            &text,
            Some(&trf!("{name} 조건 빼고 보기", "Show without {name}")),
        ) {
            state.change(ui.ctx(), |now| now.remove(line));
        }
        return;
    }
    let text = tr!(
        "모든 조건에 맞는 종목이 없고, 조건을 하나만 빼도 마찬가지입니다.",
        "No stock matches all filters, or all but one of them."
    );
    if page::empty(ui, text, Some(tr!("조건 모두 지우기", "Clear all filters"))) {
        state.want(ui.ctx(), Wanted::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of stocks with how many rows each is below the first one.
    fn places(rows: &[(&str, i32)]) -> HashMap<Symbol, f32> {
        let places = rows.iter();
        places
            .map(|(name, row)| (Symbol::new(*name), *row as f32 * ROW))
            .collect()
    }

    fn change(before: &[(&str, i32)], now: &[(&str, i32)], is_held: bool) -> Change {
        Change::of(&places(before), &places(now), is_held)
    }

    fn to(change: &Change, name: &str) -> (f32, f32) {
        change.to(&Symbol::new(name))
    }

    #[test]
    fn rows_go_over_if_most_of_them_stay_close() {
        let before = [("A", 0), ("B", 1), ("C", 2), ("D", 3)];
        // One is gone, and another one has come at the end.
        let now = [("A", 0), ("C", 1), ("D", 2), ("E", 3)];
        let change = change(&before, &now, false);
        assert_eq!(to(&change, "A"), (0.0, 0.0));
        assert_eq!(to(&change, "C"), (ROW, 0.0));
        assert_eq!(to(&change, "E"), (0.0, 1.0));
    }

    /// Rows that fly over each other can't be read, and what comes from far away leaves a hole.
    #[test]
    fn rows_in_another_order_are_replaced_where_they_stand() {
        let before = [("A", 0), ("B", 1), ("C", 2), ("D", 3), ("E", 4)];
        let now = [("A", 0), ("X", 1), ("Y", 2), ("Z", 3), ("B", 4)];
        for (is_held, less) in [(false, 0.5), (true, 0.0)] {
            let change = change(&before, &now, is_held);
            assert_eq!(to(&change, "A"), (0.0, 0.0));
            for name in ["X", "Y", "Z", "B"] {
                assert_eq!(to(&change, name), (0.0, less), "{name}");
            }
        }
    }
}
