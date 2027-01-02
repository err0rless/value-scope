//! Messages that drop out of the upper edge and disappear by themselves.

use std::time::Duration;

use eframe::egui::{
    Align2, Area, Context, Id, Order, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType,
    emath::TSTransform, pos2, vec2,
};
use vs_core::{AiTask, Tone, trf};

use crate::format::own;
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
    /// The answer that it is about. A click leads there.
    link: Option<AiTask>,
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
        self.put(ctx, tone, title, detail, None);
    }

    pub fn add_link(
        &mut self,
        ctx: &Context,
        tone: Tone,
        title: String,
        detail: String,
        task: AiTask,
    ) {
        self.put(ctx, tone, title, detail, Some(task));
    }

    fn put(
        &mut self,
        ctx: &Context,
        tone: Tone,
        title: String,
        detail: String,
        link: Option<AiTask>,
    ) {
        self.count += 1;
        // The same again only starts its time over.
        self.list.retain(|n| n.title != title || n.detail != detail);
        let least = match tone {
            Tone::Done | Tone::Info => 5.0,
            Tone::Problem => 12.0,
        };
        let letters = title.chars().count() + detail.chars().count();
        let notice = Notice {
            id: Id::new(("notice", self.count)),
            tone,
            title,
            detail,
            link,
            // Long ones take time to read.
            left: f64::max(least, letters as f64 * 0.2),
            height: 52.0,
        };
        self.list.insert(0, notice);
        self.list.truncate(MOST);
        ctx.request_repaint();
    }

    /// Returns what the user wants to read. A message about what is read already goes away.
    pub fn show(&mut self, ctx: &Context, is_read: impl Fn(&AiTask) -> bool) -> Option<AiTask> {
        let (now, is_looking) = ctx.input(|i| (i.time, i.focused));
        let passed = now - std::mem::replace(&mut self.last, now);
        let window = ctx.content_rect();
        let mut top = window.top() + TOP;
        let mut is_gone = false;
        let mut wanted = None;
        self.list.retain_mut(|notice| {
            let at = pos2(window.center().x, top);
            let (is_closed, is_hovered) = show_one(ctx, notice, at);
            if is_closed {
                wanted = wanted.take().or(notice.link.take());
            }
            top += notice.height + GAP;
            // Nobody loses a message while reading it, or while working somewhere else.
            let is_running = is_looking && !is_hovered;
            if is_running {
                notice.left -= passed.min(0.5);
            }
            let is_known = notice.link.as_ref().is_some_and(&is_read);
            let stays = !is_closed && !is_known && notice.left > 0.0;
            is_gone |= !stays;
            if stays && is_running {
                let wait = Duration::from_secs_f64(notice.left.min(0.4));
                ctx.request_repaint_after(wait);
            }
            stays
        });
        if is_gone {
            ctx.request_repaint();
            clicks::note_change(ctx);
        }
        wanted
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
        .sense(Sense::hover())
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
    // What has happened to an order can always be read, but a question is a text of the user.
    let about = match notice.link {
        Some(_) => own::told(&notice.detail),
        None => notice.detail.as_str().into(),
    };
    let has_detail = !about.is_empty();
    let detail = has_detail.then(|| text::wrapped(ui, &about, theme::regular(13.0), room, 5));
    let below = detail
        .as_ref()
        .map_or(Vec2::ZERO, |d| d.size() + vec2(0.0, 2.0));
    let words = vec2(title.size().x.max(below.x), title.size().y + below.y);
    let size = vec2(left + words.x + END, (words.y + 2.0 * SPACE).max(50.0)).ceil();
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if detail.as_ref().is_some_and(|d| d.elided) {
        response = response.on_hover_text(text::tooltip(&about));
    }
    response.widget_info(|| {
        let text = trf!("알림: {} {about}", "Notification: {} {about}", notice.title);
        WidgetInfo::labeled(WidgetType::Button, true, text.trim_end())
    });
    let touch = Touch::of(ui, &response);
    motion::scaled(ui, rect.center(), 1.0 - 0.02 * touch.press, |ui| {
        let painter = ui.painter();
        let center = pos2(rect.left() + 10.0 + ICON / 2.0, rect.center().y);
        // What hasn't worked stands on solid ink, so nobody takes it for a good message.
        let (ground, color, icon) = match notice.tone {
            Tone::Done => (theme::well(), theme::text(), Icon::Check),
            Tone::Info => (theme::well(), theme::text(), Icon::Info),
            Tone::Problem => (theme::solid(), theme::on_solid(), Icon::Warning),
        };
        painter.circle_filled(center, ICON / 2.0, ground);
        paint_icon(painter, center, 17.0, icon, color);
        let at = pos2(rect.left() + left, rect.center().y - words.y / 2.0);
        let next = at + vec2(0.0, title.size().y + 2.0);
        painter.galley(at, title, theme::text());
        if let Some(detail) = detail {
            painter.galley(next, detail, theme::muted());
        }
        let at = pos2(rect.right() - 20.0, rect.center().y);
        let color = theme::muted().lerp_to_gamma(theme::text(), touch.hover);
        painter.circle_filled(at, 11.0, touch.veil());
        // One that leads somewhere goes away by itself.
        let icon = match notice.link {
            Some(_) => Icon::Forward,
            None => Icon::Close,
        };
        paint_icon(painter, at, 10.0, icon, color);
    });
    focus_ring(ui, &response, rect.shrink(3.0), 21.0);
    (response.clicked(), response.hovered())
}
