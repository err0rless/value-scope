//! Controls shared by all pages.

use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, EventFilter, Galley, Id, Key, Layout, Pos2,
    Rect, Response, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, WidgetType,
    emath::GuiRounding, lerp, pos2, vec2,
};
use vs_core::Decimal;

use super::glass;
use super::icons::{Icon, paint_arrow, paint_icon};
use super::inside;
use super::motion::{self, Spring};
use super::text;
use crate::theme;

/// How far the pointer is with a control, 0 to 1 each.
#[derive(Clone, Copy, Default)]
pub struct Touch {
    pub hover: f32,
    pub press: f32,
}

impl Touch {
    pub fn of(ui: &Ui, response: &Response) -> Self {
        let on = |name: &str, is_on: bool| {
            motion::on(ui.ctx(), response.id.with(name), is_on, Spring::QUICK)
        };
        Self {
            hover: on("hover", response.hovered() && response.enabled()),
            press: on("press", response.is_pointer_button_down_on()),
        }
    }

    /// The shade of a control that lies on something else.
    pub fn fill(self) -> Color32 {
        let hovered = theme::FILL.lerp_to_gamma(theme::FILL_HOVER, self.hover);
        hovered.lerp_to_gamma(theme::FILL_PRESSED, self.press)
    }

    /// The shade of a row of text, which is deeper than the tray around it.
    pub fn shade(self) -> Color32 {
        theme::SUNK.gamma_multiply(self.hover.max(self.press) * (1.0 + 0.7 * self.press))
    }

    /// The same for one that is only visible under the pointer.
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
    /// Room for what floats above the page.
    const AROUND: f32 = 96.0;
    let has_pointer = |ui: &Ui| ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
    if response.gained_focus() && !has_pointer(ui) {
        ui.scroll_to_rect(rect.expand2(vec2(0.0, AROUND)), None);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::from(radius + 2.0),
            Stroke::new(2.0, theme::ACCENT),
            StrokeKind::Outside,
        );
    }
}

/// Shows the whole text at the pointer if something of it did not fit.
pub fn whole_on_hover(response: Response, is_cut: bool, text: &str) -> Response {
    if is_cut {
        return response.on_hover_text(text);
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
            Self::Up => theme::UP,
            Self::Down => theme::DOWN,
            Self::Flat => theme::MUTED,
        }
    }

    pub fn mark(self) -> Color32 {
        match self {
            Self::Up => theme::UP_MARK,
            Self::Down => theme::DOWN_MARK,
            Self::Flat => theme::FAINT,
        }
    }

    pub fn fill(self) -> Color32 {
        match self {
            Self::Up => theme::UP_FILL,
            Self::Down => theme::DOWN_FILL,
            Self::Flat => theme::FILL_HOVER,
        }
    }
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
    change(ui, at, anchor, text, trend, size, trend.text())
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
    let galley = text::fitted_number(ui, text, theme::semibold, size, least, room);
    put_change(ui, at, anchor, galley, trend, size, trend.text())
}

fn change(
    ui: &Ui,
    at: Pos2,
    anchor: Align2,
    text: &str,
    trend: Trend,
    size: f32,
    color: Color32,
) -> Rect {
    let galley = text::number(ui, text, theme::semibold(size));
    put_change(ui, at, anchor, galley, trend, size, color)
}

/// The size of the arrow, and the space behind it, as parts of the size of the text.
const ARROW: f32 = 0.62;
const ARROW_GAP: f32 = 0.28;

fn put_change(
    ui: &Ui,
    at: Pos2,
    anchor: Align2,
    galley: Arc<Galley>,
    trend: Trend,
    size: f32,
    color: Color32,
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

/// The same as white text on a round surface, for places without a tray below.
pub fn change_pill(ui: &mut Ui, before: &str, text: &str, trend: Trend) -> Response {
    const HEIGHT: f32 = 26.0;
    let width = pill_width(ui, before, text, trend);
    let front = text::line(ui, before, theme::regular(12.5));
    let gap = if before.is_empty() { 0.0 } else { PILL_GAP };
    let (rect, response) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    response.widget_info(|| {
        let text = format!("{before} {text}");
        WidgetInfo::labeled(WidgetType::Label, true, text.trim())
    });
    let round = CornerRadius::from(HEIGHT / 2.0);
    ui.painter().rect_filled(rect, round, trend.fill());
    let left = rect.left_center() + vec2(11.0, 0.0);
    let white = Color32::WHITE;
    let end = text::put(ui.painter(), left, Align2::LEFT_CENTER, front, white);
    let at = pos2(end.right() + gap, rect.center().y);
    change(ui, at, Align2::LEFT_CENTER, text, trend, PILL_TEXT, white);
    response
}

const PILL_TEXT: f32 = 13.0;
const PILL_GAP: f32 = 7.0;

/// The room that such a surface takes.
pub fn pill_width(ui: &Ui, before: &str, text: &str, trend: Trend) -> f32 {
    let front = text::line(ui, before, theme::regular(12.5)).size().x;
    let number = text::number(ui, text, theme::semibold(PILL_TEXT)).size().x;
    let arrow = if trend == Trend::Flat { 0.0 } else { 12.0 };
    let gap = if before.is_empty() { 0.0 } else { PILL_GAP };
    22.0 + front + gap + arrow + number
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
    /// About real money.
    Live,
    /// Takes something away.
    Danger,
}

pub struct Button<'a> {
    text: &'a str,
    name: Option<&'a str>,
    icon: Option<Icon>,
    emphasis: Emphasis,
    enabled: bool,
    least: Vec2,
    size: f32,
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
            size: 13.0,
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

    /// For the end of a form or a dialog.
    pub fn large(self) -> Self {
        Self {
            least: vec2(self.least.x, 44.0),
            size: 15.0,
            ..self
        }
    }

    pub fn small(self) -> Self {
        Self {
            least: vec2(self.least.x, 28.0),
            size: 12.5,
            ..self
        }
    }

    const PADDING: f32 = 15.0;

    /// How wide it will be.
    pub fn wanted(&self, ui: &Ui) -> f32 {
        let text = text::line(ui, self.text, theme::semibold(self.size));
        let front = if self.icon.is_some() { 21.0 } else { 0.0 };
        (text.size().x + front + 2.0 * Self::PADDING).max(self.least.x)
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let font = theme::semibold(self.size);
        let front = if self.icon.is_some() { 21.0 } else { 0.0 };
        let size = vec2(self.wanted(ui), self.least.y);
        let room = size.x - front - 2.0 * Self::PADDING + 1.0;
        let galley = text::elided(ui, self.text, font, room);
        let (rect, response) = ui.allocate_exact_size(size, sense(self.enabled));
        let name = self.name.unwrap_or(self.text);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, self.enabled, name));
        if !ui.is_rect_visible(rect) {
            focus_ring(ui, &response, rect, rect.height() / 2.0);
            return response;
        }
        let touch = Touch::of(ui, &response);
        let color = match self.emphasis {
            _ if !self.enabled => theme::QUIET.gamma_multiply(0.75),
            Emphasis::Primary => theme::ON_ACCENT,
            Emphasis::Live => theme::ON_LIVE,
            Emphasis::Buy | Emphasis::Sell => Color32::WHITE,
            Emphasis::Danger => theme::UP,
            Emphasis::Quiet => theme::MUTED.lerp_to_gamma(theme::TEXT, touch.hover),
            Emphasis::Normal => theme::TEXT,
        };
        let content = galley.size().x + front;
        motion::scaled(ui, rect.center(), 1.0 - 0.03 * touch.press, |ui| {
            self.backdrop(ui, rect, touch);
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

    fn backdrop(&self, ui: &Ui, rect: Rect, touch: Touch) {
        let round = CornerRadius::from(rect.height() / 2.0);
        let solid = match self.emphasis {
            _ if !self.enabled => None,
            Emphasis::Primary => Some(theme::ACCENT),
            Emphasis::Live => Some(theme::LIVE),
            Emphasis::Buy => Some(theme::UP_FILL),
            Emphasis::Sell => Some(theme::DOWN_FILL),
            Emphasis::Normal | Emphasis::Quiet | Emphasis::Danger => None,
        };
        let painter = ui.painter();
        let Some(color) = solid else {
            let fill = match self.emphasis {
                _ if !self.enabled => theme::FILL.gamma_multiply(0.7),
                Emphasis::Quiet => touch.veil(),
                _ => touch.fill(),
            };
            painter.rect_filled(rect, round, fill);
            return;
        };
        let lit = color.lerp_to_gamma(Color32::WHITE, 0.10 * touch.hover);
        let fill = lit.lerp_to_gamma(Color32::BLACK, 0.12 * touch.press);
        // Light on the upper edge and shade below, as on a pebble.
        let shade = color.lerp_to_gamma(Color32::BLACK, 0.28);
        let shine = color.lerp_to_gamma(Color32::WHITE, 0.32);
        painter.rect_filled(rect.translate(vec2(0.0, 1.0)), round, shade);
        painter.rect_filled(rect, round, shine);
        painter.rect_filled(rect.with_min_y(rect.top() + 1.0), round, fill);
    }
}

/// An icon that gets a round background under the pointer.
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str, enabled: bool) -> Response {
    tinted_icon_button(ui, icon, label, enabled, theme::MUTED)
}

pub fn tinted_icon_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    color: Color32,
) -> Response {
    let size = Vec2::splat(theme::CONTROL_HEIGHT - 2.0);
    let (rect, response) = ui.allocate_exact_size(size, sense(enabled));
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let touch = Touch::of(ui, &response);
        let color = if enabled {
            color.lerp_to_gamma(theme::TEXT, 0.6 * touch.hover)
        } else {
            theme::FAINT.gamma_multiply(0.7)
        };
        motion::scaled(ui, rect.center(), 1.0 - 0.08 * touch.press, |ui| {
            let painter = ui.painter();
            if enabled {
                painter.circle_filled(rect.center(), rect.width() / 2.0, touch.veil());
            }
            paint_icon(painter, rect.center(), 16.0, icon, color);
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
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "닫기"));
    let touch = Touch::of(ui, &response);
    motion::scaled(ui, rect.center(), 1.0 - 0.08 * touch.press, |ui| {
        let painter = ui.painter();
        painter.circle_filled(rect.center(), 15.0, touch.fill());
        let color = theme::MUTED.lerp_to_gamma(theme::TEXT, touch.hover);
        paint_icon(painter, rect.center(), 12.0, Icon::Close, color);
    });
    focus_ring(ui, &response, rect, 15.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// The round end of a switch. It turns into a drop while it is held.
fn knob(ui: &Ui, rect: Rect, held: f32, color: Color32) {
    let rect = rect.expand2(vec2(4.0, 3.0) * held);
    let radius = rect.height() / 2.0;
    let painter = ui.painter();
    if held < 1.0 {
        let shadow = egui::Shadow {
            offset: [0, 1],
            blur: 5,
            spread: 0,
            color: Color32::from_black_alpha(80),
        };
        let mut painter = painter.clone();
        painter.multiply_opacity(1.0 - held);
        painter.add(shadow.as_shape(rect, CornerRadius::from(radius)));
        painter.rect_filled(rect, CornerRadius::from(radius), color);
    }
    glass::lens(painter, rect, radius, held);
}

/// An on/off switch.
#[allow(dead_code)]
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
    let track = theme::TRACK.lerp_to_gamma(theme::ACCENT, t.clamp(0.0, 1.0));
    ui.painter()
        .rect_filled(rect, CornerRadius::from(SIZE.y / 2.0), track);
    let edge = (SIZE.y - KNOB.y) / 2.0 + KNOB.x / 2.0;
    let x = lerp(rect.left() + edge..=rect.right() - edge, t);
    let place = Rect::from_center_size(pos2(x, rect.center().y), KNOB);
    knob(ui, place, touch.press, theme::KNOB);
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
    /// Of the surface when it is chosen, with white text on it.
    pub fill: Option<Color32>,
}

impl<'a, T> Choice<'a, T> {
    pub fn new(value: T, text: &'a str) -> Self {
        Self {
            value,
            text,
            name: text,
            fill: None,
        }
    }

    pub fn named(self, name: &'a str) -> Self {
        Self { name, ..self }
    }

    pub fn fill(self, fill: Color32) -> Self {
        Self {
            fill: Some(fill),
            ..self
        }
    }
}

/// Exclusive choices next to each other, in a well. `width` spreads them evenly.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    choices: &[Choice<T>],
    height: f32,
    width: Option<f32>,
) -> Response {
    const GAP: f32 = 3.0;
    let font = theme::semibold(13.0);
    let texts: Vec<_> = choices
        .iter()
        .map(|choice| text::line(ui, choice.text, font.clone()))
        .collect();
    let widths: Vec<f32> = match width {
        Some(width) => vec![(width - 2.0 * GAP) / choices.len() as f32; choices.len()],
        None => texts
            .iter()
            .map(|text| (text.size().x + 24.0).max(44.0))
            .collect(),
    };
    let size = vec2(widths.iter().sum::<f32>() + 2.0 * GAP, height);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::hover());
    let round = |rect: Rect| CornerRadius::from(rect.height() / 2.0);
    ui.painter().rect_filled(rect, round(rect), theme::WELL);
    let place = |i: usize| {
        let left = rect.left() + GAP + widths[..i].iter().sum::<f32>();
        Rect::from_x_y_ranges(left..=left + widths[i], rect.y_range()).shrink2(vec2(0.0, GAP))
    };
    let slot = ui.painter().add(Shape::Noop);
    for (i, (choice, galley)) in choices.iter().zip(texts).enumerate() {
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
        let chosen = choice.fill.map_or(theme::TEXT, |_| Color32::WHITE);
        let color = theme::MUTED
            .lerp_to_gamma(theme::TEXT, touch.hover)
            .lerp_to_gamma(chosen, on);
        let at = area.center() - galley.size() / 2.0;
        ui.painter().galley(at, galley, color);
        focus_ring(ui, &part, area, area.height() / 2.0);
        part.on_hover_cursor(CursorIcon::PointingHand);
    }
    if let Some(selected) = choices.iter().position(|c| c.value == *current) {
        let pill = motion::slide(
            ui.ctx(),
            response.id.with("pill"),
            place(selected),
            rect.min,
        );
        let wanted = choices[selected].fill.unwrap_or(theme::FILL_PRESSED);
        // The color flows along with the pill.
        let channel = |i: usize| {
            let value = f32::from(wanted.to_array()[i]);
            let id = response.id.with(("color", i));
            motion::follow(ui.ctx(), id, value, Spring::SNAPPY).clamp(0.0, 255.0) as u8
        };
        let alpha = channel(3);
        let [r, g, b] = [0, 1, 2].map(|i| channel(i).min(alpha));
        let fill = Color32::from_rgba_premultiplied(r, g, b, alpha);
        let lip = Color32::from_white_alpha(0x30);
        let shape = Shape::Vec(vec![
            Shape::rect_filled(pill, round(pill), fill),
            Shape::rect_stroke(
                pill,
                round(pill),
                Stroke::new(0.75, lip),
                StrokeKind::Inside,
            ),
        ]);
        ui.painter().set(slot, shape);
    }
    response
}

/// A small button that stays pressed.
pub fn toggle(ui: &mut Ui, text: &str, label: &str, on: bool, mark: Option<Color32>) -> Response {
    const HEIGHT: f32 = 26.0;
    let galley = text::number(ui, text, theme::semibold(12.5));
    let front = if mark.is_some() { 12.0 } else { 0.0 };
    let size = vec2(galley.size().x + front + 20.0, HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), on, label));
    let touch = Touch::of(ui, &response);
    let t = motion::on(ui.ctx(), response.id, on, Spring::QUICK);
    let fill = touch.veil().lerp_to_gamma(theme::FILL_HOVER, t);
    let color = theme::QUIET
        .lerp_to_gamma(theme::TEXT, t.max(touch.hover))
        .gamma_multiply(lerp(0.9..=1.0, t));
    motion::scaled(ui, rect.center(), 1.0 - 0.04 * touch.press, |ui| {
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::from(HEIGHT / 2.0), fill);
        if let Some(mark) = mark {
            let color = theme::FAINT.lerp_to_gamma(mark, t);
            let at = pos2(rect.left() + 13.0, rect.center().y);
            painter.circle_filled(at, lerp(2.4..=3.4, t), color);
        }
        let at = pos2(rect.left() + 10.0 + front, rect.center().y);
        text::put(painter, at, Align2::LEFT_CENTER, galley, color);
    });
    focus_ring(ui, &response, rect, HEIGHT / 2.0);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// A word about something, which can't be clicked.
pub fn tag(ui: &mut Ui, text: &str, color: Color32, is_filled: bool) -> Response {
    let galley = text::line(ui, text, theme::regular(12.0));
    let size = vec2(galley.size().x + 14.0, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    paint_tag(ui, rect, galley, color, is_filled);
    response
}

/// How wide such a word is.
pub fn tag_width(ui: &Ui, text: &str) -> f32 {
    text::line(ui, text, theme::regular(12.0)).size().x + 14.0
}

/// The same at a place. Returns its right end.
pub fn put_tag(ui: &Ui, left: Pos2, text: &str, color: Color32, is_filled: bool) -> f32 {
    let galley = text::line(ui, text, theme::regular(12.0));
    let size = vec2(galley.size().x + 14.0, 20.0);
    let rect = Align2::LEFT_CENTER.anchor_size(left, size);
    paint_tag(ui, rect, galley, color, is_filled);
    rect.right()
}

fn paint_tag(ui: &Ui, rect: Rect, galley: Arc<Galley>, color: Color32, is_filled: bool) {
    let round = CornerRadius::from(7.0);
    let painter = ui.painter();
    if is_filled {
        painter.rect_filled(rect, round, theme::FILL);
    } else {
        let line = Stroke::new(1.0, color.gamma_multiply(0.55));
        painter.rect_stroke(rect, round, line, StrokeKind::Inside);
    }
    text::put(painter, rect.center(), Align2::CENTER_CENTER, galley, color);
}

/// What marks everything that is made up. Quiet, but always there.
pub fn sample_tag(ui: &mut Ui) {
    tag(ui, "예시", theme::QUIET, false)
        .on_hover_text("화면을 보여 드리려고 만든 값입니다. 실제 시세나 계좌가 아닙니다.");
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
    pub is_wrong: bool,
}

impl<'a> Field<'a> {
    pub fn new(name: &'a str, width: f32) -> Self {
        Self {
            name,
            hint: "",
            width,
            height: 38.0,
            is_secret: false,
            is_number: false,
            unit: "",
            inset: [12.0, 12.0],
            is_wrong: false,
        }
    }

    pub fn show(self, ui: &mut Ui, id: Id, text: &mut String) -> Response {
        let size = vec2(self.width, self.height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        self.put(ui, id, rect, text)
    }

    pub fn put(self, ui: &mut Ui, id: Id, rect: Rect, text: &mut String) -> Response {
        let round = CornerRadius::from(theme::RADIUS);
        ui.painter().rect_filled(rect, round, theme::WELL);
        if self.is_wrong {
            let line = Stroke::new(1.0, theme::CAUTION);
            ui.painter()
                .rect_stroke(rect, round, line, StrokeKind::Inside);
        }
        let mut inner = Rect::from_min_max(
            rect.min + vec2(self.inset[0], 0.0),
            rect.max - vec2(self.inset[1], 0.0),
        );
        if !self.unit.is_empty() {
            let at = inner.right_center();
            let font = theme::regular(13.0);
            let unit = text::paint(ui, at, Align2::RIGHT_CENTER, self.unit, font, theme::MUTED);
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
            .color(theme::QUIET)
            .font(font.clone());
        let edit = TextEdit::singleline(text)
            .id(id)
            .frame(false)
            .password(self.is_secret)
            .margin(egui::Margin::ZERO)
            .desired_width(line.width())
            .horizontal_align(align)
            .text_color(theme::TEXT)
            .hint_text(hint)
            .font(font);
        let response = inside(ui, id, line, Layout::default(), |ui| ui.add(edit));
        // All of the field takes the click, not only the text.
        let around = ui.interact(rect, id.with("around"), Sense::click());
        if around.clicked() {
            response.request_focus();
        }
        around.on_hover_cursor(CursorIcon::Text);
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_label(self.name));
        focus_ring(ui, &response, rect.shrink(1.0), theme::RADIUS - 1.0);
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
        if steps != 0.0 {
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
    painter.rect_filled(rect, round, theme::TRACK);
    let knob = knob_at(shown.clamp(-0.02, 1.02));
    let color = if enabled { theme::LIVE } else { theme::FAINT };
    let trail = rect.with_max_x(knob.right() + EDGE);
    painter.rect_filled(
        trail,
        round,
        color.gamma_multiply(0.30 + 0.25 * shown.clamp(0.0, 1.0)),
    );
    let free = Rect::from_min_max(pos2(knob.right(), rect.top()), rect.max);
    let galley = text::line(ui, text, theme::semibold(15.0));
    let middle = pos2(rect.center().x + KNOB.x / 2.0, rect.center().y);
    let clarity = (1.0 - 2.2 * shown).clamp(0.0, 1.0);
    let words = if enabled { theme::TEXT } else { theme::QUIET };
    let clipped = painter.with_clip_rect(painter.clip_rect().intersect(free));
    text::put(
        &clipped,
        middle,
        Align2::CENTER_CENTER,
        galley,
        words.gamma_multiply(clarity),
    );
    let radius = KNOB.y / 2.0;
    let fill = color.lerp_to_gamma(Color32::WHITE, 0.18 * press);
    painter.rect_filled(knob, CornerRadius::from(radius), fill);
    let look = Stroke::new(1.0, Color32::from_white_alpha(0x70));
    painter.rect_stroke(knob, CornerRadius::from(radius), look, StrokeKind::Inside);
    for shift in [-4.5, 4.5] {
        let at = knob.center() + vec2(shift, 0.0);
        paint_icon(painter, at, 15.0, Icon::Forward, theme::ON_LIVE);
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
    painter.circle_stroke(center, radius, Stroke::new(2.5, theme::FILL_HOVER));
    let count = ((POINTS as f32 * share).ceil() as usize).max(1);
    let points = (0..=count)
        .map(|i| {
            let turn = share * i as f32 / count as f32 - 0.25;
            center + Vec2::angled(turn * std::f32::consts::TAU) * radius
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(2.5, color)));
}

/// Keeps the place of a line of text that is still on its way.
pub fn skeleton(ui: &Ui, left: Pos2, width: f32, height: f32) {
    let rect = Align2::LEFT_CENTER.anchor_size(left, vec2(width, height));
    ui.painter()
        .rect_filled(rect, CornerRadius::from(height / 2.0), theme::FILL);
}
