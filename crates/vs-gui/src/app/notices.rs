//! Messages that drop out of the upper edge and disappear by themselves.

use std::time::Duration;

use eframe::egui::{
    Align2, Area, Context, Id, Order, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType,
    emath::TSTransform, pos2, vec2,
};
use vs_core::Tone;

use crate::theme;
use crate::ui::clicks;
use crate::ui::glass::{self, Look};
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::motion::{self, Spring};
use crate::ui::text;
use crate::ui::widgets::{Touch, focus_ring};

const TOP: f32 = 12.0;
const GAP: f32 = 8.0;
/// More than these would hide the page.
const MOST: usize = 3;

struct Notice {
    id: Id,
    tone: Tone,
    title: String,
    /// What it means. May be empty.
    detail: String,
    /// Seconds that it can still be seen.
    left: f64,
    height: f32,
}

#[derive(Default)]
pub(super) struct Notices {
    /// The newest one first.
    list: Vec<Notice>,
    count: u64,
    last: f64,
}

impl Notices {
    pub fn add(&mut self, ctx: &Context, tone: Tone, title: String, detail: String) {
        self.count += 1;
        // The same again only starts its time over.
        self.list.retain(|n| n.title != title || n.detail != detail);
        let seconds = match tone {
            Tone::Done | Tone::Info => 5.0,
            Tone::Problem => 12.0,
        };
        let notice = Notice {
            id: Id::new(("notice", self.count)),
            tone,
            title,
            detail,
            left: seconds,
            height: 52.0,
        };
        self.list.insert(0, notice);
        self.list.truncate(MOST);
        ctx.request_repaint();
    }

    pub fn show(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let passed = now - std::mem::replace(&mut self.last, now);
        let window = ctx.content_rect();
        let mut top = window.top() + TOP;
        let mut is_gone = false;
        self.list.retain_mut(|notice| {
            let at = pos2(window.center().x, top);
            let (is_closed, is_hovered) = show_one(ctx, notice, at);
            top += notice.height + GAP;
            // Nobody loses a message while reading it.
            if !is_hovered {
                notice.left -= passed.min(0.5);
            }
            let stays = !is_closed && notice.left > 0.0;
            is_gone |= !stays;
            if stays && !is_hovered {
                let wait = Duration::from_secs_f64(notice.left.min(0.4));
                ctx.request_repaint_after(wait);
            }
            stays
        });
        if is_gone {
            ctx.request_repaint();
            clicks::note_change(ctx);
        }
    }
}

/// Returns whether it was clicked and whether the pointer is on it.
fn show_one(ctx: &Context, notice: &mut Notice, at: eframe::egui::Pos2) -> (bool, bool) {
    let id = notice.id;
    // It makes room for newer ones.
    let way = vec2(0.0, motion::lag(ctx, id.with("y"), at.y, Spring::SMOOTH));
    let from = Rect::from_center_size(at + vec2(0.0, 6.0), vec2(80.0, 12.0));
    let shown = Area::new(id)
        .order(Order::Tooltip)
        .fade_in(false)
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(at)
        .show(ctx, |ui| {
            glass::capture(ui.painter());
            motion::moved(ui, TSTransform::from_translation(way), |ui| {
                let look = Look::MENU.radius(24.0);
                motion::emerge(ui, id.with("drop"), Some(from), look, |ui| {
                    message(ui, notice)
                })
            })
        });
    notice.height = shown.response.rect.height();
    shown.inner
}

fn message(ui: &mut Ui, notice: &Notice) -> (bool, bool) {
    const WIDEST: f32 = 460.0;
    const ICON: f32 = 32.0;
    const SPACE: f32 = 11.0;
    const END: f32 = 38.0;
    let left = 10.0 + ICON + SPACE;
    let room = WIDEST - left - END;
    let title = text::wrapped(ui, &notice.title, theme::semibold(14.0), room, 2);
    let has_detail = !notice.detail.is_empty();
    let detail =
        has_detail.then(|| text::wrapped(ui, &notice.detail, theme::regular(13.0), room, 5));
    let below = detail
        .as_ref()
        .map_or(Vec2::ZERO, |d| d.size() + vec2(0.0, 2.0));
    let words = vec2(title.size().x.max(below.x), title.size().y + below.y);
    let size = vec2(left + words.x + END, (words.y + 2.0 * SPACE).max(50.0)).ceil();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        let text = format!("알림: {} {}", notice.title, notice.detail);
        WidgetInfo::labeled(WidgetType::Button, true, text.trim_end())
    });
    let touch = Touch::of(ui, &response);
    let (fill, color, icon) = match notice.tone {
        Tone::Done => (theme::ACCENT, theme::ON_ACCENT, Icon::Check),
        Tone::Info => (theme::FILL_PRESSED, theme::TEXT, Icon::Info),
        Tone::Problem => (theme::CAUTION, theme::ON_LIVE, Icon::Warning),
    };
    let painter = ui.painter();
    let center = pos2(rect.left() + 10.0 + ICON / 2.0, rect.center().y);
    painter.circle_filled(center, ICON / 2.0, fill);
    paint_icon(painter, center, 17.0, icon, color);
    let at = pos2(rect.left() + left, rect.center().y - words.y / 2.0);
    let next = at + vec2(0.0, title.size().y + 2.0);
    painter.galley(at, title, theme::TEXT);
    if let Some(detail) = detail {
        painter.galley(next, detail, theme::MUTED);
    }
    let at = pos2(rect.right() - 20.0, rect.center().y);
    let color = theme::MUTED.lerp_to_gamma(theme::TEXT, touch.hover);
    painter.circle_filled(at, 11.0, touch.veil());
    paint_icon(painter, at, 10.0, Icon::Close, color);
    focus_ring(ui, &response, rect.shrink(3.0), 21.0);
    (response.clicked(), response.hovered())
}
