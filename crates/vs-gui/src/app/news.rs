//! News by topic, with how important they are and why.

use std::sync::Arc;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Galley, Layout, Pos2, Rect, Response, Sense,
    Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::{AiJob, AiTask, Link, News, Origin, Source, Store, Symbol, Topic};

use super::ai::{self, Ask, Place};
use super::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::page::{self, GAP, INSET};
use crate::ui::text;
use crate::ui::widgets::{Choice, Touch, focus_ring, put_tag, sample_tag, segmented, tag_width};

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
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum By {
    #[default]
    Importance,
    Time,
}

/// An empty list has a reason while the source can't be reached.
pub(super) fn why_empty(store: &Store, otherwise: &str) -> String {
    match store.link(Source::News) {
        Link::Failed(why) => format!("뉴스를 받지 못했습니다. {why}"),
        Link::Connecting => "뉴스를 받고 있습니다.".into(),
        Link::Missing | Link::Connected => otherwise.into(),
    }
}

pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    let area = window.shrink2(vec2(page::EDGE, 0.0));
    page::scroll(
        ui,
        ("news", state.topic.map(|t| t as u8)),
        area,
        page::centered(area, 1180.0),
        |ui| {
            header(ui, cx, state);
            briefing(ui, cx, state);
            let is_listed = |n: &&News| state.topic.is_none_or(|topic| n.topics.contains(&topic));
            let mut list: Vec<&News> = cx.store.news.iter().filter(is_listed).collect();
            if list.is_empty() {
                page::tray(ui, 260.0, |ui| {
                    let text = why_empty(cx.store, "이 주제의 뉴스가 아직 없습니다.");
                    page::empty(ui, 260.0, Icon::News, &text, None);
                });
                return;
            }
            match state.order {
                By::Importance => {
                    list.sort_by_key(|n| {
                        (std::cmp::Reverse(n.importance), std::cmp::Reverse(n.at))
                    });
                }
                By::Time => list.sort_by_key(|n| std::cmp::Reverse(n.at)),
            }
            let leading = match state.order {
                By::Importance if list.len() >= 4 => 3,
                _ => 0,
            };
            if leading > 0 {
                leaders(ui, cx, &list[..leading]);
            }
            page::tray(ui, 0.0, |ui| {
                ui.add_space(8.0);
                for news in &list[leading..] {
                    row(ui, cx, news, true);
                }
                ui.add_space(8.0);
            });
        },
    );
}

/// The answer, as long as it is on and hasn't been canceled.
fn briefing_job<'a>(store: &'a Store, state: &State) -> Option<&'a AiJob> {
    let job = ai::find(store, &AiTask::Briefing)?;
    (ai::is_on(store) && state.is_briefed).then_some(job)
}

fn briefing(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let store = cx.store;
    let Some(job) = briefing_job(store, state) else {
        return;
    };
    let place = Place {
        title: "내 종목 브리핑",
        leave: "브리핑 닫기",
        is_sample: store.news.iter().any(|n| n.origin == Origin::Sample),
        is_wide: true,
        ..Place::default()
    };
    if ai::tray(ui, cx, job, &place) {
        state.is_briefed = false;
    }
}

fn header(ui: &mut Ui, cx: &mut Cx, state: &mut State) {
    let store = cx.store;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let at = pos2(rect.left() + 4.0, rect.center().y);
    let font = theme::semibold(26.0);
    let title = text::paint(ui, at, Align2::LEFT_CENTER, "뉴스", font, theme::TEXT);
    if store.news.iter().any(|n| n.origin == Origin::Sample) {
        let place = Rect::from_min_max(pos2(title.right() + 10.0, rect.top()), rect.max);
        let layout = Layout::left_to_right(Align::Center);
        inside(ui, "mark", place, layout, sample_tag);
    }
    let count = |topic: Topic| {
        let about = store.news.iter().filter(|n| n.topics.contains(&topic));
        about.count()
    };
    let named = |name: &str, count: usize| format!("{name} {count}");
    let texts = [
        named("전체", store.news.len()),
        named("경제", count(Topic::Economy)),
        named("보유", count(Topic::Holding)),
        named("관심", count(Topic::Watched)),
        named("눈여겨볼 종목", count(Topic::Notable)),
    ];
    let topics = [
        None,
        Some(Topic::Economy),
        Some(Topic::Holding),
        Some(Topic::Watched),
        Some(Topic::Notable),
    ];
    let choices: Vec<_> = topics
        .into_iter()
        .zip(&texts)
        .map(|(topic, text)| Choice::new(topic, text))
        .collect();
    let layout = Layout::right_to_left(Align::Center);
    inside(ui, "filters", rect, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let orders = [
            Choice::new(By::Importance, "중요한 순"),
            Choice::new(By::Time, "최신순"),
        ];
        segmented(ui, &mut state.order, &orders, theme::CONTROL_HEIGHT, None);
        let height = theme::CONTROL_HEIGHT;
        segmented(ui, &mut state.topic, &choices, height, None);
        if ai::is_on(store) {
            let is_open = briefing_job(store, state).is_some();
            let ask = Ask {
                text: "내 종목 브리핑",
                name: "AI로 내 종목 브리핑",
                task: AiTask::Briefing,
                is_open,
                is_plain: false,
            };
            if ask.show(ui, cx) {
                state.is_briefed = !is_open;
            }
        }
    });
}

/// The most important ones as cards, as high as the one that has the most to say.
fn leaders(ui: &mut Ui, cx: &mut Cx, list: &[&News]) {
    let width = ui.available_width();
    let first = ((width - 2.0 * GAP) * 0.42).round();
    let other = (width - first - 2.0 * GAP) / 2.0;
    let widths = [first, other, other];
    let texts: Vec<Text> = list
        .iter()
        .zip(widths)
        .enumerate()
        .map(|(i, (news, width))| Text::new(ui, news, width - 2.0 * INSET, i == 0))
        .collect();
    let height = texts.iter().map(Text::height).fold(132.0, f32::max);
    page::columns(ui, &widths, |columns| {
        for ((ui, news), text) in columns.iter_mut().zip(list).zip(texts) {
            leader(ui, cx, news, text, height);
        }
    });
}

/// What a card says, laid out.
struct Text {
    title: Arc<Galley>,
    summary: Option<Arc<Galley>>,
    has_reasons: bool,
}

impl Text {
    const TOP: f32 = 16.0 + 30.0;
    const REASONS: f32 = 30.0;
    const SPACE: f32 = 8.0;

    fn new(ui: &Ui, news: &News, width: f32, is_first: bool) -> Self {
        let size = if is_first { 19.0 } else { 16.0 };
        let title = text::wrapped(ui, &news.title, theme::semibold(size), width, 3);
        let rows = 4_usize.saturating_sub(title.rows.len()).max(1);
        let summary = news.summary.as_deref().filter(|s| !s.trim().is_empty());
        let font = || theme::regular(13.0);
        Self {
            title,
            summary: summary.map(|s| text::wrapped(ui, s, font(), width, rows)),
            has_reasons: !news.reasons.is_empty(),
        }
    }

    fn height(&self) -> f32 {
        let summary = self.summary.as_ref();
        let summary = summary.map_or(0.0, |s| Self::SPACE + s.size().y);
        let reasons = if self.has_reasons { Self::REASONS } else { 0.0 };
        (Self::TOP + self.title.size().y + summary + reasons + 16.0).round()
    }
}

fn leader(ui: &mut Ui, cx: &mut Cx, news: &News, said: Text, height: f32) {
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui.interact(rect, ui.id().with(("leader", &news.id)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, &news.title));
    let touch = Touch::of(ui, &response);
    ui.painter().add(page::tray_shape(rect));
    let round = CornerRadius::from(theme::TRAY_RADIUS);
    ui.painter().rect_filled(rect, round, touch.shade());
    let inner = rect.shrink2(vec2(INSET, 16.0));
    let top = inner.top() + 9.0;
    paint_importance(ui, pos2(inner.left(), top), news.importance);
    let text = format!("중요도 {}", news.importance);
    let at = pos2(inner.left() + 26.0, top);
    let font = theme::semibold(12.5);
    text::paint_number(ui, at, Align2::LEFT_CENTER, &text, font, theme::MUTED);
    let when = meta(cx, news);
    let room = inner.width() * 0.56;
    let galley = text::elided(ui, &when, theme::regular(12.5), room);
    let at = pos2(inner.right(), top);
    text::put(ui.painter(), at, Align2::RIGHT_CENTER, galley, theme::QUIET);

    let at = pos2(inner.left(), rect.top() + Text::TOP);
    let below = at + vec2(0.0, said.title.size().y + Text::SPACE);
    ui.painter().galley(at, said.title, theme::TEXT);
    if let Some(summary) = said.summary {
        ui.painter().galley(below, summary, theme::QUIET);
    }
    let reasons = pos2(inner.left(), inner.bottom() - 10.0);
    tags(ui, reasons, inner.right(), news, 0.0);
    focus_ring(ui, &response, rect, theme::TRAY_RADIUS);
    open_on_click(cx, response, news, "");
}

/// `about` is what there is no room for on the page.
fn open_on_click(cx: &mut Cx, response: Response, news: &News, about: &str) {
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
    response.on_hover_text(format!("{about}{hint}"));
}

fn meta(cx: &Cx, news: &News) -> String {
    match news.at {
        Some(at) => format!("{} · {}", news.publisher, format::ago(cx.now, at)),
        None => news.publisher.clone(),
    }
}

/// Four bars of which more are lit the more important something is.
pub(super) fn paint_importance(ui: &Ui, left: Pos2, importance: u8) {
    let lit = match importance {
        85.. => 4,
        70.. => 3,
        45.. => 2,
        _ => 1,
    };
    for i in 0..4 {
        let height = 4.0 + i as f32 * 2.6;
        let x = left.x + i as f32 * 4.6;
        let bar = Rect::from_min_max(pos2(x, left.y + 6.0 - height), pos2(x + 3.0, left.y + 6.0));
        let color = if i < lit {
            theme::DATA
        } else {
            Color32::from_white_alpha(0x1e)
        };
        ui.painter().rect_filled(bar, 1.0, color);
    }
}

/// Why something is important and which stocks it is about.
fn tags(ui: &mut Ui, left: Pos2, end: f32, news: &News, from: f32) {
    let mut x = left.x + from;
    for reason in &news.reasons {
        if x + tag_width(ui, reason) > end {
            return;
        }
        x = put_tag(ui, pos2(x, left.y), reason) + 6.0;
    }
}

/// One line about an article, or a few if the title is long. With `is_wide` the reasons
/// stand at the end, otherwise below the title.
pub(super) fn row(ui: &mut Ui, cx: &mut Cx, news: &News, is_wide: bool) {
    const FRONT: f32 = 28.0;
    let width = ui.available_width() - 2.0 * INSET - FRONT;
    let end = if is_wide { width * 0.36 } else { 0.0 };
    let font = theme::semibold(14.0);
    let title = text::wrapped(ui, &news.title, font, width - end, 2);
    let height = title.size().y + 20.0 + 20.0;
    let name = news.title.clone();
    let store = cx.store;
    let when = meta(cx, news);
    let mut chosen: Option<Symbol> = None;
    let response = page::row(ui, &news.id, height, &name, |ui, rect, touch| {
        let top = rect.top() + 10.0;
        let left = rect.left() + FRONT;
        paint_importance(ui, pos2(rect.left(), top + 9.0), news.importance);
        let size = title.size();
        let color = theme::TEXT.lerp_to_gamma(Color32::WHITE, touch.hover);
        ui.painter().galley(pos2(left, top), title, color);
        let second = top + size.y + 11.0;
        let small = || theme::regular(12.5);
        let room = width - end;
        let mut about = when.clone();
        if !is_wide && !news.reasons.is_empty() {
            about += &format!(" · {}", news.reasons.join(", "));
        }
        let at = pos2(left, second);
        text::paint_elided(ui, at, room, &about, small(), theme::QUIET);
        if is_wide {
            chosen = about_what(ui, store, rect, left + room + 16.0, news);
        }
    });
    if let Some(symbol) = chosen {
        cx.act(Act::Open(symbol));
        return;
    }
    let about = format!("중요도 {} / 100\n", news.importance);
    open_on_click(cx, response, news, &about);
}

/// The reasons, and the stocks as buttons: in one line if that fits, otherwise in two.
/// Returns the one that was clicked.
fn about_what(ui: &mut Ui, store: &Store, rect: Rect, left: f32, news: &News) -> Option<Symbol> {
    const SPACE: f32 = 6.0;
    let mut named: Vec<&Symbol> = Vec::new();
    for symbol in &news.symbols {
        if named.len() < 6 && !named.contains(&symbol) {
            named.push(symbol);
        }
    }
    let stocks = named.into_iter().map(|symbol| {
        let galley = text::elided(ui, store.name(symbol), theme::semibold(12.5), 120.0);
        let size = vec2(galley.size().x + 30.0, 22.0);
        (symbol, galley, size)
    });
    let stocks: Vec<_> = stocks.collect();
    let words: f32 = news.reasons.iter().map(|r| tag_width(ui, r) + SPACE).sum();
    let buttons: f32 = stocks.iter().map(|(.., size)| size.x + SPACE).sum();
    let is_one_line = left + words + buttons - SPACE <= rect.right();
    let (first, second) = if is_one_line || stocks.is_empty() {
        (rect.center().y, rect.center().y)
    } else {
        (rect.center().y - 12.0, rect.center().y + 13.0)
    };
    tags(ui, pos2(left, first), rect.right(), news, 0.0);
    let mut x = if is_one_line { left + words } else { left };
    let mut chosen = None;
    for (symbol, galley, size) in stocks {
        if x + size.x > rect.right() + 0.5 {
            break;
        }
        let place = Align2::LEFT_CENTER.anchor_size(pos2(x, second), size);
        let id = ui.id().with((&news.id, symbol));
        let response = ui.interact(place, id, Sense::click());
        response.widget_info(|| {
            let name = format!("{} 종목 보기", store.name(symbol));
            WidgetInfo::labeled(WidgetType::Button, true, name)
        });
        let touch = Touch::of(ui, &response);
        let painter = ui.painter();
        painter.rect_filled(place, CornerRadius::from(11.0), touch.fill());
        let at = pos2(place.left() + 10.0, second);
        text::put(painter, at, Align2::LEFT_CENTER, galley, theme::TEXT);
        let at = pos2(place.right() - 11.0, second);
        paint_icon(painter, at, 9.0, Icon::Forward, theme::MUTED);
        focus_ring(ui, &response, place, 11.0);
        if response.clicked() {
            chosen = Some(symbol.clone());
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
        x = place.right() + SPACE;
    }
    chosen
}
