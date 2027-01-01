//! News by topic, with how important they are and why. The most important one comes first and
//! large.

use std::sync::Arc;

use eframe::egui::{
    Align, Align2, CursorIcon, Galley, Layout, Rect, Response, Sense, Ui, WidgetInfo, WidgetType,
    pos2, vec2,
};
use vs_core::{AiJob, AiTask, Link, News, Origin, Source, Store, Symbol, Topic};

use super::ai::{self, Ask, Place};
use super::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::chrome;
use crate::ui::glass;
use crate::ui::inside;
use crate::ui::motion;
use crate::ui::page::{self, Grid, SECTION};
use crate::ui::text;
use crate::ui::widgets::{Choice, Touch, focus_ring, more, more_width, put_tag, words};

#[derive(Default)]
pub(super) struct State {
    topic: Option<Topic>,
    order: By,
    /// What the news mean for the stocks of the user stands above them.
    is_briefed: bool,
}

impl State {
    pub fn brief(&mut self) {
        self.is_briefed = true;
    }

    pub fn has_briefing(&self) -> bool {
        self.is_briefed
    }

    /// Where the list stands among all that can be chosen, in the order of the words.
    fn place(&self) -> usize {
        let topic = self.topic.map_or(0, |topic| 1 + topic as usize);
        2 * topic + self.order as usize
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum By {
    #[default]
    Importance,
    Time,
}

const ASK: &str = "내 종목 브리핑";

/// An empty list has a reason while the source can't be reached.
pub(super) fn why_empty(store: &Store, otherwise: &str) -> String {
    match store.link(Source::News) {
        Link::Failed(why) => format!("뉴스를 받지 못했습니다. {why}"),
        Link::Connecting => "뉴스를 받고 있습니다.".into(),
        Link::Missing | Link::Connected => otherwise.into(),
    }
}

/// What of the news is shown, in that order.
pub(super) fn chosen<'a>(store: &'a Store, state: &State) -> Vec<&'a News> {
    let is_listed = |n: &&News| state.topic.is_none_or(|topic| n.topics.contains(&topic));
    let mut list: Vec<&News> = store.news.iter().filter(is_listed).collect();
    match state.order {
        By::Importance => {
            list.sort_by_key(|n| (std::cmp::Reverse(n.importance), std::cmp::Reverse(n.at)));
        }
        By::Time => list.sort_by_key(|n| std::cmp::Reverse(n.at)),
    }
    list
}

/// The first one large, three beside it, and the others below in the same three columns.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    const BESIDE: usize = 3;
    let (place, topic) = (state.place(), state.topic);
    let salt = ("news", topic.map(|t| t as u8));
    let capsule = page::scroll(ui, salt, window, 0..3, |ui, grid| {
        let id = ui.id().with("news");
        let list = chosen(cx.store, state);
        let job = briefing_job(cx.store, state);
        let first = list.first().filter(|_| job.is_none());
        // What is large isn't repeated.
        let others = &list[usize::from(first.is_some())..];
        let (beside, below) = others.split_at(others.len().min(BESIDE));
        let capsule = page::columns(ui, grid, [2, 1], |[main, side]| {
            let line = page::first_line(main, grid);
            if cx.store.news.is_empty() {
                page::label(main, line, "뉴스", "", false);
            } else {
                topics(main, cx, state, line);
            }
            if let Some(job) = job {
                briefing(main, cx, state, job);
            }
            if !beside.is_empty() {
                page::section(side, "이어서 볼 뉴스", |ui| orders(ui, state));
            }
            motion::swap(main, id, [place, state.place()], |main| {
                match first {
                    Some(news) => story(main, cx, grid, news),
                    None if job.is_none() => nothing(main, cx, grid, topic),
                    None => {}
                }
                for news in beside {
                    cell(side, cx, news, true);
                }
            });
            let can_ask = ai::is_on(cx.store) && job.is_none() && !list.is_empty();
            can_ask.then(|| {
                let size = vec2(chrome::capsule_width(main, ASK), 36.0);
                Align2::RIGHT_CENTER.anchor_size(line.right_center(), size)
            })
        });
        if !below.is_empty() {
            ui.add_space(SECTION - 9.0);
            motion::swap(ui, id.with("below"), [place, state.place()], |ui| {
                cells(ui, cx, grid, below);
            });
        }
        capsule
    });
    let Some(rect) = capsule else {
        return;
    };
    glass::capture(ui.painter());
    let ask = Ask {
        text: ASK,
        name: "AI로 내 종목 브리핑",
        task: AiTask::Briefing,
        is_open: false,
    };
    if ask.float(ui, cx, rect) {
        state.is_briefed = true;
    }
}

/// What they are about, with how many there are of each.
fn topics(ui: &mut Ui, cx: &Cx, state: &mut State, line: Rect) {
    let news = &cx.store.news;
    let count = |topic| news.iter().filter(|n| n.topics.contains(&topic)).count();
    let named = [
        (None, "전체", news.len()),
        (Some(Topic::Economy), "경제", count(Topic::Economy)),
        (Some(Topic::Holding), "보유", count(Topic::Holding)),
        (Some(Topic::Watched), "관심", count(Topic::Watched)),
        (Some(Topic::Notable), "눈여겨볼 종목", count(Topic::Notable)),
    ];
    let named = named.map(|(topic, name, count)| (topic, format!("{name} {count}")));
    let choices: Vec<Choice<Option<Topic>>> = named
        .iter()
        .map(|(topic, text)| Choice::new(*topic, text))
        .collect();
    words(ui, "topic", (line, Align::Min), &mut state.topic, &choices);
}

fn orders(ui: &mut Ui, state: &mut State) {
    let choices = [
        Choice::new(By::Importance, "중요한 순"),
        Choice::new(By::Time, "최신순"),
    ];
    let place = (ui.max_rect(), Align::Max);
    words(ui, "order", place, &mut state.order, &choices);
}

/// Why there is nothing to read.
fn nothing(ui: &mut Ui, cx: &Cx, grid: &Grid, topic: Option<Topic>) {
    let (title, why) = match cx.store.link(Source::News) {
        _ if !cx.store.news.is_empty() && topic.is_some() => ("이 주제의 뉴스가 아직 없습니다", ""),
        Link::Failed(why) => ("뉴스를 받지 못했습니다", &**why),
        Link::Connecting => ("뉴스를 받고 있습니다", ""),
        Link::Missing | Link::Connected => ("아직 받은 뉴스가 없습니다", ""),
    };
    page::statement(ui, grid, title, why);
}

/// The answer, as long as it is on and hasn't been canceled.
fn briefing_job<'a>(store: &'a Store, state: &State) -> Option<&'a AiJob> {
    let job = ai::find(store, &AiTask::Briefing)?;
    (ai::is_on(store) && state.is_briefed).then_some(job)
}

/// What the news mean for the stocks of the user. It has its own way out, so the button that
/// asks for it isn't needed.
fn briefing(ui: &mut Ui, cx: &mut Cx, state: &mut State, job: &AiJob) {
    let place = Place {
        title: ASK,
        leave: "브리핑 닫기",
        is_sample: cx.store.news.iter().any(|n| n.origin == Origin::Sample),
        is_wide: true,
        ..Place::default()
    };
    if ai::section(ui, cx, job, &place) {
        state.is_briefed = false;
    }
}

/// The one thing to read if there is time for only one.
fn story(ui: &mut Ui, cx: &mut Cx, grid: &Grid, news: &News) {
    const SIZE: f32 = 15.0;
    let top = ui.cursor().min;
    let width = ui.available_width();
    let font = theme::semibold(grid.headline());
    let title = text::wrapped(ui, &news.title, font, width, 3);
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
    let left = paint_importance(ui, top.x, y, news.importance);
    let (about, font) = (about(cx, news), theme::regular(SIZE));
    let room = rect.right() - left - 60.0;
    let at = pos2(left, y);
    let end = text::paint_elided(ui, at, room, &about, font, theme::muted())
        .0
        .right();
    if news.origin == Origin::Sample {
        put_tag(ui, pos2(end + 8.0, y), "예시");
    }
    if let Some(summary) = summary {
        ui.painter()
            .galley(top + vec2(0.0, below), summary, theme::text());
    }
    focus_ring(ui, &response, lit.shrink(1.0), theme::RADIUS);
    open_on_click(cx, response, news);
    if !news.symbols.is_empty() {
        ui.add_space(8.0);
        let size = vec2(width, 32.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        stocks(ui, cx, news, rect);
    }
}

/// Three next to each other.
fn cells(ui: &mut Ui, cx: &mut Cx, grid: &Grid, list: &[&News]) {
    for three in list.chunks(3) {
        let heights = three.iter().map(|news| {
            let title = title(ui, news, grid.width(1));
            height(title.size().y, !news.symbols.is_empty())
        });
        let height = heights.fold(0.0, f32::max);
        if !page::is_near(ui, height) {
            ui.add_space(height);
            continue;
        }
        page::columns(ui, grid, [1, 1, 1], |columns| {
            for (ui, news) in columns.into_iter().zip(three) {
                cell(ui, cx, news, true);
            }
        });
    }
}

fn open_on_click(cx: &mut Cx, response: Response, news: &News) {
    let has_page = !news.url.is_empty();
    let hint = if has_page {
        "브라우저에서 원문 열기"
    } else {
        "예시 기사라서 열 수 있는 원문이 없습니다."
    };
    if has_page && response.clicked() {
        cx.act(Act::Browse(news.url.clone()));
    }
    let response = if has_page {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    response.on_hover_text(format!("중요도 {} / 100\n{hint}", news.importance));
}

fn meta(cx: &Cx, news: &News) -> String {
    match news.at {
        Some(at) => format!("{} · {}", news.publisher, format::ago(cx.now, at)),
        None => news.publisher.clone(),
    }
}

/// What the line below a title says.
fn about(cx: &Cx, news: &News) -> String {
    let mut about = meta(cx, news);
    for reason in &news.reasons {
        about += &format!(" · {reason}");
    }
    about
}

/// How important something is, as up to four steps of a scale before the words about it.
/// Returns where they begin.
fn paint_importance(ui: &Ui, left: f32, y: f32, importance: u8) -> f32 {
    const STEP: f32 = 4.5;
    let lit = match importance {
        85.. => 4,
        70.. => 3,
        45.. => 2,
        _ => 1,
    };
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

/// Around an article.
const AROUND: f32 = 10.0;
/// The line below the title.
const ABOUT: f32 = 24.0;
const STOCKS: f32 = 30.0;

fn title(ui: &Ui, news: &News, width: f32) -> Arc<Galley> {
    text::wrapped(ui, &news.title, theme::semibold(15.0), width, 2)
}

fn height(title: f32, has_stocks: bool) -> f32 {
    let stocks = if has_stocks { STOCKS } else { 0.0 };
    title + ABOUT + stocks + 2.0 * AROUND
}

/// An article in a column: its title, in two lines if it is long, what is known about it, and
/// the stocks that it is about, unless the page is about them anyway.
pub(super) fn cell(ui: &mut Ui, cx: &mut Cx, news: &News, has_stocks: bool) {
    let title = title(ui, news, ui.available_width());
    let has_stocks = has_stocks && !news.symbols.is_empty();
    let size = title.size();
    let height = height(size.y, has_stocks);
    let about = about(cx, news);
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
    open_on_click(cx, response, news);
    if has_stocks {
        let bottom = place.bottom() - AROUND;
        stocks(
            ui,
            cx,
            news,
            place.with_min_y(bottom - STOCKS).with_max_y(bottom),
        );
    }
}

/// The stocks that an article is about, each of which opens its page. As many as fit.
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
            let name = format!("{} 종목 보기", store.name(symbol));
            more(ui, store.name(symbol), &name).clicked()
        });
        if is_clicked {
            cx.act(Act::Open(symbol.clone()));
        }
    }
}
