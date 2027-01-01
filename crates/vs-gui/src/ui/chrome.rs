//! What floats at the bottom of every page: where orders go on the left, the pages in the
//! middle and the search on the right.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, WidgetType, lerp, pos2, vec2,
};

use super::glass::{self, Look};
use super::icons::{Icon, paint_hatching, paint_icon};
use super::inside;
use super::motion::{self, Spring};
use super::text;
use super::widgets::{Button, Emphasis, Touch, focus_ring};
use crate::theme;

/// Between what floats and the edges of the window.
pub const GAP: f32 = 12.0;
const HEIGHT: f32 = 56.0;
/// What the bar takes from the lower end of a page.
pub const COVERED: f32 = HEIGHT + 2.0 * GAP;
const TAB: f32 = 72.0;
/// Between the tabs and the edge of their bar.
const INSET: f32 = 4.0;

/// The places for the mode, the tabs and the search. The mode gets the most it can have.
pub fn places(window: Rect, tabs: usize) -> [Rect; 3] {
    let y = window.bottom() - GAP - HEIGHT..=window.bottom() - GAP;
    let width = TAB * tabs as f32 + 2.0 * INSET;
    let middle = Rect::from_center_size(
        pos2(window.center().x.round(), 0.0),
        vec2(width.round(), 0.0),
    );
    let room = middle.left() - window.left() - 2.0 * GAP;
    let left = window.left() + GAP;
    let right = window.right() - GAP;
    [
        Rect::from_x_y_ranges(left..=left + room.min(340.0), y.clone()),
        Rect::from_x_y_ranges(middle.x_range(), y.clone()),
        Rect::from_x_y_ranges(right - room.min(232.0)..=right, y),
    ]
}

/// The chosen one has the accent color and lies on a drop that flows to it.
pub fn tab_bar<T: Copy + PartialEq>(
    ui: &mut Ui,
    rect: Rect,
    current: &mut T,
    tabs: &[(T, Icon, &str)],
) {
    let id = Id::new("tab bar");
    glass::panel(ui.painter(), rect, Look::BAR.radius(HEIGHT / 2.0));
    // Nothing below it can be clicked.
    ui.interact(rect, id, Sense::click_and_drag());
    let slot = ui.painter().add(Shape::Noop);
    let radius = HEIGHT / 2.0 - INSET;
    let place = |i: usize| {
        let left = rect.left() + INSET + TAB * i as f32;
        Rect::from_min_size(
            pos2(left, rect.top() + INSET),
            vec2(TAB, HEIGHT - 2.0 * INSET),
        )
    };
    let mut pressed = 0.0f32;
    for (i, &(value, icon, name)) in tabs.iter().enumerate() {
        let area = place(i);
        let response = ui.interact(area, id.with(i), Sense::click());
        if response.clicked() {
            *current = value;
        }
        let selected = *current == value;
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, name)
        });
        let touch = Touch::of(ui, &response);
        if selected {
            pressed = touch.press;
        }
        let on = motion::on(ui.ctx(), id.with(("on", i)), selected, Spring::QUICK);
        let color = theme::MUTED
            .lerp_to_gamma(theme::TEXT, touch.hover)
            .lerp_to_gamma(theme::ACCENT, on);
        motion::scaled(ui, area.center(), 1.0 - 0.06 * touch.press, |ui| {
            let x = area.center().x;
            paint_icon(ui.painter(), pos2(x, area.top() + 17.0), 19.0, icon, color);
            let at = pos2(x, area.top() + 37.0);
            let font = theme::semibold(12.0);
            text::paint(ui, at, Align2::CENTER_CENTER, name, font, color);
        });
        focus_ring(ui, &response, area.shrink(2.0), radius - 2.0);
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("Ctrl+{}", i + 1));
    }
    let Some(selected) = tabs.iter().position(|(value, ..)| value == current) else {
        return;
    };
    let target = place(selected);
    let drop = motion::slide(ui.ctx(), id.with("drop"), target, rect.min);
    let round = CornerRadius::from(radius);
    let edge = Stroke::new(0.75, Color32::from_white_alpha(0x2c));
    let fill = Shape::Vec(vec![
        Shape::rect_filled(drop, round, theme::FILL_HOVER),
        Shape::rect_stroke(drop, round, edge, StrokeKind::Inside),
    ]);
    ui.painter().set(slot, fill);
    // On its way, or under the pointer, it rises and bends what it passes.
    let way = (drop.center().x - target.center().x).abs();
    let risen = (way / 14.0).min(1.0).max(pressed);
    let drop = drop.expand2(vec2(3.0, 5.0) * risen);
    glass::lens(ui.painter(), drop, drop.height() / 2.0, risen);
}

/// Where orders go, and whether the data comes from the broker.
pub struct Mode<'a> {
    pub is_live: bool,
    /// Below the name of the mode.
    pub state: &'a str,
    /// Something keeps it from working.
    pub is_broken: bool,
}

/// What happened in the left end.
#[derive(Default)]
pub struct Pressed {
    /// The user wants to know about the mode, or change it.
    pub is_mode: bool,
    pub stop: bool,
    /// Where the button is that stops everything.
    pub stop_place: Option<Rect>,
}

/// Ends live trading. There is one at the left end, and one above every sheet.
pub fn stop_button<'a>() -> Button<'a> {
    Button::new("모두 중지")
        .icon(Icon::Stop)
        .emphasis(Emphasis::Live)
}

/// While real money is used all of it is amber, with the button that ends everything.
/// Paper trading has the hatching that stands for what is not real. It is as wide as its
/// contents, but never wider than `most`.
pub fn mode_end(ui: &mut Ui, most: Rect, mode: &Mode) -> (Pressed, Response) {
    const ICON: f32 = 36.0;
    /// Around the icon.
    const FRONT: f32 = 10.0 + ICON + 11.0;
    let id = Id::new("mode");
    let radius = HEIGHT / 2.0;
    let edge = (HEIGHT - theme::CONTROL_HEIGHT) / 2.0;
    let stop = stop_button();
    let control = if mode.is_live {
        stop.wanted(ui) + edge + 14.0
    } else {
        24.0
    };
    let words = text::line(ui, mode.state, theme::regular(12.5)).size().x;
    let wanted = FRONT + words.max(84.0) + control + 1.0;
    let width = motion::follow(ui.ctx(), id.with("width"), wanted, Spring::SMOOTH);
    let rect = most.with_max_x(most.left() + width.round().clamp(HEIGHT, most.width()));
    let area = rect.with_max_x(rect.right() - control);
    ui.interact(rect, id.with("bar"), Sense::click_and_drag());
    let response = ui.interact(area, id, Sense::click());
    let title = if mode.is_live {
        "실거래"
    } else {
        "모의투자"
    };
    response.widget_info(|| {
        let text = format!("거래 방식: {title}");
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    let live = motion::on(ui.ctx(), id.with("live"), mode.is_live, Spring::SMOOTH);
    let live = live.clamp(0.0, 1.0);
    glass::panel(ui.painter(), rect, Look::BAR.radius(radius));
    let round = CornerRadius::from(radius);
    if live > 0.0 {
        // It flows out of the icon.
        let wash = rect.with_max_x(rect.left() + lerp(HEIGHT..=rect.width(), live));
        let color = theme::LIVE.gamma_multiply(LIVE_COVER * (3.0 * live).min(1.0));
        ui.painter().rect_filled(wash, round, color);
        let line = Stroke::new(1.5, theme::LIVE.gamma_multiply(live));
        ui.painter()
            .rect_stroke(rect, round, line, StrokeKind::Inside);
    }
    ui.painter()
        .rect_filled(rect, round, touch.veil().gamma_multiply(0.7));
    motion::scaled(ui, area.center(), 1.0 - 0.02 * touch.press, |ui| {
        let center = pos2(rect.left() + 10.0 + ICON / 2.0, rect.center().y);
        let painter = ui.painter();
        let paper = Rect::from_center_size(center, Vec2::splat(ICON));
        painter.circle_filled(center, ICON / 2.0, theme::LIVE.gamma_multiply(live));
        if live < 1.0 {
            let line = theme::MUTED.gamma_multiply(1.0 - live);
            painter.circle_stroke(center, ICON / 2.0 - 0.75, Stroke::new(1.5, line));
            let inner = paper.shrink(8.5);
            paint_hatching(painter, inner, line, 5.0);
        }
        if live > 0.0 {
            let color = theme::ON_LIVE.gamma_multiply(live);
            paint_icon(painter, center, 18.0, Icon::Trade, color);
        }
        let left = rect.left() + FRONT;
        let width = area.right() - left;
        let at = |y: f32| pos2(left, rect.top() + y);
        let color = if mode.is_live {
            theme::LIVE
        } else {
            theme::TEXT
        };
        text::paint_elided(ui, at(20.0), width, title, theme::semibold(14.0), color);
        let color = if mode.is_broken {
            theme::CAUTION
        } else {
            theme::MUTED
        };
        text::paint_elided(ui, at(38.0), width, mode.state, theme::regular(12.5), color);
    });
    focus_ring(ui, &response, rect.shrink(2.0), radius - 2.0);
    let mut pressed = Pressed {
        is_mode: response.clicked(),
        ..Default::default()
    };
    if mode.is_live {
        let size = vec2(stop.wanted(ui), theme::CONTROL_HEIGHT);
        let at = rect.right_center() - vec2(edge, 0.0);
        let place = Align2::RIGHT_CENTER.anchor_size(at, size);
        inside(ui, "stop", place, Layout::default(), |ui| {
            ui.multiply_opacity(live);
            let button = stop.show(ui);
            pressed.stop = button.clicked();
            pressed.stop_place = Some(button.rect);
            button.on_hover_text(
                "모의투자로 돌아가고, 규칙을 모두 멈추고, 미체결 실주문을 취소합니다.",
            );
        });
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    (pressed, response)
}

/// How much amber lies on the glass while real money is used.
pub const LIVE_COVER: f32 = 0.16;

/// Says which kind of money is used, at the top of everything that can make an order.
pub fn mode_band(ui: &mut Ui, is_live: bool) {
    const BAND: f32 = 28.0;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), BAND), Sense::hover());
    let text = if is_live {
        "실거래 · 실제 돈으로 주문합니다"
    } else {
        "모의투자 · 실제 주문이 아닙니다"
    };
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    let round = CornerRadius::from(BAND / 2.0);
    let galley = text::line(ui, text, theme::semibold(12.5));
    let painter = ui.painter();
    if is_live {
        painter.rect_filled(rect, round, theme::LIVE);
        let whole = galley.size().x + 22.0;
        let left = pos2(rect.center().x - whole / 2.0, rect.center().y);
        let at = left + vec2(7.0, 0.0);
        paint_icon(painter, at, 15.0, Icon::Trade, theme::ON_LIVE);
        let at = left + vec2(22.0, 0.0);
        text::put(painter, at, Align2::LEFT_CENTER, galley, theme::ON_LIVE);
        return;
    }
    painter.rect_filled(rect, round, theme::FILL);
    let half = galley.size().x / 2.0 + 14.0;
    let color = Color32::from_white_alpha(0x2a);
    for part in [
        rect.with_max_x(rect.center().x - half),
        rect.with_min_x(rect.center().x + half),
    ] {
        // The round ends stay free.
        let part = part.shrink2(vec2(10.0, 8.0));
        if part.width() > 0.0 {
            paint_hatching(painter, part, color, 6.0);
        }
    }
    text::put(
        painter,
        rect.center(),
        Align2::CENTER_CENTER,
        galley,
        theme::TEXT,
    );
}

/// Opens the search.
pub fn search_end(ui: &mut Ui, rect: Rect) -> Response {
    const ICON: f32 = 36.0;
    let id = Id::new("search end");
    let radius = HEIGHT / 2.0;
    ui.interact(rect, id.with("bar"), Sense::click_and_drag());
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "종목 검색"));
    let touch = Touch::of(ui, &response);
    glass::panel(ui.painter(), rect, Look::BAR.radius(radius));
    let round = CornerRadius::from(radius);
    ui.painter()
        .rect_filled(rect, round, touch.veil().gamma_multiply(0.7));
    motion::scaled(ui, rect.center(), 1.0 - 0.02 * touch.press, |ui| {
        let center = pos2(rect.left() + 10.0 + ICON / 2.0, rect.center().y);
        let painter = ui.painter();
        painter.circle_filled(center, ICON / 2.0, theme::FILL_HOVER);
        paint_icon(painter, center, 18.0, Icon::Search, theme::TEXT);
        let left = center.x + ICON / 2.0 + 11.0;
        let width = rect.right() - 16.0 - left;
        let at = |y: f32| pos2(left, rect.top() + y);
        let font = theme::semibold(14.0);
        text::paint_elided(ui, at(20.0), width, "종목 검색", font, theme::TEXT);
        let font = theme::regular(12.5);
        text::paint_elided(
            ui,
            at(38.0),
            width,
            "이름, 코드 · Ctrl+K",
            font,
            theme::MUTED,
        );
    });
    focus_ring(ui, &response, rect.shrink(2.0), radius - 2.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A line of amber along the window while real money is used.
pub fn live_edge(ui: &Ui, window: Rect, is_live: bool) {
    let t = motion::on(ui.ctx(), Id::new("live edge"), is_live, Spring::SMOOTH);
    if t <= 0.01 {
        return;
    }
    let painter = ui.painter();
    for (width, strength) in [(10.0, 0.05), (6.0, 0.09), (2.0, 1.0)] {
        let line = Stroke::new(width, theme::LIVE.gamma_multiply(strength * t.min(1.0)));
        painter.rect_stroke(window, 0.0, line, StrokeKind::Inside);
    }
}
