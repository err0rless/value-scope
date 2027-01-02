//! The conditions. Each one shows how many stocks there are at every place of its slider, so
//! nobody has to guess where to put its ends. Below them is everything else to ask for.

use std::hash::Hash;

use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Id, Key, Layout, Rect, Sense, Ui, WidgetInfo,
    WidgetType, pos2, vec2,
};
use vs_core::{Country, Metric, MetricGroup, Range, is_english, tr, trf};

use super::{Condition, State, Wanted, scale, wish};
use crate::app::{Cx, ai};
use crate::format::metric;
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page;
use crate::ui::range::Slider;
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Emphasis, Field, Touch, focus_ring, icon_button, toggle, words, words_width,
};

/// Limits that somebody writes.
pub(super) struct Typing {
    metric: Metric,
    /// The least and the most, as they stand in their fields.
    texts: [String; 2],
    /// The field to write in first, until it has the focus.
    first: Option<usize>,
}

impl Typing {
    fn new(metric: Metric, range: Range) -> Self {
        let is_at_most = range.least.is_none() && range.most.is_some();
        Self {
            metric,
            texts: [range.least, range.most].map(|limit| metric::typed(metric, limit)),
            first: Some(usize::from(is_at_most)),
        }
    }

    /// What they say. Something that is no number counts as not there yet.
    fn range(&self) -> Range {
        let [least, most] = self.texts.each_ref();
        Range {
            least: metric::parse(self.metric, least),
            most: metric::parse(self.metric, most),
        }
    }
}

/// Whether the least is more than the most.
fn is_reversed(range: Range) -> bool {
    range.least.zip(range.most).is_some_and(|(a, b)| a > b)
}

/// Between two conditions.
const BETWEEN: f32 = 12.0;

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    head(ui, state);
    if ai::is_on(cx.store) {
        wish::show(ui, cx, &mut state.wish);
        ui.add_space(BETWEEN);
    }
    let mut unfolding = Unfolding {
        is_there: state.is_there,
        from: None,
    };
    // One of them may go while they are shown.
    for (i, line) in state.wanted.lines.clone().into_iter().enumerate() {
        unfolding.show(ui, line, |ui| {
            condition(ui, state, i, line);
            ui.add_space(BETWEEN);
        });
    }
    let ways = ways_back(state);
    if ways != [false; 2] {
        unfolding.show(ui, "start over", |ui| start_over(ui, state, ways));
    }
    unfolding.show(ui, "more", |ui| {
        more(ui, state);
        ui.add_space(18.0);
        let text = tr!(
            "숫자가 조건에 맞는 종목을 거를 뿐, 투자 의견이 아닙니다.",
            "This only filters stocks by their figures. It is not investment advice."
        );
        text::paragraph(ui, text, 13.0, theme::muted());
    });
}

/// Things below each other that go over to their places when another one comes or goes. Those
/// that come unfold from where the first of them will stand, so they push away what is below and
/// don't cross it.
struct Unfolding {
    /// What comes together with the page is at its place at once.
    is_there: bool,
    /// Where those begin that have come right before this one.
    from: Option<f32>,
}

impl Unfolding {
    fn show(&mut self, ui: &mut Ui, id: impl Hash, add: impl FnOnce(&mut Ui)) {
        let (ctx, id) = (ui.ctx().clone(), Id::new("conditions").with(id));
        let top = ui.cursor().top() - ui.min_rect().top();
        let frame = ctx.cumulative_frame_nr();
        let last = ctx.data_mut(|data| {
            let last = data.get_temp::<u64>(id);
            data.insert_temp(id, frame);
            last
        });
        let is_new = self.is_there && last.is_none_or(|last| last + 1 < frame);
        self.from = is_new.then(|| self.from.unwrap_or(top));
        let from = self.from.unwrap_or(top);
        let way = motion::follow_from(&ctx, id.with("top"), from, top, Spring::SNAPPY) - top;
        let start = if is_new { 0.0 } else { 1.0 };
        let shown = motion::follow_from(&ctx, id.with("shown"), start, 1.0, Spring::QUICK);
        // Hardly anything as long as several of them are at the same place.
        motion::coming(ui, vec2(0.0, way), shown * shown, add);
    }
}

/// The name of the column, and the country.
fn head(ui: &mut Ui, state: &mut State) {
    /// The ground of the chosen word is higher than the line.
    const BELOW: f32 = 4.0;
    let mut country = state.wanted.filter.country;
    page::section(ui, tr!("조건", "Filters"), |ui| {
        let choices = [
            Choice::new(None, tr!("전체", "All")).named(tr!("모든 나라", "All countries")),
            Choice::new(Some(Country::Us), tr!("미국", "US"))
                .named(tr!("미국 종목만", "US stocks only")),
            Choice::new(Some(Country::Kr), tr!("국내", "Korea"))
                .named(tr!("국내 종목만", "Korean stocks only")),
        ];
        let place = (ui.max_rect(), Align::Max);
        words(ui, "country", place, &mut country, &choices);
    });
    state.change(ui.ctx(), |now| now.filter.country = country);
    ui.add_space(BELOW);
}

/// The line with the name and the limits of a condition.
const LINE: f32 = 32.0;

fn condition(ui: &mut Ui, state: &mut State, i: usize, line: Condition) {
    let id = Id::new("condition").with(line);
    let size = vec2(ui.available_width(), LINE);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let y = rect.center().y;
    let name = line.name();
    let font = theme::semibold(15.0);
    let place = text::paint(
        ui,
        rect.left_center(),
        Align2::LEFT_CENTER,
        name,
        font,
        theme::text(),
    );
    let response = ui.interact(place, id.with("name"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, name));
    explain(&response, line);

    // What its limits are. The sign of the button ends where the slider does.
    let button = theme::CONTROL_HEIGHT - 2.0;
    let right = rect.right() + (button - 12.0) / 2.0;
    let free = Rect::from_x_y_ranges(place.right() + 12.0..=right - button - 2.0, rect.y_range());
    match line {
        Condition::Limits(metric) => limits(ui, state, metric, id, free),
        Condition::Turned => {
            let about = tr!("지난해 적자, 올해 흑자", "Loss last year, profit now");
            let font = theme::regular(14.0);
            let galley = text::elided(ui, about, font, free.width());
            let (at, right) = (free.right_center(), Align2::RIGHT_CENTER);
            text::put(ui.painter(), at, right, galley, theme::muted());
        }
    }
    let place = Align2::RIGHT_CENTER.anchor_size(pos2(right, y), vec2(button, button));
    let is_removed = inside(ui, id.with("remove"), place, Layout::default(), |ui| {
        icon_button(
            ui,
            Icon::Close,
            &trf!("{name} 조건 빼기", "Remove filter {name}"),
            true,
        )
        .clicked()
    });
    if let Condition::Limits(metric) = line {
        match state.typing.as_ref().is_some_and(|t| t.metric == metric) {
            true => fields(ui, state, id),
            false => slider(ui, state, i, metric, id),
        }
        if !metric.is_korean() && state.wanted.filter.country != Some(Country::Us) {
            ui.add_space(4.0);
            let text = match state.wanted.filter.range(metric).is_open() {
                true => tr!(
                    "미국 기업에만 있는 자료라 범위를 정하면 국내 기업은 빠집니다.",
                    "Only US companies have this figure. A range leaves out Korean ones."
                ),
                false => tr!(
                    "미국 기업에만 있는 자료라 국내 기업은 빠집니다.",
                    "Only US companies have this figure, so Korean ones are left out."
                ),
            };
            text::paragraph(ui, text, 13.0, theme::muted());
        }
    }
    if is_removed {
        state.change(ui.ctx(), |now| now.remove(line));
        state.typing = None;
    }
}

/// `12배 이하`. A click on it turns the slider into fields for exact numbers, and back.
fn limits(ui: &mut Ui, state: &mut State, metric: Metric, id: Id, free: Rect) {
    const PADDING: f32 = 10.0;
    const HEIGHT: f32 = 28.0;
    let range = state.wanted.filter.range(metric);
    let text = metric::range(metric, range);
    let font = theme::regular(14.5);
    let galley = text::elided(ui, &text, font, free.width() - 2.0 * PADDING);
    let size = vec2(galley.size().x + 2.0 * PADDING, HEIGHT);
    let place = Align2::RIGHT_CENTER.anchor_size(free.right_center(), size);
    let response = ui.interact(place, id.with("limits"), Sense::click());
    let is_open = state.typing.as_ref().is_some_and(|t| t.metric == metric);
    response.widget_info(|| {
        let name = trf!("{} 숫자로 적기, {text}", "Type {}, {text}", metric.name());
        WidgetInfo::selected(WidgetType::Button, true, is_open, name)
    });
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(HEIGHT / 2.0);
    let on = motion::on(ui.ctx(), id.with("typing"), is_open, Spring::QUICK);
    let fill = theme::well().lerp_to_gamma(touch.fill(), touch.hover.max(on));
    ui.painter().rect_filled(place, round, fill);
    let color = match range.is_open() {
        true => theme::muted(),
        false => theme::text(),
    };
    let at = place.center();
    text::put(ui.painter(), at, Align2::CENTER_CENTER, galley, color);
    focus_ring(ui, &response, place, HEIGHT / 2.0);
    if response.clicked() {
        match is_open {
            true => finish(ui, state),
            false => {
                finish(ui, state);
                state.typing = Some(Typing::new(metric, range));
            }
        }
    }
    response.on_hover_cursor(CursorIcon::PointingHand);
}

/// Two limits in the wrong order change places. Until then they have had no effect.
fn finish(ui: &Ui, state: &mut State) {
    let Some(typing) = state.typing.take() else {
        return;
    };
    let range = typing.range();
    if is_reversed(range) {
        let range = Range {
            least: range.most,
            most: range.least,
        };
        state.change(ui.ctx(), |now| now.filter.set(typing.metric, range));
    }
}

/// In the place of the slider, so nothing else moves.
fn fields(ui: &mut Ui, state: &mut State, id: Id) {
    const HEIGHT: f32 = 34.0;
    const ABOVE: f32 = 4.0;
    const GAP: f32 = 8.0;
    let Some(typing) = &mut state.typing else {
        return;
    };
    let size = vec2(ui.available_width(), Slider::HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (rect.width() - GAP) / 2.0;
    let metric = typing.metric;
    let before = typing.texts.clone();
    let ids = ["least", "most"].map(|end| id.with(end));
    for (i, name) in [tr!("최소", "Min"), tr!("최대", "Max")]
        .into_iter()
        .enumerate()
    {
        let left = rect.left() + i as f32 * (width + GAP);
        let corner = pos2(left, rect.top() + ABOVE);
        let place = Rect::from_min_size(corner, vec2(width, HEIGHT));
        let full_name = format!("{} {name}", metric.name());
        let field = Field {
            is_number: true,
            unit: metric::unit(metric),
            inset: [38.0, 11.0],
            height: HEIGHT,
            ..Field::new(&full_name, width)
        };
        let response = field.put(ui, ids[i], place, &mut typing.texts[i]);
        let at = place.left_center() + vec2(11.0, 0.0);
        let font = theme::regular(13.0);
        text::paint(ui, at, Align2::LEFT_CENTER, name, font, theme::muted());
        if typing.first == Some(i) {
            typing.first = None;
            response.request_focus();
            select_all(ui, ids[i], &typing.texts[i]);
        }
    }
    let range = typing.range();
    if typing.texts != before && !is_reversed(range) {
        state.change(ui.ctx(), |now| now.filter.set(metric, range));
    }
    // It is done when somebody goes on to something else.
    let has_focus = ids.iter().any(|id| ui.memory(|m| m.has_focus(*id)));
    let (is_down, by_key) = ui.input(|i| {
        let by_key = i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape);
        (i.pointer.any_down(), by_key)
    });
    if !has_focus && !is_down {
        finish(ui, state);
        if by_key {
            ui.memory_mut(|m| m.request_focus(id.with("limits")));
        }
    }
}

/// What is there is written over with the first key.
fn select_all(ui: &Ui, id: Id, text: &str) {
    use eframe::egui::text::{CCursor, CCursorRange};
    use eframe::egui::text_edit::TextEditState;
    let mut edit = TextEditState::load(ui.ctx(), id).unwrap_or_default();
    let end = CCursor::new(text.chars().count());
    let all = CCursorRange::two(CCursor::new(0), end);
    edit.cursor.set_char_range(Some(all));
    edit.store(ui.ctx(), id);
}

fn slider(ui: &mut Ui, state: &mut State, i: usize, metric: Metric, id: Id) {
    // One that has only just come isn't counted yet.
    let spread = state.found.spreads.get(i);
    let heights = spread.map_or(&[][..], |spread| &spread.heights);
    let slider = Slider {
        name: metric.name(),
        scale: scale(metric),
        range: state.wanted.filter.range(metric),
        write: &|value| metric::limit(metric, value),
        heights,
    };
    if let Some(range) = slider.show(ui, id.with("slider")) {
        state.change(ui.ctx(), |now| now.filter.set(metric, range));
    }
}

/// What it is, for those who don't know it yet.
fn explain(response: &eframe::egui::Response, line: Condition) {
    menus::explain(response, 300.0, |ui| {
        text::title(ui, line.name());
        text::paragraph(ui, line.about(), 14.0, theme::text());
    });
}

/// Whether there is a way back to all stocks, and to what somebody has put together before.
fn ways_back(state: &mut State) -> [bool; 2] {
    if state.before.as_ref() == Some(&state.wanted) {
        state.before = None;
    }
    let wanted = &state.wanted;
    let has_any = !wanted.lines.is_empty() || wanted.filter.country.is_some();
    [has_any, state.before.is_some()]
}

fn start_over(ui: &mut Ui, state: &mut State, [clears, returns]: [bool; 2]) {
    const HEIGHT: f32 = 30.0;
    /// Of a button, whose words begin where everything does.
    const PADDING: f32 = 16.0;
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let place = rect.with_min_x(rect.left() - PADDING);
    let layout = Layout::left_to_right(Align::Center);
    let clicked = inside(ui, "start over", place, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut quiet = |is_there: bool, text: &str| {
            let button = Button::new(text).emphasis(Emphasis::Quiet).small();
            is_there && button.show(ui).clicked()
        };
        [
            quiet(clears, tr!("모두 지우기", "Clear all")),
            quiet(returns, tr!("이전 조건으로", "Previous filters")),
        ]
    });
    ui.add_space(22.0);
    let next = match clicked {
        [true, _] => Some(Wanted::default()),
        [_, true] => state.before.take(),
        _ => None,
    };
    if let Some(next) = next {
        state.want(ui.ctx(), next);
    }
}

/// Every figure by what it is about. Those that are conditions stand out.
fn more(ui: &mut Ui, state: &mut State) {
    const ROW: f32 = 30.0;
    let group_room = if is_english() { 80.0 } else { 70.0 };
    const BETWEEN: f32 = 24.0;
    page::section(ui, tr!("조건 더하기", "Add filters"), |_| {});
    let whole = ui.available_width();
    for group in MetricGroup::ALL {
        let metrics = Metric::ALL.into_iter().filter(|m| m.group() == group);
        let mut lines: Vec<Condition> = metrics.map(Condition::Limits).collect();
        if group == MetricGroup::Profit {
            lines.push(Condition::Turned);
        }
        // Where each stands, by its line and the left end.
        let (mut row, mut left) = (0, group_room);
        let words: Vec<(Condition, usize, f32, f32)> = lines
            .into_iter()
            .map(|line| {
                let width = words_width(ui, &[Choice::new(line, line.name())]);
                if left > group_room && left + width > whole {
                    (row, left) = (row + 1, group_room);
                }
                let place = (line, row, left, width);
                left += width + BETWEEN;
                place
            })
            .collect();
        let size = vec2(whole, (row + 1) as f32 * ROW);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let at = pos2(rect.left(), rect.top() + ROW / 2.0);
        let (left, font) = (Align2::LEFT_CENTER, theme::regular(13.0));
        let name = match group {
            MetricGroup::Safety if is_english() => "Health",
            group => group.name(),
        };
        text::paint(ui, at, left, name, font, theme::muted());
        for (line, row, left, width) in words {
            let corner = rect.min + vec2(left, row as f32 * ROW);
            let word = Rect::from_min_size(corner, vec2(width, ROW));
            let name = trf!("{} 조건", "Filter {}", line.name());
            let choice = Choice::new(line, line.name()).named(&name);
            let is_on = state.wanted.lines.contains(&line);
            let id = Id::new("more").with(line);
            let response = toggle(ui, id, word, &choice, is_on);
            explain(&response, line);
            if response.clicked() {
                state.typing = None;
                state.change(ui.ctx(), |now| match is_on {
                    true => now.remove(line),
                    false => now.add(line),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_counts_as_soon_as_it_is_a_number() {
        let mut typing = Typing::new(Metric::Roe, Range::up_to(0.1));
        assert_eq!(typing.texts, ["", "10"]);
        // There is only a most, so that one is changed first.
        assert_eq!(typing.first, Some(1));
        assert_eq!(typing.range(), Range::up_to(0.1));
        for (text, least) in [("-", None), ("-5", Some(-0.05)), ("12.5%", Some(0.125))] {
            typing.texts[0] = text.into();
            assert_eq!(typing.range().least, least, "{text}");
        }
        assert!(is_reversed(typing.range()));
        typing.texts[1].clear();
        assert_eq!(typing.range(), Range::from(0.125));
        assert!(!is_reversed(typing.range()));
    }
}
