//! An article: its title, how important it is and why, and the stocks that it names.

use std::sync::Arc;

use eframe::egui::{
    Align2, CursorIcon, FontId, Galley, Layout, Rect, Response, Sense, Ui, WidgetInfo, WidgetType,
    pos2, vec2,
};
use vs_core::{News, Origin, Symbol, tr, trf};

use crate::app::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::inside;
use crate::ui::page::{self, Grid};
use crate::ui::text;
use crate::ui::widgets::{Touch, focus_ring, more, more_width, put_tag};

/// Around an article in a column.
const AROUND: f32 = 10.0;
/// The line below the title.
const LINE: f32 = 24.0;
const STOCKS: f32 = 30.0;

/// The one thing to read if there is time for only one. `group` is the name of what it belongs
/// to, and `has_stocks` whether it leads to the stocks that it names.
pub fn lead(
    ui: &mut Ui,
    cx: &mut Cx,
    grid: &Grid,
    news: &News,
    group: Option<&str>,
    has_stocks: bool,
) {
    const SIZE: f32 = 15.0;
    let top = ui.cursor().min;
    let width = ui.available_width();
    let font = theme::semibold(grid.headline());
    let title = text::wrapped(ui, &news.title, font, width, 3);
    let is_cut = title.elided;
    let summary = news.summary.as_deref().filter(|s| !s.trim().is_empty());
    let summary = summary.map(|s| {
        let font = theme::regular(16.0);
        text::wrapped(ui, s, font, width.min(680.0), 3)
    });
    let line = title.size().y + 21.0;
    let below = line + 23.0;
    let height = below + summary.as_ref().map_or(0.0, |s| s.size().y + 6.0);
    let rect = Rect::from_min_size(top, vec2(width, height));
    let id = ui.id().with(("story", &news.id));
    let lit = rect.expand2(vec2(page::ROW_INSET, 8.0));
    let response = ui.interact(lit, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, &news.title));
    ui.allocate_rect(rect, Sense::hover());
    // It gets lighter like the rows below.
    let light = Touch::of(ui, &response).light();
    ui.painter().rect_filled(lit, theme::RADIUS, light);
    ui.painter().galley(top, title, theme::text());
    let y = top.y + line;
    let mut left = paint_importance(ui, top.x, y, news.importance);
    if let Some(group) = group {
        let (at, font) = (pos2(left, y), theme::semibold(SIZE));
        let (place, _) = text::paint_elided(ui, at, 0.5 * width, group, font, theme::text());
        left = place.right() + 8.0;
    }
    let (about, font) = (about(cx, news, group), theme::regular(SIZE));
    let room = rect.right() - left - 60.0;
    let at = pos2(left, y);
    let (place, _) = text::paint_elided(ui, at, room, &about, font, theme::muted());
    if news.origin == Origin::Sample {
        put_tag(ui, pos2(place.right() + 8.0, y), tr!("예시", "Sample"));
    }
    if let Some(summary) = summary {
        ui.painter()
            .galley(top + vec2(0.0, below), summary, theme::text());
    }
    focus_ring(ui, &response, lit.shrink(1.0), theme::RADIUS);
    open_on_click(cx, response, news, is_cut);
    if has_stocks && !news.symbols.is_empty() {
        ui.add_space(8.0);
        let size = vec2(width, 32.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        stocks(ui, cx, news, rect);
    }
}

/// An article in a column: its title, in two lines if it is long, what is known about it, and
/// the stocks that it names.
#[derive(Clone, Copy)]
pub struct Cell<'a> {
    pub news: &'a News,
    pub look: Look,
    /// The name of what it belongs to. It stands above it already, and isn't said again.
    pub group: Option<&'a str>,
    /// Not where each stock has a place of its own.
    pub has_stocks: bool,
}

/// How much a title wants to be seen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The first one of a group.
    First,
    Strong,
    Plain,
}

impl Look {
    fn font(self) -> FontId {
        match self {
            Self::First => theme::semibold(15.5),
            Self::Strong => theme::semibold(15.0),
            Self::Plain => theme::regular(15.0),
        }
    }
}

impl Cell<'_> {
    fn title(&self, ui: &Ui, width: f32) -> Arc<Galley> {
        text::wrapped(ui, &self.news.title, self.look.font(), width, 2)
    }

    fn names_stocks(&self) -> bool {
        self.has_stocks && !self.news.symbols.is_empty()
    }

    fn height_with(&self, title: f32) -> f32 {
        let stocks = if self.names_stocks() { STOCKS } else { 0.0 };
        title + LINE + stocks + 2.0 * AROUND
    }

    pub fn height(&self, ui: &Ui, width: f32) -> f32 {
        self.height_with(self.title(ui, width).size().y)
    }

    pub fn show(&self, ui: &mut Ui, cx: &mut Cx) {
        let news = self.news;
        let title = self.title(ui, ui.available_width());
        let (size, is_cut) = (title.size(), title.elided);
        let height = self.height_with(size.y);
        let about = about(cx, news, self.group);
        let mut place = Rect::NOTHING;
        let response = page::row(ui, &news.id, height, &news.title, |ui, rect, _| {
            place = rect;
            let at = rect.min + vec2(0.0, AROUND);
            ui.painter().galley(at, title, theme::text());
            let y = at.y + size.y + 13.0;
            let left = paint_importance(ui, rect.left(), y, news.importance);
            let room = rect.right() - left;
            let font = theme::regular(13.5);
            text::paint_elided(ui, pos2(left, y), room, &about, font, theme::muted());
        });
        open_on_click(cx, response, news, is_cut);
        if self.names_stocks() {
            let bottom = place.bottom() - AROUND;
            let line = place.with_min_y(bottom - STOCKS).with_max_y(bottom);
            stocks(ui, cx, news, line);
        }
    }
}

/// `is_cut` is whether something of the title is missing.
fn open_on_click(cx: &mut Cx, response: Response, news: &News, is_cut: bool) {
    let has_page = !news.url.is_empty();
    let hint = if has_page {
        tr!("브라우저에서 원문 열기", "Open the original in the browser")
    } else {
        tr!(
            "예시 기사라서 열 수 있는 원문이 없습니다.",
            "A sample article has no original to open."
        )
    };
    if has_page && response.clicked() {
        cx.act(Act::Browse(news.url.clone()));
    }
    let response = if has_page {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    let title = is_cut.then(|| format!("{}\n", news.title));
    let title = title.unwrap_or_default();
    response.on_hover_text(trf!(
        "{title}중요도 {} / 100\n{hint}",
        "{title}Importance {} / 100\n{hint}",
        news.importance
    ));
}

/// What the line below a title says: how old the article is, why it is important, and who has
/// written it.
fn about(cx: &Cx, news: &News, group: Option<&str>) -> String {
    let age = news.at.map(|at| format::ago(cx.now, at));
    let reasons = news.reasons.iter().filter(|r| Some(r.as_str()) != group);
    let parts = age.into_iter().chain(reasons.cloned());
    let parts: Vec<String> = parts.chain([news.publisher.clone()]).collect();
    parts.join(" · ")
}

/// How important something is, in four steps.
pub fn step(importance: u8) -> usize {
    match importance {
        85.. => 4,
        70.. => 3,
        45.. => 2,
        _ => 1,
    }
}

/// The same as so many bars before the words about it. Returns where those begin.
fn paint_importance(ui: &Ui, left: f32, y: f32, importance: u8) -> f32 {
    const STEP: f32 = 4.5;
    let lit = step(importance);
    for i in 0..4 {
        let height = 4.0 + i as f32 * 2.2;
        let x = left + i as f32 * STEP;
        let bar = Rect::from_min_max(pos2(x, y + 5.0 - height), pos2(x + 2.5, y + 5.0));
        let color = if i < lit {
            theme::data()
        } else {
            theme::track()
        };
        ui.painter().rect_filled(bar, 1.0, color);
    }
    left + 4.0 * STEP + 6.0
}

/// The stocks that an article names, each of which opens its page. As many as fit.
fn stocks(ui: &mut Ui, cx: &mut Cx, news: &News, place: Rect) {
    const SPACE: f32 = 16.0;
    const MOST: usize = 4;
    let store = cx.store;
    let mut named: Vec<&Symbol> = Vec::new();
    for symbol in &news.symbols {
        if named.len() < MOST && !named.contains(&symbol) {
            named.push(symbol);
        }
    }
    let mut left = place.left();
    for symbol in named {
        let width = more_width(ui, store.name(symbol)).min(place.width());
        if left + width > place.right() + 0.5 {
            return;
        }
        let at = pos2(left, place.center().y);
        let rect = Align2::LEFT_CENTER.anchor_size(at, vec2(width, 32.0));
        left += width + SPACE;
        let salt = ("stock", &news.id, symbol);
        let is_clicked = inside(ui, salt, rect, Layout::default(), |ui| {
            let name = trf!("{} 종목 보기", "{}, open stock page", store.name(symbol));
            more(ui, store.name(symbol), &name).clicked()
        });
        if is_clicked {
            cx.act(Act::Open(symbol.clone()));
        }
    }
}
