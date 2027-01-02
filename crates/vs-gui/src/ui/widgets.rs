//! Controls shared by all pages.

use std::f32::consts::PI;
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, CursorIcon, Event, EventFilter, FontId,
    Galley, Id, Key, Layout, Mesh, Painter, Pos2, Rect, Response, Sense, Shadow, Shape, Stroke,
    StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, WidgetType, emath::GuiRounding, layers::ShapeIdx,
    lerp, pos2, vec2,
};
use vs_core::{Decimal, tr};

use super::glass;
use super::icons::{Icon, paint_arrow, paint_eye, paint_icon, paint_turning};
use super::inside;
use super::motion::{self, Spring};
use super::text;
use super::wheels::Faces;
use crate::theme;

/// How far the pointer is with a control, 0 to 1 each.
#[derive(Clone, Copy, Default)]
pub struct Touch {
    pub hover: f32,
    pub press: f32,
}

impl Touch {
    pub fn of(ui: &Ui, response: &Response) -> Self {
        Self::when(ui, response, response.hovered())
    }

    /// The same for one that has other controls on it. The pointer is still with it when it is
    /// on one of those, but not when it only passes with something that it has taken elsewhere.
    pub fn around(ui: &Ui, response: &Response) -> Self {
        let passes = ui.ctx().dragged_id().is_some();
        let is_over = !passes && ui.rect_contains_pointer(response.rect);
        Self::when(ui, response, is_over || response.hovered())
    }

    fn when(ui: &Ui, response: &Response, is_over: bool) -> Self {
        let on = |name: &str, is_on: bool| {
            motion::on(ui.ctx(), response.id.with(name), is_on, Spring::QUICK)
        };
        Self {
            hover: on("hover", is_over && response.enabled()),
            press: on("press", response.is_pointer_button_down_on()),
        }
    }

    /// The shade of a control that lies on something else.
    pub fn fill(self) -> Color32 {
        let hovered = theme::fill().lerp_to_gamma(theme::fill_hover(), self.hover);
        hovered.lerp_to_gamma(theme::fill_pressed(), self.press)
    }

    /// The light on a row of text.
    pub fn light(self) -> Color32 {
        theme::lit().gamma_multiply(self.hover.max(self.press) * (1.0 - 0.4 * self.press))
    }

    /// The shade of one that is only visible under the pointer.
    pub fn veil(self) -> Color32 {
        self.fill().gamma_multiply(self.hover.max(self.press))
    }
}

pub fn sense(enabled: bool) -> Sense {
    if enabled {
        Sense::click()
    } else {
        Sense::hover()
    }
}

/// Marks the keyboard focus.
pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    ring_around(ui, response, rect, radius, Stroke::new(2.0, theme::text()));
}

fn ring_around(ui: &Ui, response: &Response, rect: Rect, radius: f32, line: Stroke) {
    /// Room for what floats above the page.
    const AROUND: f32 = 96.0;
    let has_pointer = |ui: &Ui| ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
    if response.gained_focus() && !has_pointer(ui) {
        ui.scroll_to_rect(rect.expand2(vec2(0.0, AROUND)), None);
    }
    if response.has_focus() {
        let round = CornerRadius::from(radius + 2.0);
        let painter = ui.painter();
        painter.rect_stroke(rect.expand(2.0), round, line, StrokeKind::Outside);
    }
}

/// Shows the whole text at the pointer if something of it did not fit.
pub fn whole_on_hover(response: Response, is_cut: bool, text: &str) -> Response {
    if is_cut {
        return response.on_hover_text(text::tooltip(text));
    }
    response
}

/// Up, down or neither. Its color is never the only sign of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trend {
    Up,
    Down,
    Flat,
}

impl Trend {
    pub fn of(change: Decimal) -> Self {
        if change.is_zero() {
            Self::Flat
        } else if change.is_sign_positive() {
            Self::Up
        } else {
            Self::Down
        }
    }

    pub fn text(self) -> Color32 {
        match self {
            Self::Up => theme::up(),
            Self::Down => theme::down(),
            Self::Flat => theme::muted(),
        }
    }

    pub fn mark(self) -> Color32 {
        match self {
            Self::Up => theme::up_mark(),
            Self::Down => theme::down_mark(),
            Self::Flat => theme::faint(),
        }
    }
}

/// An arrow and what has changed, for what isn't a price. It has no color.
pub fn paint_step(ui: &Ui, at: Pos2, anchor: Align2, text: &str, trend: Trend, size: f32) -> Rect {
    let galley = text::number(ui, text, theme::regular(size));
    put_change(ui, at, anchor, galley, (trend, theme::muted()), size)
}

/// An arrow and what has changed, in the color of the direction.
pub fn paint_change(
    ui: &Ui,
    at: Pos2,
    anchor: Align2,
    text: &str,
    trend: Trend,
    size: f32,
) -> Rect {
    let galley = text::number(ui, text, theme::regular(size));
    put_change(ui, at, anchor, galley, (trend, trend.text()), size)
}

/// The same in the larger one of two sizes that fits, or cut off.
pub fn paint_fitted_change(
    ui: &Ui,
    at: Pos2,
    anchor: Align2,
    text: &str,
    trend: Trend,
    [size, least]: [f32; 2],
    width: f32,
) -> Rect {
    let room = width - size * (ARROW + ARROW_GAP);
    let galley = text::fitted_number(ui, text, theme::regular, size, least, room);
    put_change(ui, at, anchor, galley, (trend, trend.text()), size)
}

/// The change below the one big number of a page.
pub fn strong_change(ui: &mut Ui, left: Pos2, text: &str, trend: Trend) -> Rect {
    let galley = text::number(ui, text, theme::semibold(NAMED));
    let look = (trend, trend.text());
    let rect = put_change(ui, left, Align2::LEFT_CENTER, galley, look, NAMED);
    let response = ui.interact(rect, ui.id().with("change"), Sense::hover());
    response.widget_info(|| {
        let way = match trend {
            Trend::Up => tr!("상승"),
            Trend::Down => tr!("하락"),
            Trend::Flat => tr!("변동 없음"),
        };
        WidgetInfo::labeled(WidgetType::Label, true, format!("{way} {text}"))
    });
    rect
}

/// The size of the arrow, and the space behind it, as parts of the size of the text.
const ARROW: f32 = 0.6;
const ARROW_GAP: f32 = 0.34;

fn put_change(
    ui: &Ui,
    at: Pos2,
    anchor: Align2,
    galley: Arc<Galley>,
    (trend, color): (Trend, Color32),
    size: f32,
) -> Rect {
    let (arrow, gap) = if trend == Trend::Flat {
        (0.0, 0.0)
    } else {
        (size * ARROW, size * ARROW_GAP)
    };
    let whole = vec2(arrow + gap + galley.size().x, galley.size().y);
    let rect = anchor.anchor_size(at, whole);
    if arrow > 0.0 {
        let middle = pos2(rect.left() + arrow / 2.0, rect.center().y);
        paint_arrow(ui.painter(), middle, arrow, trend == Trend::Up, color);
    }
    let start = pos2(rect.right() - galley.size().x, rect.top());
    ui.painter().galley(start, galley, color);
    rect
}

/// What something is called, and its value behind it. `start` is the upper left corner. With a
/// direction the value has an arrow and the color of it.
pub fn named_value(
    ui: &mut Ui,
    start: Pos2,
    name: &str,
    value: &Faces<String>,
    trend: Option<Trend>,
) {
    const HEIGHT: f32 = 24.0;
    let size = vec2(named_width(ui, name, value.front(), trend), HEIGHT);
    let rect = Rect::from_min_size(start, size);
    let response = ui.interact(rect, ui.id().with(("value", name)), Sense::hover());
    response.widget_info(|| {
        let text = format!("{name} {}", value.front());
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    let left = Align2::LEFT_CENTER;
    let font = theme::regular(NAMED);
    let end = text::paint(ui, rect.left_center(), left, name, font, theme::muted());
    let mut at = pos2(end.right() + NAMED_GAP, rect.center().y);
    let color = trend.map_or(theme::text(), Trend::text);
    if let Some(trend) = trend.filter(|trend| *trend != Trend::Flat) {
        let middle = at + vec2(NAMED * ARROW / 2.0, 0.0);
        let is_up = trend == Trend::Up;
        paint_arrow(ui.painter(), middle, NAMED * ARROW, is_up, color);
        at.x += NAMED * (ARROW + ARROW_GAP);
    }
    value.paint(ui.painter(), color, |text| {
        let galley = text::number(ui, text, theme::semibold(NAMED));
        text::placed(at, left, galley)
    });
}

const NAMED: f32 = 16.0;
const NAMED_GAP: f32 = 8.0;

/// The room that both take.
pub fn named_width(ui: &Ui, name: &str, text: &str, trend: Option<Trend>) -> f32 {
    let name = text::line(ui, name, theme::regular(NAMED)).size().x;
    let number = text::number(ui, text, theme::semibold(NAMED)).size().x;
    let arrow = match trend {
        None | Some(Trend::Flat) => 0.0,
        Some(_) => NAMED * (ARROW + ARROW_GAP),
    };
    name + NAMED_GAP + arrow + number
}

/// How much a button wants to be seen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    /// The one thing to do here.
    Primary,
    Normal,
    /// Only text until the pointer is there.
    Quiet,
    /// Buying and selling have the colors of the market.
    Buy,
    Sell,
    /// An ordinary one on the strongest surface.
    OnSolid,
}

pub struct Button<'a> {
    text: &'a str,
    name: Option<&'a str>,
    icon: Option<Icon>,
    emphasis: Emphasis,
    enabled: bool,
    least: Vec2,
    font: FontId,
}

impl<'a> Button<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            name: None,
            icon: None,
            emphasis: Emphasis::Normal,
            enabled: true,
            least: vec2(0.0, theme::CONTROL_HEIGHT),
            font: theme::semibold(14.0),
        }
    }

    /// What screen readers say, where the text alone is not enough.
    pub fn named(self, name: &'a str) -> Self {
        Self {
            name: Some(name),
            ..self
        }
    }

    pub fn icon(self, icon: Icon) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }

    pub fn emphasis(self, emphasis: Emphasis) -> Self {
        Self { emphasis, ..self }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    pub fn width(self, width: f32) -> Self {
        Self {
            least: vec2(width, self.least.y),
            ..self
        }
    }

    pub fn height(self, height: f32) -> Self {
        Self {
            least: vec2(self.least.x, height),
            ..self
        }
    }

    /// For the end of a form or a dialog.
    pub fn large(self) -> Self {
        Self {
            least: vec2(self.least.x, 50.0),
            font: theme::semibold(16.0),
            ..self
        }
    }

    /// One of several, or at the end of a row.
    pub fn small(self) -> Self {
        Self {
            least: vec2(self.least.x, 30.0),
            font: theme::regular(14.0),
            ..self
        }
    }

    const PADDING: f32 = 16.0;

    /// How wide it will be.
    pub fn wanted(&self, ui: &Ui) -> f32 {
        let text = text::line(ui, self.text, self.font.clone());
        let front = if self.icon.is_some() { 21.0 } else { 0.0 };
        (text.size().x + front + 2.0 * Self::PADDING).max(self.least.x)
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let front = if self.icon.is_some() { 21.0 } else { 0.0 };
        let size = vec2(self.wanted(ui), self.least.y);
        let room = size.x - front - 2.0 * Self::PADDING + 1.0;
        let galley = text::elided(ui, self.text, self.font.clone(), room);
        let (rect, response) = ui.allocate_exact_size(size, sense(self.enabled));
        let name = self.name.unwrap_or(self.text);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, self.enabled, name));
        if !ui.is_rect_visible(rect) {
            focus_ring(ui, &response, rect, rect.height() / 2.0);
            return response;
        }
        let touch = Touch::of(ui, &response);
        let ready = response.id.with("ready");
        let ready = motion::on(ui.ctx(), ready, self.enabled, Spring::QUICK);
        let color = match self.emphasis {
            Emphasis::Primary | Emphasis::OnSolid => theme::on_solid(),
            Emphasis::Buy | Emphasis::Sell => theme::on_color(),
            Emphasis::Quiet => theme::muted().lerp_to_gamma(theme::text(), touch.hover),
            Emphasis::Normal => theme::text(),
        };
        let color = theme::muted().lerp_to_gamma(color, ready);
        let content = galley.size().x + front;
        motion::scaled(ui, rect.center(), 1.0 - 0.03 * touch.press, |ui| {
            let fill = theme::well().lerp_to_gamma(self.fill(touch), ready);
            let round = CornerRadius::from(rect.height() / 2.0);
            ui.painter().rect_filled(rect, round, fill);
            let left = pos2(rect.center().x - content / 2.0, rect.center().y);
            if let Some(icon) = self.icon {
                paint_icon(ui.painter(), left + vec2(7.0, 0.0), 15.0, icon, color);
            }
            let at = left + vec2(front, -galley.size().y / 2.0);
            ui.painter().galley(at, galley, color);
        });
        focus_ring(ui, &response, rect, rect.height() / 2.0);
        if self.enabled {
            return response.on_hover_cursor(CursorIcon::PointingHand);
        }
        response
    }

    /// What it lies on once it can be clicked. Before that it is a well: its text may say what
    /// is missing, so it has to be readable.
    fn fill(&self, touch: Touch) -> Color32 {
        let color = match self.emphasis {
            Emphasis::Primary => theme::solid(),
            Emphasis::Buy => theme::up_fill(),
            Emphasis::Sell => theme::down_fill(),
            Emphasis::Quiet => return touch.veil(),
            Emphasis::OnSolid => {
                let hovered = theme::solid_fill_hover();
                return theme::solid_fill().lerp_to_gamma(hovered, touch.hover);
            }
            Emphasis::Normal => return touch.fill(),
        };
        let lit = color.lerp_to_gamma(Color32::WHITE, 0.10 * touch.hover);
        lit.lerp_to_gamma(Color32::BLACK, 0.16 * touch.press)
    }
}

/// An icon that gets a round background under the pointer.
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str, enabled: bool) -> Response {
    tinted_icon_button(ui, icon, label, enabled, theme::muted())
}

pub fn tinted_icon_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    color: Color32,
) -> Response {
    round_button(ui, label, enabled, color, |painter, center, color| {
        paint_icon(painter, center, ICON, icon, color);
    })
}

/// Puts a stock on the watch list, or takes it away. Its star fills from the middle.
pub fn star_button(ui: &mut Ui, label: &str, is_on: bool, plain: Color32) -> Response {
    let id = ui.next_auto_id().with("star");
    let on = motion::on(ui.ctx(), id, is_on, Spring::LIVELY);
    let color = plain.lerp_to_gamma(theme::text(), on.clamp(0.0, 1.0));
    round_button(ui, label, true, color, |painter, center, color| {
        // At both ends it is only one of the two.
        if on < 1.0 || !is_on {
            paint_icon(painter, center, ICON, Icon::Star, color);
        }
        if on > 0.02 {
            paint_icon(painter, center, ICON * on, Icon::StarFilled, color);
        }
    })
}

/// Asks for everything anew. Its arrow has gone around by that part of a turn.
pub fn refresh_button(ui: &mut Ui, label: &str, turn: f32) -> Response {
    round_button(ui, label, true, theme::muted(), |painter, center, color| {
        paint_turning(painter, center, ICON, turn, color);
    })
}

/// Hides something, or shows it again. The line through its eye has come that part of its way.
pub fn eye_button(ui: &mut Ui, label: &str, crossed: f32) -> Response {
    round_button(ui, label, true, theme::muted(), |painter, center, color| {
        paint_eye(painter, center, ICON, crossed, color);
    })
}

/// How large the icon of a button is.
const ICON: f32 = 16.0;

fn round_button(
    ui: &mut Ui,
    label: &str,
    enabled: bool,
    color: Color32,
    paint: impl FnOnce(&Painter, Pos2, Color32),
) -> Response {
    let size = Vec2::splat(theme::CONTROL_HEIGHT - 2.0);
    let (rect, response) = ui.allocate_exact_size(size, sense(enabled));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let touch = Touch::of(ui, &response);
        let color = if enabled {
            color.lerp_to_gamma(theme::text(), 0.6 * touch.hover)
        } else {
            theme::faint()
        };
        motion::scaled(ui, rect.center(), 1.0 - 0.08 * touch.press, |ui| {
            let painter = ui.painter();
            if enabled {
                painter.circle_filled(rect.center(), rect.width() / 2.0, touch.veil());
            }
            paint(painter, rect.center(), color);
        });
    }
    focus_ring(ui, &response, rect.shrink(1.0), rect.height() / 2.0 - 1.0);
    if enabled {
        return response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label);
    }
    response
}

/// Closes a sheet.
pub fn close_button(ui: &mut Ui) -> Response {
    way_out(ui, Icon::Close, 12.0, tr!("닫기"))
}

/// Leads from a page back to the one above it.
pub fn back_button(ui: &mut Ui, name: &str) -> Response {
    way_out(ui, Icon::Back, 15.0, name)
}

fn way_out(ui: &mut Ui, icon: Icon, size: f32, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    let touch = Touch::of(ui, &response);
    motion::scaled(ui, rect.center(), 1.0 - 0.08 * touch.press, |ui| {
        let painter = ui.painter();
        painter.circle_filled(rect.center(), 15.0, touch.fill());
        let color = theme::muted().lerp_to_gamma(theme::text(), touch.hover);
        paint_icon(painter, rect.center(), size, icon, color);
    });
    focus_ring(ui, &response, rect, 15.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The round end of a switch or a slider. It turns into a drop while it is held.
pub(super) fn knob(ui: &Ui, rect: Rect, held: f32, color: Color32) {
    let rect = rect.expand2(vec2(4.0, 3.0) * held);
    let radius = rect.height() / 2.0;
    let painter = ui.painter();
    if held < 1.0 {
        let shadow = Shadow {
            offset: [0, 1],
            blur: 5,
            spread: 0,
            color: theme::shadow(0x48),
        };
        let mut painter = painter.clone();
        painter.multiply_opacity(1.0 - held);
        painter.add(shadow.as_shape(rect, CornerRadius::from(radius)));
        painter.rect_filled(rect, CornerRadius::from(radius), color);
    }
    glass::lens(painter, rect, radius, held);
}

/// An on/off switch.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    const SIZE: Vec2 = vec2(46.0, 26.0);
    const KNOB: Vec2 = vec2(26.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(SIZE, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
        .widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *on, label));
    let touch = Touch::of(ui, &response);
    let t = motion::on(ui.ctx(), response.id, *on, Spring::SNAPPY);
    let track = theme::track().lerp_to_gamma(theme::solid(), t.clamp(0.0, 1.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::from(SIZE.y / 2.0), track);
    let edge = (SIZE.y - KNOB.y) / 2.0 + KNOB.x / 2.0;
    let x = lerp(rect.left() + edge..=rect.right() - edge, t);
    let place = Rect::from_center_size(pos2(x, rect.center().y), KNOB);
    let [off, on] = theme::switch();
    let color = off.lerp_to_gamma(on, t.clamp(0.0, 1.0));
    knob(ui, place, touch.press, color);
    focus_ring(ui, &response, rect, SIZE.y / 2.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// How often the arrow keys were pressed to the right and up while this has the focus.
pub fn arrows(ui: &Ui, id: Id, [horizontal, vertical]: [bool; 2]) -> Vec2 {
    if !ui.memory(|m| m.has_focus(id)) {
        return Vec2::ZERO;
    }
    let filter = EventFilter {
        horizontal_arrows: horizontal,
        vertical_arrows: vertical,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    let presses = |key| ui.input(|i| i.num_presses(key)) as f32;
    vec2(
        presses(Key::ArrowRight) - presses(Key::ArrowLeft),
        presses(Key::ArrowUp) - presses(Key::ArrowDown),
    )
}

/// One of a few exclusive choices.
pub struct Choice<'a, T> {
    pub value: T,
    pub text: &'a str,
    /// What screen readers say.
    pub name: &'a str,
    /// Of the text when it is chosen.
    pub color: Color32,
}

impl<'a, T> Choice<'a, T> {
    pub fn new(value: T, text: &'a str) -> Self {
        Self {
            value,
            text,
            name: text,
            color: theme::text(),
        }
    }

    pub fn named(self, name: &'a str) -> Self {
        Self { name, ..self }
    }

    pub fn color(self, color: Color32) -> Self {
        Self { color, ..self }
    }
}

/// How far the ground of the chosen word reaches beyond it. Among fields the words begin that
/// much later, so it has the same edge as those.
pub const AROUND_WORD: f32 = 10.0;
const WORD: f32 = 14.0;

/// How large the words are that one chooses from.
struct Words {
    size: f32,
    /// How far the ground reaches beyond the chosen one. Between two of them is twice as much.
    around: f32,
    /// Of what can be pressed. The ground is a little lower.
    height: f32,
}

const WORDS: Words = Words {
    size: WORD,
    around: AROUND_WORD,
    height: 32.0,
};

/// What a page is divided into.
const PARTS: Words = Words {
    size: 20.0,
    around: 15.0,
    height: 44.0,
};

impl Words {
    /// Each keeps the room of its stronger form, so nothing moves.
    fn width(&self, ui: &Ui, text: &str) -> f32 {
        let galley = text::line(ui, text, theme::semibold(self.size));
        galley.size().x.ceil()
    }

    /// Of all of them.
    fn whole<T>(&self, ui: &Ui, choices: &[Choice<T>]) -> f32 {
        let widths = choices.iter().map(|choice| self.width(ui, choice.text));
        widths.sum::<f32>() + 2.0 * self.around * (choices.len().max(1) - 1) as f32
    }
}

/// How wide such choices are.
pub fn words_width<T>(ui: &Ui, choices: &[Choice<T>]) -> f32 {
    WORDS.whole(ui, choices)
}

/// Exclusive choices as plain words, at the left or the right end of the place. The chosen
/// one is ink on a soft ground, which glides over to another one. Returns whether another one
/// was chosen.
pub fn words<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: impl Hash,
    place: (Rect, Align),
    current: &mut T,
    choices: &[Choice<T>],
) -> bool {
    let before = *current;
    if let Some(clicked) = put_words(ui, salt, place, before, choices, &WORDS) {
        *current = clicked;
    }
    *current != before
}

/// The parts of a page as large words, at the left end of its first line. Returns the one that
/// was clicked, which may be the one that is there already.
pub fn parts<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: impl Hash,
    line: Rect,
    current: T,
    choices: &[Choice<T>],
) -> Option<T> {
    put_words(ui, salt, (line, Align::Min), current, choices, &PARTS)
}

fn put_words<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: impl Hash,
    (place, align): (Rect, Align),
    current: T,
    choices: &[Choice<T>],
    look: &Words,
) -> Option<T> {
    let mut left = match align {
        Align::Max => place.right() - look.whole(ui, choices),
        _ => place.left(),
    };
    let places = choices.iter().map(|choice| {
        let width = look.width(ui, choice.text);
        let word = Rect::from_x_y_ranges(left..=left + width, place.y_range());
        left += width + 2.0 * look.around;
        word
    });
    let places: Vec<Rect> = places.collect();
    place_words(ui, salt, (&places, align), Some(current), choices, look).clicked
}

/// What somebody does with words to choose from.
pub struct Pointed<T> {
    pub clicked: Option<T>,
    /// The one that the pointer is on, or else the one with the focus.
    pub at: Option<T>,
}

/// The same in columns of the same width, each from the top to the bottom. It may be that none
/// of them is chosen.
pub fn words_in_columns<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: impl Hash,
    place: Rect,
    columns: usize,
    current: Option<T>,
    choices: &[Choice<T>],
) -> Pointed<T> {
    let rows = choices.len().div_ceil(columns.max(1)).max(1);
    let size = vec2(
        place.width() / columns.max(1) as f32,
        place.height() / rows as f32,
    );
    let places = choices.iter().enumerate().map(|(i, choice)| {
        let cell = vec2((i / rows) as f32, (i % rows) as f32);
        let corner = place.min + cell * size;
        let width = WORDS.width(ui, choice.text);
        Rect::from_min_size(corner, vec2(width, size.y))
    });
    let places: Vec<Rect> = places.collect();
    place_words(ui, salt, (&places, Align::Min), current, choices, &WORDS)
}

/// Each word at its place.
fn place_words<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: impl Hash,
    (places, align): (&[Rect], Align),
    mut current: Option<T>,
    choices: &[Choice<T>],
    look: &Words,
) -> Pointed<T> {
    let id = ui.id().with(salt);
    let slot = ui.painter().add(Shape::Noop);
    let mut clicked = None;
    let (mut hovered, mut focused) = (None, None);
    let mut chosen = None;
    let mut grounds = Vec::with_capacity(choices.len());
    for (i, (choice, &word)) in choices.iter().zip(places).enumerate() {
        let size = vec2(word.width() + 2.0 * look.around, look.height);
        let area = Rect::from_center_size(word.center(), size);
        let response = ui.interact(area, id.with(i), Sense::click());
        if response.clicked() {
            current = Some(choice.value);
            clicked = current;
        }
        let is_chosen = current == Some(choice.value);
        response.widget_info(|| {
            let kind = WidgetType::RadioButton;
            WidgetInfo::selected(kind, ui.is_enabled(), is_chosen, choice.name)
        });
        if is_chosen {
            chosen = Some(i);
        }
        hovered = hovered.or(response.hovered().then_some(choice.value));
        focused = focused.or(response.has_focus().then_some(choice.value));
        let on = motion::on(ui.ctx(), response.id, is_chosen, Spring::SMOOTH);
        paint_word(ui, &response, (word, align), choice, on, look);
        let ground = area.shrink2(vec2(0.0, 3.0));
        focus_ring(ui, &response, ground, ground.height() / 2.0);
        grounds.push(ground);
        response.on_hover_cursor(CursorIcon::PointingHand);
    }
    paint_choice(ui, id.with("ground"), slot, &grounds, chosen);
    Pointed {
        clicked,
        at: hovered.or(focused),
    }
}

/// A word at its place. The stronger letters of the chosen one grow out of the plain ones.
fn paint_word<T>(
    ui: &mut Ui,
    response: &Response,
    (word, align): (Rect, Align),
    choice: &Choice<T>,
    on: f32,
    look: &Words,
) {
    let touch = Touch::of(ui, response);
    let plain = theme::muted().lerp_to_gamma(theme::text(), touch.hover);
    let (at, anchor) = match align {
        Align::Max => (word.right_center(), Align2::RIGHT_CENTER),
        _ => (word.left_center(), Align2::LEFT_CENTER),
    };
    motion::scaled(ui, word.center(), 1.0 - 0.06 * touch.press, |ui| {
        if on < 1.0 {
            let galley = text::line(ui, choice.text, theme::regular(look.size));
            let color = plain.lerp_to_gamma(choice.color, on);
            let color = color.gamma_multiply(1.0 - on * on);
            text::put(ui.painter(), at, anchor, galley, color);
        }
        if on > 0.0 {
            let galley = text::line(ui, choice.text, theme::semibold(look.size));
            let color = choice.color.gamma_multiply(on);
            text::put(ui.painter(), at, anchor, galley, color);
        }
    });
}

/// A word that is chosen or not, whatever the others around it are. It has a ground of its own
/// then. `word` is the place of its letters, which are as wide as [`words_width`] says.
pub fn toggle<T>(ui: &mut Ui, id: Id, word: Rect, choice: &Choice<T>, is_on: bool) -> Response {
    let size = vec2(word.width() + 2.0 * WORDS.around, WORDS.height);
    let area = Rect::from_center_size(word.center(), size);
    let response = ui.interact(area, id, Sense::click());
    response.widget_info(|| {
        let kind = WidgetType::Checkbox;
        WidgetInfo::selected(kind, ui.is_enabled(), is_on, choice.name)
    });
    let on = motion::on(ui.ctx(), id.with("on"), is_on, Spring::QUICK);
    let ground = area.shrink2(vec2(0.0, 3.0));
    let round = ground.height() / 2.0;
    let fill = theme::fill().gamma_multiply(on);
    ui.painter().rect_filled(ground, round, fill);
    paint_word(ui, &response, (word, Align::Min), choice, on, &WORDS);
    focus_ring(ui, &response, ground, round);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The ground below the chosen word. Without one it fades where it was.
fn paint_choice(ui: &Ui, id: Id, slot: ShapeIdx, places: &[Rect], chosen: Option<usize>) {
    let ctx = ui.ctx();
    let shown = motion::on(ctx, id, chosen.is_some(), Spring::QUICK);
    let last = chosen.or_else(|| ctx.data(|data| data.get_temp(id)));
    let Some((i, &target)) = last.and_then(|i| Some((i, places.get(i)?))) else {
        return;
    };
    if shown <= 0.0 {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(id, i));
    let drop = motion::slide(ctx, id.with("drop"), i, target);
    let way = drop.center().distance(target.center());
    let round = CornerRadius::from(drop.height() / 2.0);
    let fill = theme::fill().gamma_multiply(shown.min(1.0));
    ui.painter()
        .set(slot, Shape::rect_filled(drop, round, fill));
    // On its way it rises and bends what it passes.
    let risen = (way / 14.0).min(1.0);
    let drop = drop.expand2(vec2(2.0, 3.0) * risen);
    glass::lens(ui.painter(), drop, drop.height() / 2.0, risen);
}

/// The room for the arrow behind a word.
const MORE: f32 = 15.0;

/// How wide such a word is.
pub fn more_width(ui: &Ui, text: &str) -> f32 {
    text::line(ui, text, theme::regular(WORD)).size().x + MORE
}

/// Goes on to all there is of something. A plain word with an arrow.
pub fn more(ui: &mut Ui, text: &str, name: &str) -> Response {
    link(ui, text, name, theme::regular(WORD), theme::muted())
}

/// The name of a part of a page that leads to a page of its own, with the same arrow.
pub fn title_link(ui: &mut Ui, text: &str, name: &str, size: f32) -> Response {
    link(ui, text, name, theme::semibold(size), theme::text())
}

fn link(ui: &mut Ui, text: &str, name: &str, font: FontId, color: Color32) -> Response {
    let room = (ui.available_width() - MORE).max(24.0);
    let galley = text::elided(ui, text, font, room);
    let size = vec2(galley.size().x + MORE, 32.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    let touch = Touch::of(ui, &response);
    let lit = |color: Color32| color.lerp_to_gamma(theme::text(), touch.hover);
    motion::scaled(ui, rect.center(), 1.0 - 0.05 * touch.press, |ui| {
        let (at, left) = (rect.left_center(), Align2::LEFT_CENTER);
        let end = text::put(ui.painter(), at, left, galley, lit(color));
        // It points a little farther under the pointer.
        let at = pos2(end.right() + 9.0 + 2.0 * touch.hover, rect.center().y);
        paint_icon(ui.painter(), at, 12.0, Icon::Forward, lit(theme::muted()));
    });
    focus_ring(ui, &response, rect.expand2(vec2(4.0, -3.0)), 9.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Exclusive choices next to each other, in a well as wide as there is room.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    choices: &[Choice<T>],
    height: f32,
) -> Response {
    const GAP: f32 = 3.0;
    let font = theme::semibold(if height < 36.0 { 13.5 } else { 15.0 });
    let size = vec2(ui.available_width(), height);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::hover());
    let round = |rect: Rect| CornerRadius::from(rect.height() / 2.0);
    ui.painter().rect_filled(rect, round(rect), theme::well());
    let inside = rect.shrink(GAP);
    let share = inside.width() / choices.len() as f32;
    let place = |i: usize| {
        let left = inside.left() + i as f32 * share;
        Rect::from_x_y_ranges(left..=left + share, inside.y_range())
    };
    let slot = ui.painter().add(Shape::Noop);
    for (i, choice) in choices.iter().enumerate() {
        let area = place(i);
        let part = ui.interact(area, response.id.with(i), Sense::click());
        if part.clicked() && *current != choice.value {
            *current = choice.value;
            response.mark_changed();
        }
        let selected = *current == choice.value;
        part.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::RadioButton,
                ui.is_enabled(),
                selected,
                choice.name,
            )
        });
        let touch = Touch::of(ui, &part);
        let on = motion::on(ui.ctx(), part.id.with("on"), selected, Spring::QUICK);
        let color = theme::muted()
            .lerp_to_gamma(theme::text(), touch.hover)
            .lerp_to_gamma(choice.color, on);
        motion::scaled(ui, area.center(), 1.0 - 0.06 * touch.press, |ui| {
            let (at, middle) = (area.center(), Align2::CENTER_CENTER);
            text::paint(ui, at, middle, choice.text, font.clone(), color);
        });
        focus_ring(ui, &part, area, area.height() / 2.0);
        part.on_hover_cursor(CursorIcon::PointingHand);
    }
    if let Some(selected) = choices.iter().position(|c| c.value == *current) {
        let id = response.id.with("pill");
        let pill = motion::slide(ui.ctx(), id, selected, place(selected));
        let shadow = Shadow {
            offset: [0, 1],
            blur: 5,
            spread: 0,
            color: theme::shadow(0x34),
        };
        let shape = Shape::Vec(vec![
            shadow.as_shape(pill, round(pill)).into(),
            Shape::rect_filled(pill, round(pill), theme::knob()),
        ]);
        ui.painter().set(slot, shape);
    }
    response
}

/// A word about something, which can't be clicked.
pub fn tag(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let size = vec2(tag_width(ui, text), TAG_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    paint_tag(ui, rect, text, color);
    response
}

const TAG_HEIGHT: f32 = 19.0;
const TAG_TEXT: f32 = 12.5;

/// How wide such a word is.
pub fn tag_width(ui: &Ui, text: &str) -> f32 {
    text::line(ui, text, theme::regular(TAG_TEXT)).size().x + 14.0
}

/// The same at a place. Returns its right end.
pub fn put_tag(ui: &Ui, left: Pos2, text: &str) -> f32 {
    let size = vec2(tag_width(ui, text), TAG_HEIGHT);
    let rect = Align2::LEFT_CENTER.anchor_size(left, size);
    paint_tag(ui, rect, text, theme::muted());
    rect.right()
}

fn paint_tag(ui: &Ui, rect: Rect, text: &str, color: Color32) {
    let round = CornerRadius::from(6.0);
    ui.painter().rect_filled(rect, round, theme::well());
    let font = theme::regular(TAG_TEXT);
    text::paint(ui, rect.center(), Align2::CENTER_CENTER, text, font, color);
}

/// What marks everything that is made up. Quiet, but always there.
pub fn sample_tag(ui: &mut Ui) {
    tag(ui, tr!("예시"), theme::muted()).on_hover_text(tr!(
        "화면을 보여 드리려고 만든 값입니다. 실제 시세나 계좌가 아닙니다."
    ));
}

/// A field for one line of text, in a well.
pub struct Field<'a> {
    pub name: &'a str,
    pub hint: &'a str,
    pub width: f32,
    pub height: f32,
    pub is_secret: bool,
    /// Numbers stand at the end of a field.
    pub is_number: bool,
    /// Stands behind the text.
    pub unit: &'a str,
    /// Room that something else in front of or behind the text takes.
    pub inset: [f32; 2],
}

impl<'a> Field<'a> {
    pub fn new(name: &'a str, width: f32) -> Self {
        Self {
            name,
            hint: "",
            width,
            height: 40.0,
            is_secret: false,
            is_number: false,
            unit: "",
            inset: [14.0, 14.0],
        }
    }

    pub fn show(self, ui: &mut Ui, id: Id, text: &mut String) -> Response {
        let size = vec2(self.width, self.height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        self.put(ui, id, rect, text)
    }

    pub fn put(self, ui: &mut Ui, id: Id, rect: Rect, text: &mut String) -> Response {
        let round = CornerRadius::from(theme::RADIUS);
        ui.painter().rect_filled(rect, round, theme::well());

        let mut inner = Rect::from_min_max(
            rect.min + vec2(self.inset[0], 0.0),
            rect.max - vec2(self.inset[1], 0.0),
        );
        if !self.unit.is_empty() {
            let at = inner.right_center();
            let font = theme::regular(13.0);
            let unit = text::paint(
                ui,
                at,
                Align2::RIGHT_CENTER,
                self.unit,
                font,
                theme::muted(),
            );
            inner.max.x = unit.left() - 5.0;
        }
        let font = if self.is_number {
            theme::semibold(15.0)
        } else {
            theme::regular(14.0)
        };
        let align = if self.is_number {
            egui::Align::Max
        } else {
            egui::Align::Min
        };
        let height = ui.fonts_mut(|f| f.row_height(&font));
        let line = Align2::LEFT_CENTER
            .align_size_within_rect(vec2(inner.width(), height), inner)
            .round_to_pixels(ui.pixels_per_point());
        let hint = egui::RichText::new(self.hint)
            .color(theme::muted())
            .font(font.clone());
        let edit = TextEdit::singleline(text)
            .id(id)
            .frame(false)
            .password(self.is_secret)
            .margin(egui::Margin::ZERO)
            .desired_width(line.width())
            .horizontal_align(align)
            .text_color(theme::text())
            .hint_text(hint)
            .font(font);
        let response = inside(ui, id, line, Layout::default(), |ui| ui.add(edit));
        // All of the field takes the click, not only the text.
        let around = ui.interact(rect, id.with("around"), Sense::CLICK);
        if around.clicked() {
            response.request_focus();
        }
        around.on_hover_cursor(CursorIcon::Text);
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_label(self.name));
        // The cursor already shows where one writes.
        let line = Stroke::new(1.5, theme::data());
        ring_around(ui, &response, rect.shrink(2.0), theme::RADIUS - 2.0, line);
        response
    }
}

/// What has to be pulled all the way, so nobody does it by accident. Clicks and Enter do
/// nothing. With the keyboard it takes several presses of the right arrow.
pub fn slide_to_confirm(ui: &mut Ui, text: &str, width: f32, enabled: bool) -> bool {
    const HEIGHT: f32 = 50.0;
    const KNOB: Vec2 = vec2(62.0, 42.0);
    const EDGE: f32 = 4.0;
    /// Presses of a key from one end to the other.
    const PRESSES: f32 = 5.0;
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, HEIGHT), sense);
    let id = response.id;
    let room = width - KNOB.x - 2.0 * EDGE;
    let (ctx, held) = (ui.ctx().clone(), id.with("held"));
    // How far it is, and where the pointer has taken the knob.
    let mut way: f32 = ctx.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let knob_at = |way: f32| {
        let left = rect.left() + EDGE + room * way;
        Rect::from_min_size(pos2(left, rect.top() + EDGE), KNOB)
    };
    if response.drag_started()
        && let Some(at) = ui.input(|i| i.pointer.press_origin())
        // Only the knob can be pulled, a press further on would jump there.
        && knob_at(way).expand(6.0).contains(at)
    {
        ctx.data_mut(|d| d.insert_temp(held, at.x - way * room));
    }
    let origin: Option<f32> = ctx.data(|d| d.get_temp(held));
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let mut is_done = false;
    let is_dragged = response.dragged() && origin.is_some();
    if let (true, Some(origin), Some(at)) = (is_dragged, origin, pointer) {
        way = ((at.x - origin) / room).clamp(0.0, 1.0);
    }
    if response.drag_stopped() && origin.is_some() {
        is_done = way >= 0.97;
        way = if is_done { 1.0 } else { 0.0 };
        ctx.data_mut(|d| d.remove::<f32>(held));
    }
    if enabled {
        let steps = arrows(ui, id, [true, false]).x;
        // Something may lie on the keyboard, so a key that is held down counts only once.
        let is_held = ui.input(|i| {
            let is_repeat = |event: &Event| matches!(event, Event::Key { repeat: true, .. });
            i.events.iter().any(is_repeat)
        });
        if steps != 0.0 && !is_held {
            way = (way + steps / PRESSES).clamp(0.0, 1.0);
            is_done = way >= 0.97;
        }
        if response.lost_focus() {
            way = 0.0;
        }
    }
    if is_done {
        way = 0.0;
    }
    ctx.data_mut(|d| d.insert_temp(id, way));
    response.widget_info(|| WidgetInfo::slider(enabled, f64::from(way), text));

    let shown = motion::glide(&ctx, id.with("way"), way, is_dragged, Spring::LIVELY);
    let press = motion::on(&ctx, id.with("press"), is_dragged, Spring::QUICK);
    let painter = ui.painter();
    let round = CornerRadius::from(HEIGHT / 2.0);
    painter.rect_filled(rect, round, theme::track());
    let knob = knob_at(shown.clamp(-0.02, 1.02));
    let color = if enabled {
        theme::solid()
    } else {
        theme::faint()
    };
    let trail = rect.with_max_x(knob.right() + EDGE);
    painter.rect_filled(
        trail,
        round,
        color.gamma_multiply(0.16 + 0.3 * shown.clamp(0.0, 1.0)),
    );
    let free = Rect::from_min_max(pos2(knob.right(), rect.top()), rect.max);
    let galley = text::line(ui, text, theme::semibold(15.0));
    let middle = pos2(rect.center().x + KNOB.x / 2.0, rect.center().y);
    let clarity = (1.0 - 2.2 * shown).clamp(0.0, 1.0);
    let words = if enabled {
        theme::text()
    } else {
        theme::muted()
    };
    let clipped = painter.with_clip_rect(painter.clip_rect().intersect(free));
    text::put(
        &clipped,
        middle,
        Align2::CENTER_CENTER,
        galley,
        words.gamma_multiply(clarity),
    );
    let radius = KNOB.y / 2.0;
    let fill = color.lerp_to_gamma(Color32::WHITE, 0.14 * press);
    painter.rect_filled(knob, CornerRadius::from(radius), fill);
    for shift in [-4.5, 4.5] {
        let at = knob.center() + vec2(shift, 0.0);
        paint_icon(painter, at, 15.0, Icon::Forward, theme::on_solid());
    }
    focus_ring(ui, &response, rect, HEIGHT / 2.0);
    if enabled {
        response.on_hover_cursor(if is_dragged {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Grab
        });
    }
    is_done
}

/// How long something is valid, as a ring that empties.
pub fn ring(ui: &Ui, center: Pos2, radius: f32, share: f32, color: Color32) {
    const POINTS: usize = 48;
    let share = motion::follow(
        ui.ctx(),
        ui.id().with("ring"),
        share.clamp(0.0, 1.0),
        Spring::SMOOTH,
    );
    let painter = ui.painter();
    painter.circle_stroke(center, radius, Stroke::new(2.5, theme::track()));
    let count = ((POINTS as f32 * share).ceil() as usize).max(1);
    let points = (0..=count)
        .map(|i| {
            let turn = share * i as f32 / count as f32 - 0.25;
            center + Vec2::angled(turn * std::f32::consts::TAU) * radius
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(2.5, color)));
}

/// Where the light on everything that is on its way stands, from 0 at the left to 1. None while
/// it is away.
fn glow(ctx: &Context) -> Option<f32> {
    /// Seconds from one side to the other, and until it comes again.
    const PASSES: f64 = 1.0;
    const AWAY: f64 = 0.35;
    if motion::is_still(ctx) {
        return None;
    }
    let at = ctx.input(|i| i.time).rem_euclid(PASSES + AWAY);
    if at < PASSES {
        ctx.request_repaint();
        return Some((at / PASSES) as f32);
    }
    ctx.request_repaint_after(Duration::from_secs_f64(PASSES + AWAY - at));
    None
}

/// Keeps the place of a line of text that is still on its way. A light goes over it, so that
/// it doesn't look like something that stays empty.
pub fn skeleton(ui: &Ui, left: Pos2, width: f32, height: f32) {
    let rect = Align2::LEFT_CENTER.anchor_size(left, vec2(width, height));
    // The light would ask for one frame after the other, and nobody could see it.
    if !ui.is_rect_visible(rect) {
        return;
    }
    ui.painter()
        .rect_filled(rect, CornerRadius::from(height / 2.0), theme::fill());
    let Some(at) = glow(ui.ctx()) else {
        return;
    };
    let reach = (0.3 * width).max(24.0);
    let center = lerp(rect.left() - reach..=rect.right() + reach, at);
    let from = (center - reach).max(rect.left());
    let to = (center + reach).min(rect.right());
    if to <= from {
        return;
    }
    let round = height / 2.0;
    // Close enough for the round ends.
    let columns = (to - from).ceil().clamp(1.0, 400.0) as usize;
    let mut mesh = Mesh::default();
    for column in 0..=columns {
        let x = lerp(from..=to, column as f32 / columns as f32);
        // Within the round ends.
        let inside = (round - (x - rect.left()).min(rect.right() - x)).max(0.0);
        let half = (round * round - inside * inside).max(0.0).sqrt();
        let light = 0.5 + 0.5 * (PI * (x - center) / reach).cos();
        let color = theme::fill_hover().gamma_multiply(light);
        mesh.colored_vertex(pos2(x, rect.center().y - half), color);
        mesh.colored_vertex(pos2(x, rect.center().y + half), color);
        if column > 0 {
            let last = 2 * column as u32;
            mesh.add_triangle(last - 2, last - 1, last);
            mesh.add_triangle(last - 1, last, last + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}
