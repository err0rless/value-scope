//! What floats at the bottom of every page: where orders go on the left, the pages in the
//! middle, the search and the questions on the right.

use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Id, Layout, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, remap_clamp, vec2,
};

use vs_core::{Link, Phrase, phrase, tr, trf};

use super::glass::{self, Look};
use super::icons::{Icon, paint_hatching, paint_icon};
use super::inside;
use super::motion::{self, Spring};
use super::page::Grid;
use super::text;
use super::widgets::{Button, Emphasis, Touch, focus_ring, ring};
use super::{COVER, within};
use crate::theme;

/// Between what floats and the lower edge of the window.
pub const GAP: f32 = 16.0;
const HEIGHT: f32 = 56.0;
/// What the bar takes from the lower end of a page.
pub const COVERED: f32 = HEIGHT + 2.0 * GAP;
/// The height of the line that says whose money is at stake.
pub const MODE_LINE: f32 = 34.0;
const TAB: f32 = 72.0;
/// The same in the smallest window.
const LEAST_TAB: f32 = 62.0;
/// Between the tabs and the edge of their bar.
const INSET: f32 = 4.0;
/// Between two bars.
const BETWEEN: f32 = 12.0;

/// The places for the mode, the tabs and the tools, which begin and end with the columns of the
/// page. The mode gets the most it can have.
pub fn places(window: Rect, tabs: usize, tools: usize) -> [Rect; 3] {
    let y = window.bottom() - GAP - HEIGHT..=window.bottom() - GAP;
    // In a small window the corners need what the tabs can do without.
    let tab = remap_clamp(window.width(), crate::LEAST[0]..=1360.0, LEAST_TAB..=TAB);
    let width = tab.round() * tabs as f32 + 2.0 * INSET;
    let middle = Rect::from_center_size(
        pos2(window.center().x.round(), 0.0),
        vec2(width.round(), 0.0),
    );
    let whole = Grid::of(window).span(0..3);
    let room = (middle.left() - BETWEEN - whole.min).max(0.0);
    let tools = tools as f32 * (HEIGHT - 2.0 * INSET) + 2.0 * INSET;
    [
        Rect::from_x_y_ranges(whole.min..=whole.min + room.min(340.0), y.clone()),
        Rect::from_x_y_ranges(middle.x_range(), y.clone()),
        Rect::from_x_y_ranges(whole.max - tools.min(room)..=whole.max, y),
    ]
}

/// The chosen one is ink and lies on a drop that flows to it.
pub fn tab_bar<T: Copy + PartialEq>(
    ui: &mut Ui,
    rect: Rect,
    current: &mut T,
    tabs: &[(T, Icon, Phrase)],
) -> bool {
    let id = Id::new("tab bar");
    glass::panel(ui.painter(), rect, Look::BAR);
    // Nothing below it can be clicked.
    ui.interact(rect, id, COVER);
    let slot = ui.painter().add(Shape::Noop);
    let radius = HEIGHT / 2.0 - INSET;
    let width = (rect.width() - 2.0 * INSET) / tabs.len() as f32;
    let place = |i: usize| {
        let left = rect.left() + INSET + width * i as f32;
        Rect::from_min_size(
            pos2(left, rect.top() + INSET),
            vec2(width, HEIGHT - 2.0 * INSET),
        )
    };
    let mut pressed = 0.0f32;
    let mut is_clicked = false;
    for (i, &(value, icon, name)) in tabs.iter().enumerate() {
        let area = place(i);
        let response = ui.interact(area, id.with(i), Sense::click());
        if response.clicked() {
            *current = value;
            is_clicked = true;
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
        let color = theme::muted().lerp_to_gamma(theme::text(), on.max(touch.hover));
        motion::scaled(ui, area.center(), 1.0 - 0.06 * touch.press, |ui| {
            let x = area.center().x;
            paint_icon(ui.painter(), pos2(x, area.top() + 17.0), 20.0, icon, color);
            let at = pos2(x, area.top() + 37.5);
            let font = theme::semibold(12.5);
            text::paint(ui, at, Align2::CENTER_CENTER, &name, font, color);
        });
        focus_ring(ui, &response, area.shrink(2.0), radius - 2.0);
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("Ctrl+{}", i + 1));
    }
    let Some(selected) = tabs.iter().position(|(value, ..)| value == current) else {
        return is_clicked;
    };
    let target = place(selected);
    let drop = motion::slide(ui.ctx(), id.with("drop"), selected, target);
    let fill = Shape::rect_filled(drop, CornerRadius::from(radius), theme::fill());
    ui.painter().set(slot, fill);
    // On its way, or under the pointer, it rises and bends what it passes.
    let way = (drop.center().x - target.center().x).abs();
    let risen = (way / 14.0).min(1.0).max(pressed);
    let drop = drop.expand2(vec2(3.0, 5.0) * risen);
    glass::lens(ui.painter(), drop, drop.height() / 2.0, risen);
    is_clicked
}

/// Where orders go, and whether the data comes from the broker.
pub struct Mode<'a> {
    pub is_live: bool,
    /// Below the name of the mode, and the same in fewer words for a narrow window.
    pub state: [&'a str; 2],
    /// Something keeps it from working.
    pub is_broken: bool,
    /// There is something with real money to stop. Orders and rules outlive its mode.
    pub can_stop: bool,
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

/// Ends everything that is live. There is one at the left end, and one above every sheet.
fn stop_button<'a>(is_live: bool) -> Button<'a> {
    let button = Button::new(tr!("모두 중지", "Stop all")).icon(Icon::Stop);
    if is_live {
        return button.emphasis(Emphasis::OnSolid);
    }
    button
}

/// The one above a sheet, on glass of its own.
pub fn stop_above(ui: &mut Ui, is_live: bool) -> Response {
    let button = stop_button(is_live);
    let size = vec2(button.wanted(ui), theme::CONTROL_HEIGHT);
    let rect = Rect::from_min_size(ui.cursor().min, size);
    let look = if is_live { Look::SOLID } else { Look::MENU };
    glass::capture(ui.painter());
    glass::panel(ui.painter(), rect, look.radius(size.y / 2.0));
    button.show(ui)
}

/// The name of a kind of money.
pub fn mode_name(is_live: bool) -> &'static str {
    if is_live {
        tr!("실거래", "Live")
    } else {
        tr!("모의투자", "Paper")
    }
}

/// A full disc stands for real money, a hatched one for what isn't real. The full one lies on
/// solid ink, so it is light there.
fn paint_mark(painter: &Painter, center: Pos2, size: f32, live: f32) {
    let radius = size / 2.0;
    if live < 1.0 {
        let color = theme::text().gamma_multiply(1.0 - live);
        let line = Stroke::new(if size > 24.0 { 1.8 } else { 1.3 }, color);
        painter.circle_stroke(center, radius - line.width / 2.0, line);
        paint_hatching(painter, center, 0.66 * radius, line);
    }
    if live > 0.0 {
        painter.circle_filled(center, radius, theme::on_solid().gamma_multiply(live));
        let color = theme::solid().gamma_multiply(live);
        paint_icon(painter, center, size * 0.5 + 1.0, Icon::Trade, color);
    }
}

/// The same mark on the page, where the full one is ink.
pub fn paint_sign(painter: &Painter, center: Pos2, size: f32, is_live: bool) {
    if is_live {
        painter.circle_filled(center, size / 2.0, theme::solid());
        paint_icon(
            painter,
            center,
            size * 0.5 + 1.0,
            Icon::Trade,
            theme::on_solid(),
        );
    } else {
        paint_mark(painter, center, size, 0.0);
    }
}

/// Which kind of money is used. The glass is full of ink while that is real. The button that
/// ends everything stands next to it as long as there is something to end. It is as wide as
/// its contents, but never wider than `most`.
pub fn mode_end(ui: &mut Ui, most: Rect, mode: &Mode) -> (Pressed, Response) {
    const ICON: f32 = 32.0;
    /// Around the icon.
    const FRONT: f32 = 12.0 + ICON + 10.0;
    let id = Id::new("mode");
    let radius = HEIGHT / 2.0;
    let edge = (HEIGHT - theme::CONTROL_HEIGHT) / 2.0;
    let stop = stop_button(mode.is_live);
    let control = if mode.can_stop {
        stop.wanted(ui) + edge + 14.0
    } else {
        22.0
    };
    let title = mode_name(mode.is_live);
    let wanted = |words: &str| {
        let words = text::line(ui, words, theme::regular(12.5)).size().x;
        FRONT + words.max(70.0) + control + 1.0
    };
    let [state, short] = mode.state;
    let is_short = wanted(state) > most.width();
    let state = if is_short { short } else { state };
    let wanted = wanted(state);
    let width = motion::follow(ui.ctx(), id.with("width"), wanted, Spring::SMOOTH);
    let rect = most.with_max_x(most.left() + within(width.round(), HEIGHT, most.width()));
    let area = rect.with_max_x(rect.right() - control);
    ui.interact(rect, id.with("bar"), COVER);
    let response = ui.interact(area, id, Sense::click());
    response.widget_info(|| {
        let text = trf!("거래 방식: {title}", "Trading mode: {title}");
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    let live = motion::on(ui.ctx(), id.with("live"), mode.is_live, Spring::SMOOTH);
    let live = live.clamp(0.0, 1.0);
    if live < 1.0 {
        glass::panel(ui.painter(), rect, Look::BAR);
    }
    if live > 0.0 {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(live);
        glass::panel(&painter, rect, Look::SOLID);
    }
    let veil = if mode.is_live {
        theme::solid_veil().gamma_multiply(touch.hover)
    } else {
        touch.veil().gamma_multiply(0.7)
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::from(radius), veil);
    motion::scaled(ui, area.center(), 1.0 - 0.02 * touch.press, |ui| {
        let center = pos2(rect.left() + 12.0 + ICON / 2.0, rect.center().y);
        paint_mark(ui.painter(), center, ICON, live);
        let left = rect.left() + FRONT;
        let width = area.right() - left;
        let at = |y: f32| pos2(left, rect.top() + y);
        let color = theme::text().lerp_to_gamma(theme::on_solid(), live);
        let font = theme::semibold(14.5);
        text::paint_elided(ui, at(20.0), width, title, font, color);
        let quiet = theme::muted().lerp_to_gamma(theme::on_solid(), live);
        let (color, font) = if mode.is_broken {
            (color, theme::semibold(12.5))
        } else {
            (quiet, theme::regular(12.5))
        };
        text::paint_elided(ui, at(37.5), width, state, font, color);
    });
    focus_ring(ui, &response, rect.shrink(2.0), radius - 2.0);
    let mut pressed = Pressed {
        is_mode: response.clicked(),
        ..Default::default()
    };
    let shown = motion::on(ui.ctx(), id.with("stop"), mode.can_stop, Spring::SMOOTH);
    if mode.can_stop {
        let size = vec2(stop.wanted(ui), theme::CONTROL_HEIGHT);
        let at = rect.right_center() - vec2(edge, 0.0);
        let place = Align2::RIGHT_CENTER.anchor_size(at, size);
        inside(ui, "stop", place, Layout::default(), |ui| {
            ui.multiply_opacity(shown.clamp(0.0, 1.0));
            let button = stop.show(ui);
            pressed.stop = button.clicked();
            pressed.stop_place = Some(button.rect);
            button.on_hover_text(if mode.is_live {
                tr!("모의투자로 돌아가고, 모든 계좌의 규칙을 멈추고, 미체결 실주문을 취소합니다.", "Returns to paper trading, stops the rules of all accounts and cancels open live orders.")
            } else {
                tr!("모든 계좌의 규칙을 멈추고, 미체결 실주문을 취소합니다.", "Stops the rules of all accounts and cancels open live orders.")
            });
        });
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    (pressed, response)
}

/// How the connection to the broker is. It stands at the left end when nothing can be ordered.
pub fn broker_end(ui: &mut Ui, most: Rect, link: &Link, state: &str) -> Response {
    /// Around the sign.
    const FRONT: f32 = 38.0;
    const TITLE: Phrase = phrase("토스증권", "Toss Securities");
    let id = Id::new("broker");
    let words = text::line(ui, state, theme::regular(12.5)).size().x;
    let title = text::line(ui, &TITLE, theme::semibold(14.5)).size().x;
    let wanted = FRONT + words.max(title) + 24.0;
    let width = motion::follow(ui.ctx(), id.with("width"), wanted, Spring::SMOOTH);
    let rect = most.with_max_x(most.left() + within(width.round(), HEIGHT, most.width()));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        let text = trf!(
            "{TITLE} {state}, 설정 열기",
            "{TITLE} {state}, open settings"
        );
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    glass::panel(ui.painter(), rect, Look::BAR);
    let round = CornerRadius::from(HEIGHT / 2.0);
    let veil = touch.veil().gamma_multiply(0.7);
    ui.painter().rect_filled(rect, round, veil);
    motion::scaled(ui, rect.center(), 1.0 - 0.02 * touch.press, |ui| {
        paint_link(ui, pos2(rect.left() + 24.0, rect.center().y), link);
        let width = rect.width() - FRONT - 18.0;
        let at = |y: f32| pos2(rect.left() + FRONT, rect.top() + y);
        let font = theme::semibold(14.5);
        text::paint_elided(ui, at(20.0), width, &TITLE, font, theme::text());
        let (color, font) = match link {
            Link::Failed(_) => (theme::text(), theme::semibold(12.5)),
            _ => (theme::muted(), theme::regular(12.5)),
        };
        text::paint_elided(ui, at(37.5), width, state, font, color);
    });
    focus_ring(ui, &response, rect.shrink(2.0), HEIGHT / 2.0 - 2.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A disc that is full and green once a connection works. What doesn't work has a cross through it.
pub fn paint_link(ui: &Ui, at: Pos2, link: &Link) {
    let painter = ui.painter();
    match link {
        Link::Missing | Link::Connecting => {
            painter.circle_stroke(at, 3.5, Stroke::new(1.5, theme::muted()));
        }
        Link::Connected => {
            painter.circle_filled(at, 4.0, theme::works());
        }
        Link::Failed(_) => {
            paint_icon(painter, at, 13.0, Icon::Warning, theme::text());
        }
    }
}

/// Says which kind of money is used and what that means, where orders and rules are made. Real
/// money stands on a band of ink.
pub fn mode_line(ui: &mut Ui, is_live: bool, about: &str) {
    const SIGN: f32 = 20.0;
    /// From the edge of the band.
    const INSET: f32 = 8.0;
    let size = vec2(ui.available_width(), MODE_LINE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let name = mode_name(is_live);
    response.widget_info(|| {
        let text = format!("{name} · {about}");
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    let live = motion::on(ui.ctx(), response.id, is_live, Spring::SMOOTH).clamp(0.0, 1.0);
    let band = CornerRadius::from(MODE_LINE / 2.0);
    ui.painter()
        .rect_filled(rect, band, theme::solid().gamma_multiply(live));
    let start = rect.left() + INSET * live;
    let center = pos2(start + SIGN / 2.0, rect.center().y);
    paint_mark(ui.painter(), center, SIGN, live);
    let left = Align2::LEFT_CENTER;
    let at = pos2(start + SIGN + 8.0, rect.center().y);
    let color = theme::text().lerp_to_gamma(theme::on_solid(), live);
    let end = text::paint(ui, at, left, name, theme::semibold(14.0), color);
    let at = pos2(end.right() + 8.0, rect.center().y);
    let room = rect.right() - INSET - at.x;
    let color = theme::muted().lerp_to_gamma(theme::on_solid(), live);
    text::paint_elided(ui, at, room, about, theme::regular(14.0), color);
}

/// The same for what is ordered now.
pub fn order_line(ui: &mut Ui, is_live: bool) {
    let about = match is_live {
        true => tr!("실제 돈으로 주문합니다", "Orders use real money"),
        false => tr!("실제 주문이 아닙니다", "Orders are not real"),
    };
    mode_line(ui, is_live, about);
}

/// What the assistant is doing.
pub struct Asking {
    /// How long it has been working.
    pub seconds: Option<u64>,
    /// There is an answer that nobody has looked at.
    pub is_unread: bool,
}

/// What can be opened from everywhere.
pub struct Tools {
    pub search: Response,
    /// Missing without an assistant.
    pub question: Option<Response>,
}

/// The search and the questions to the assistant, each as an icon on the same glass.
pub fn tool_bar(ui: &mut Ui, rect: Rect, asking: Option<&Asking>) -> Tools {
    glass::panel(ui.painter(), rect, Look::BAR);
    ui.interact(rect, Id::new("tool bar"), COVER);
    let side = HEIGHT - 2.0 * INSET;
    let place = |i: usize| {
        let at = rect.min + vec2(INSET + side * i as f32, INSET);
        Rect::from_min_size(at, Vec2::splat(side))
    };
    let search = tool(
        ui,
        place(0),
        Icon::Search,
        tr!("종목 검색", "Search stocks"),
        |_, _| {},
    );
    let question = asking.map(|asking| {
        let name = match asking {
            Asking {
                seconds: Some(_), ..
            } => tr!("AI에 질문, 답변 작성 중", "Ask AI, writing an answer"),
            Asking {
                is_unread: true, ..
            } => tr!("AI에 질문, 새 답변 있음", "Ask AI, new answer"),
            _ => tr!("AI에 질문", "Ask AI"),
        };
        tool(ui, place(1), Icon::Sparkle, name, |ui, center| {
            if let Some(seconds) = asking.seconds {
                // A hand goes around it once a minute while it works.
                let share = (seconds % 60) as f32 / 60.0;
                inside(ui, "time", rect, Layout::default(), |ui| {
                    ring(ui, center, 18.0, share, theme::text());
                });
            } else if asking.is_unread {
                let at = center + vec2(11.0, -10.0);
                ui.painter().circle_filled(at, 4.5, theme::text());
            }
        })
    });
    Tools {
        search: search.on_hover_text(tr!("종목 검색 · Ctrl+F", "Search stocks · Ctrl+F")),
        question: question
            .map(|question| question.on_hover_text(tr!("AI에 질문 · Ctrl+J", "Ask AI · Ctrl+J"))),
    }
}

fn tool(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    name: &str,
    add: impl FnOnce(&mut Ui, Pos2),
) -> Response {
    let response = ui.interact(rect, Id::new(("tool", icon as u8)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    let touch = Touch::of(ui, &response);
    let (center, radius) = (rect.center(), rect.width() / 2.0);
    ui.painter().circle_filled(center, radius, touch.veil());
    motion::scaled(ui, center, 1.0 - 0.06 * touch.press, |ui| {
        paint_icon(ui.painter(), center, 20.0, icon, theme::text());
        add(ui, center);
    });
    focus_ring(ui, &response, rect.shrink(2.0), radius - 2.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A capsule of glass that floats above a page and starts something. What is below it has to
/// be captured before. It stays pressed while that is shown.
pub fn capsule(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    text: &str,
    name: &str,
    is_on: bool,
) -> Response {
    let radius = rect.height() / 2.0;
    let response = ui.interact(rect, Id::new("capsule"), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, is_on, name));
    let touch = Touch::of(ui, &response);
    let on = motion::on(ui.ctx(), response.id.with("on"), is_on, Spring::QUICK);
    glass::panel(ui.painter(), rect, Look::BAR.radius(radius));
    let fill = touch.veil().lerp_to_gamma(theme::fill_hover(), on);
    ui.painter()
        .rect_filled(rect, CornerRadius::from(radius), fill);
    motion::scaled(ui, rect.center(), 1.0 - 0.03 * touch.press, |ui| {
        let galley = text::number(ui, text, theme::semibold(14.0));
        let content = 22.0 + galley.size().x;
        let left = rect.center().x - content / 2.0;
        let at = pos2(left + 8.0, rect.center().y);
        paint_icon(ui.painter(), at, 16.0, icon, theme::text());
        let at = pos2(left + 22.0, rect.center().y);
        text::put(ui.painter(), at, Align2::LEFT_CENTER, galley, theme::text());
    });
    focus_ring(ui, &response, rect.shrink(1.0), radius - 1.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// How wide such a capsule is.
pub fn capsule_width(ui: &Ui, text: &str) -> f32 {
    (text::line(ui, text, theme::semibold(14.0)).size().x + 22.0 + 30.0).round()
}
