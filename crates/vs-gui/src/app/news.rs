//! News in three parts: the whole market by theme, the fields of business, and the stocks that
//! are named. What belongs together stands together, and the most important article is large.

mod article;
mod groups;
mod index;

use std::collections::HashMap;

use eframe::egui::{Align, Align2, Layout, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use vs_core::{
    AiJob, AiTask, Link, News, Origin, Phrase, Source, Store, Symbol, is_english, phrase, tr, trf,
};

use self::article::{Cell, Look};
use self::groups::{About, Extract, Group, Order, Part, Tie};
use super::ai::{self, Ask, Place};
use super::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::chrome;
use crate::ui::glass;
use crate::ui::icons::Icon;
use crate::ui::inside;
use crate::ui::motion;
use crate::ui::page::{self, Grid, Note, SECTION};
use crate::ui::text;
use crate::ui::widgets::{
    Choice, Trend, icon_button, more, more_width, paint_fitted_change, parts, title_link, words,
};

/// What of the news is on the page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Spot {
    part: Part,
    /// All of this group, instead of something of each.
    open: Option<About>,
}

impl Spot {
    fn of(part: Part, open: Option<About>) -> Self {
        Self { part, open }
    }
}

/// Where the user goes.
struct Turn {
    to: Spot,
    /// It lies further on than where they are.
    is_ahead: bool,
    /// They have chosen it, and don't only come back.
    is_chosen: bool,
}

pub(super) struct State {
    spot: Spot,
    order: Order,
    /// What the news mean for the stocks of the user stands above them.
    is_briefed: bool,
    /// Done with the next frame.
    next: Option<Turn>,
    /// One more with every step further on, and one less with every step back. It tells from
    /// which side the next contents come.
    steps: usize,
    /// How often each place was opened. Every time it begins at the top, but who comes back
    /// finds it as they have left it.
    opened: HashMap<Spot, u32>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            spot: Spot::default(),
            order: Order::default(),
            is_briefed: false,
            next: None,
            steps: usize::MAX / 2,
            opened: HashMap::new(),
        }
    }
}

impl State {
    pub fn brief(&mut self) {
        self.is_briefed = true;
    }

    pub fn has_briefing(&self) -> bool {
        self.is_briefed
    }

    /// Where the user is, to come back to.
    pub fn spot(&self) -> &Spot {
        self.next.as_ref().map_or(&self.spot, |turn| &turn.to)
    }

    /// Goes to where the user has been before, or there again.
    pub fn go(&mut self, to: Spot, is_ahead: bool) {
        self.next = Some(Turn {
            to,
            is_ahead,
            is_chosen: false,
        });
    }

    /// Another page has led to all about a stock, or to something of each. This one isn't there
    /// yet, so nothing moves in it.
    pub fn start(&mut self, stock: Option<Symbol>) {
        self.spot = match stock {
            Some(symbol) => Spot::of(Part::Stocks, Some(About::Stock(symbol))),
            None => Spot::of(self.spot.part, None),
        };
        self.count_opened(self.spot.clone());
        self.is_briefed = false;
        self.next = None;
    }

    fn open(&mut self, to: Spot, is_ahead: bool) {
        self.count_opened(to.clone());
        self.next = Some(Turn {
            to,
            is_ahead,
            is_chosen: true,
        });
    }

    fn count_opened(&mut self, spot: Spot) {
        *self.opened.entry(spot).or_default() += 1;
    }

    fn turn(&mut self) {
        let Some(turn) = self.next.take() else {
            return;
        };
        let is_other = self.spot != turn.to;
        if is_other || turn.is_chosen {
            // It is there to be seen, so nothing else stands above it.
            self.is_briefed = false;
        }
        if is_other {
            self.spot = turn.to;
            self.step(turn.is_ahead);
        }
    }

    fn step(&mut self, is_ahead: bool) {
        self.steps = match is_ahead {
            true => self.steps + 1,
            false => self.steps - 1,
        };
    }
}

const ASK: Phrase = phrase("내 종목 브리핑", "Briefing on my stocks");

/// An empty list has a reason while the source can't be reached.
pub(super) fn why_empty(store: &Store, otherwise: &str) -> String {
    match store.link(Source::News) {
        Link::Failed(why) => trf!(
            "뉴스를 받지 못했습니다. {why}",
            "News could not be loaded. {why}"
        ),
        Link::Connecting => tr!("뉴스를 받고 있습니다.", "Loading news.").into(),
        Link::Missing | Link::Connected => otherwise.into(),
    }
}

/// All news, the most important first.
pub(super) fn ranked(store: &Store) -> Vec<&News> {
    groups::ranked(store, Order::Importance)
}

/// An article in a column of another page.
pub(super) fn cell(ui: &mut Ui, cx: &mut Cx, news: &News, has_stocks: bool) {
    let cell = Cell {
        news,
        look: Look::Strong,
        group: None,
        has_stocks,
    };
    cell.show(ui, cx);
}

/// The article to read first, large, with all groups beside it. Below is something of each, or
/// all of the one that is open.
pub(super) fn show(ui: &mut Ui, cx: &mut Cx, state: &mut State, window: Rect) {
    // What the user leaves is painted once more, for the picture of it that fades.
    let (spot, order, steps) = (state.spot.clone(), state.order, state.steps);
    let job = briefing_job(cx.store, state);
    state.turn();
    let salt = ("news", &spot, state.opened.get(&spot).copied());
    let capsule = page::scroll(ui, salt, window, 0..3, |ui, grid| {
        let id = ui.id().with("news");
        let mut groups = groups::of(cx.store, spot.part, order);
        // Its last article may be gone by now, but the user is still there.
        if let Some(open) = &spot.open
            && groups.iter().all(|group| group.about != *open)
        {
            groups.push(Group::empty(cx.store, open.clone()));
        }
        let open = match &groups[..] {
            [only] => Some(only),
            all => all
                .iter()
                .find(|group| Some(&group.about) == spot.open.as_ref()),
        };
        let lead = open.or_else(|| groups::leading(&groups, order));
        let lead = lead.filter(|_| job.is_none());
        let first = lead.and_then(|group| group.news.first().copied());
        let capsule = page::columns(ui, grid, [2, 1], |[main, side]| {
            let line = page::first_line(main, grid);
            tabs(main, state, line);
            main.add_space(8.0);
            if !groups.is_empty() {
                beside(side, cx, grid, state, (&spot, order), &groups);
            }
            motion::swap(main, id, [steps, state.steps], |main| {
                let name = lead.and_then(|group| name_of(cx.store, group));
                // The name of the one that is open leads to its stock.
                let has_stocks = open.is_none_or(|group| group.tie.is_none());
                match (job, first) {
                    (Some(job), _) => briefing(main, cx, state, job),
                    (None, Some(news)) => article::lead(main, cx, grid, news, name, has_stocks),
                    (None, None) => nothing(main, cx, grid, &spot),
                }
            });
            let can_ask = ai::is_on(cx.store) && job.is_none() && !cx.store.news.is_empty();
            can_ask.then(|| {
                let size = vec2(chrome::capsule_width(main, &ASK), 36.0);
                Align2::RIGHT_CENTER.anchor_size(line.right_center(), size)
            })
        });
        ui.add_space(SECTION - 9.0);
        let now = [steps, state.steps];
        motion::swap(ui, id.with("below"), now, |ui| match open {
            Some(group) => all_of(ui, cx, grid, state, &spot, group, first),
            None => some_of_each(ui, cx, grid, state, spot.part, &groups, first),
        });
        capsule
    });
    let Some(rect) = capsule else {
        return;
    };
    glass::capture(ui.painter());
    let ask = Ask {
        text: &ASK,
        name: tr!("AI로 내 종목 브리핑", "AI briefing on my stocks"),
        task: AiTask::Briefing,
        is_open: false,
    };
    if ask.float(ui, cx, rect) {
        state.is_briefed = true;
    }
}

/// What the page is divided into.
fn tabs(ui: &mut Ui, state: &mut State, line: Rect) {
    let choices = [
        Choice::new(Part::Market, tr!("시장 전체", "Whole market")),
        Choice::new(Part::Fields, tr!("분야별", "By sector")),
        Choice::new(Part::Stocks, tr!("종목별", "By stock")),
    ];
    let before = state.spot().part;
    if let Some(part) = parts(ui, "parts", line, before, &choices) {
        state.open(Spot::of(part, None), part as u8 > before as u8);
    }
}

/// All groups, and what puts them in order.
fn beside(
    ui: &mut Ui,
    cx: &Cx,
    grid: &Grid,
    state: &mut State,
    (spot, order): (&Spot, Order),
    groups: &[Group],
) {
    let title = match spot.part {
        Part::Market => tr!("주제별 기사 수", "Articles by topic"),
        Part::Fields => tr!("분야별 기사 수", "Articles by sector"),
        Part::Stocks => tr!("종목별 기사 수", "Articles by stock"),
    };
    page::section(ui, title, |ui| {
        if groups::count(groups) > 1 {
            orders(ui, state);
        }
    });
    let place = |part: Part, order: Order| 2 * part as usize + order as usize;
    let now = place(spot.part, order);
    let next = place(state.spot.part, state.order);
    motion::swap(ui, ui.id().with("index"), [now, next], |ui| {
        index::show(ui, cx, grid, state, spot, groups);
    });
    if let Link::Failed(why) = cx.store.link(Source::News) {
        ui.add_space(12.0);
        page::note(ui, &lost(why), Note::Problem);
    }
}

fn orders(ui: &mut Ui, state: &mut State) {
    let choices = [
        Choice::new(Order::Importance, tr!("중요한 순", "Most important")),
        Choice::new(Order::Time, tr!("최신순", "Newest")),
    ];
    let place = (ui.max_rect(), Align::Max);
    if words(ui, "order", place, &mut state.order, &choices) {
        state.step(state.order == Order::Time);
    }
}

/// What a group is called where its name says something by itself.
fn name_of<'a>(store: &'a Store, group: &'a Group) -> Option<&'a str> {
    (group.about != About::Theme(None)).then(|| group.about.name(store))
}

/// An article below the name of its group.
fn member<'a>(store: &'a Store, group: &'a Group, news: &'a News, look: Look) -> Cell<'a> {
    Cell {
        news,
        look,
        group: name_of(store, group),
        // Every stock has a group of its own there.
        has_stocks: group.tie.is_none(),
    }
}

/// The first articles of each group, three groups next to each other. Stocks that the user has
/// stand apart from those that they watch, and both from all others.
fn some_of_each(
    ui: &mut Ui,
    cx: &mut Cx,
    grid: &Grid,
    state: &mut State,
    part: Part,
    groups: &[Group],
    first: Option<&News>,
) {
    let store = cx.store;
    let has_own = groups.iter().any(Group::is_own);
    let extracts = groups::extracts(groups, first);
    let mut rows = Vec::new();
    for alike in extracts.chunk_by(|a, b| a.group.tie == b.group.tie) {
        for (i, three) in alike.chunks(3).enumerate() {
            let tie = three[0].group.tie.filter(|_| has_own && i == 0);
            rows.push((tie, three));
        }
    }
    for (i, (tie, three)) in rows.into_iter().enumerate() {
        if i > 0 {
            ui.add_space(SECTION - 9.0);
        }
        let cells = three.iter().map(|extract| extract_cells(store, extract));
        let cells: Vec<Vec<Cell>> = cells.collect();
        let heights = cells.iter().map(|cells| {
            let heights = cells.iter().map(|cell| cell.height(ui, grid.width(1)));
            heights.sum::<f32>()
        });
        let above = if tie.is_some() { KIND } else { 0.0 };
        let height = above + HEADING + heights.fold(0.0, f32::max);
        if !page::is_near(ui, height) {
            ui.add_space(height);
            continue;
        }
        if let Some(tie) = tie {
            kind(ui, tie);
        }
        page::columns(ui, grid, [1, 1, 1], |columns| {
            for (ui, (extract, cells)) in columns.into_iter().zip(three.iter().zip(&cells)) {
                if open_heading(ui, cx, extract) {
                    let about = extract.group.about.clone();
                    state.open(Spot::of(part, Some(about)), true);
                }
                for cell in cells {
                    cell.show(ui, cx);
                }
            }
        });
    }
}

/// The line that says what the stocks below are to the user.
const KIND: f32 = 28.0;

fn kind(ui: &mut Ui, tie: Tie) {
    let words = tie.title();
    let size = vec2(ui.available_width(), KIND);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, words));
    let (at, font) = (rect.left_top(), theme::regular(14.0));
    text::paint(ui, at, Align2::LEFT_TOP, words, font, theme::muted());
}

fn extract_cells<'a>(store: &'a Store, extract: &'a Extract) -> Vec<Cell<'a>> {
    let cells = extract.news.iter().enumerate().map(|(i, news)| {
        let look = if i == 0 { Look::First } else { Look::Plain };
        member(store, extract.group, news, look)
    });
    cells.collect()
}

/// All articles of a group, three next to each other. What is large isn't repeated.
fn all_of(
    ui: &mut Ui,
    cx: &mut Cx,
    grid: &Grid,
    state: &mut State,
    spot: &Spot,
    group: &Group,
    first: Option<&News>,
) {
    let store = cx.store;
    let others = group.news.iter().filter(|news| first != Some(**news));
    let others: Vec<Cell> = others
        .map(|news| {
            let look = match article::step(news.importance) {
                3.. => Look::Strong,
                _ => Look::Plain,
            };
            member(store, group, news, look)
        })
        .collect();
    // There is nothing to go back to if it is the only one.
    let can_leave = spot.open.is_some();
    if others.is_empty() && !can_leave {
        return;
    }
    let tie = group.tie.filter(|tie| *tie != Tie::Other);
    let line = heading(ui, cx, group, tie, 40.0);
    if can_leave {
        let place = line.with_min_x(line.right() - 24.0).expand2(vec2(0.0, 5.0));
        let layout = Layout::right_to_left(Align::Center);
        let is_left = inside(ui, "leave", place, layout, |ui| {
            ui.add_space(-8.0);
            let name = trf!("{} 보기", "Show {}", index::all_name(spot.part));
            icon_button(ui, Icon::Close, &name, true).clicked()
        });
        if is_left {
            state.go(Spot::of(spot.part, None), false);
        }
    }
    if others.is_empty() && first.is_some() {
        ui.add_space(6.0);
        text::paragraph(
            ui,
            tr!("다른 기사가 없습니다.", "No other articles."),
            15.0,
            theme::muted(),
        );
    }
    for three in others.chunks(3) {
        let heights = three.iter().map(|cell| cell.height(ui, grid.width(1)));
        let height = heights.fold(0.0, f32::max);
        if !page::is_near(ui, height) {
            ui.add_space(height);
            continue;
        }
        page::columns(ui, grid, [1, 1, 1], |columns| {
            for (ui, cell) in columns.into_iter().zip(three) {
                cell.show(ui, cx);
            }
        });
    }
}

/// The name of a group, and the space between that and its articles.
const NAME: f32 = 22.0;
const HEADING: f32 = NAME + 8.0;

/// The name of a group with the way to all of it, unless the page has all of it already. Returns
/// whether the user goes there.
fn open_heading(ui: &mut Ui, cx: &mut Cx, extract: &Extract) -> bool {
    let group = extract.group;
    if !extract.has_more {
        heading(ui, cx, group, None, 0.0);
        return false;
    }
    let text = trf!("{}건 모두 보기", "See all {}", group.news.len());
    let width = more_width(ui, &text);
    let line = heading(ui, cx, group, None, width + 12.0);
    let place = Align2::RIGHT_CENTER.anchor_size(line.right_center(), vec2(width, 32.0));
    inside(ui, ("all", &group.about), place, Layout::default(), |ui| {
        let name = trf!(
            "{} 뉴스 모두 보기",
            "See all news on {}",
            group.about.name(cx.store)
        );
        more(ui, &text, &name).clicked()
    })
}

/// The line with the name of a group. That of a stock leads to its page, and says how its price
/// has changed today, and what it is to the user. Something else takes that much at the end.
fn heading(ui: &mut Ui, cx: &mut Cx, group: &Group, tie: Option<Tie>, taken: f32) -> Rect {
    const SIZE: f32 = 18.0;
    /// What a change takes with the space in front of it.
    const CHANGE: f32 = 76.0;
    let store = cx.store;
    let size = vec2(ui.available_width(), HEADING);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let line = rect.with_max_y(rect.top() + NAME);
    let end = line.right() - taken;
    let name = group.about.name(store);
    let About::Stock(symbol) = &group.about else {
        response.widget_info(|| {
            let (count, s) = (group.news.len(), format::plural(group.news.len()));
            let text = match is_english() {
                true => format!("{name}, {count} article{s}"),
                false => format!("{name} 뉴스 {count}건"),
            };
            WidgetInfo::labeled(WidgetType::Label, true, text)
        });
        let (at, font) = (line.left_center(), theme::semibold(SIZE));
        text::paint_elided(ui, at, end - at.x, name, font, theme::text());
        return line;
    };
    // What is known about it has its room behind the name, however long that is.
    let rate = index::change(store, symbol);
    let known = if rate.is_some() { CHANGE } else { 0.0 };
    let place = line.expand2(vec2(0.0, 5.0)).with_max_x(end - known);
    let link = inside(ui, ("stock", symbol), place, Layout::default(), |ui| {
        title_link(
            ui,
            name,
            &trf!("{name} 종목 보기", "{name}, open stock page"),
            SIZE,
        )
    });
    if link.clicked() {
        cx.act(Act::Open(symbol.clone()));
    }
    let mut at = pos2(link.rect.right() + 10.0, line.center().y);
    if let Some(rate) = rate {
        let (text, trend) = (format::percent_fine(rate.abs()), Trend::of(rate));
        let (left, sizes) = (Align2::LEFT_CENTER, [14.5, 10.0]);
        let place = paint_fitted_change(ui, at, left, &text, trend, sizes, end - at.x);
        at.x = place.right() + 10.0;
    }
    if let Some(tie) = tie {
        let word = text::line(ui, tie.name(), theme::regular(14.0));
        if at.x + word.size().x <= end {
            text::put(ui.painter(), at, Align2::LEFT_CENTER, word, theme::muted());
        }
    }
    line
}

/// Why there is nothing to read.
fn nothing(ui: &mut Ui, cx: &Cx, grid: &Grid, spot: &Spot) {
    let (link, has_others) = (cx.store.link(Source::News), !cx.store.news.is_empty());
    let title = match (spot.part, link) {
        (Part::Market, _) if spot.open.is_some() => tr!(
            "이 주제의 최근 기사가 없습니다",
            "No recent articles on this topic"
        ),
        (Part::Fields, _) if spot.open.is_some() => tr!(
            "이 분야의 최근 기사가 없습니다",
            "No recent articles on this sector"
        ),
        (Part::Stocks, _) if spot.open.is_some() => tr!(
            "이 종목의 최근 기사가 없습니다",
            "No recent articles on this stock"
        ),
        (Part::Market, _) if has_others => tr!(
            "시장 전체에 관한 뉴스가 아직 없습니다",
            "No news on the whole market yet"
        ),
        (Part::Fields, _) if has_others => {
            tr!("분야별 뉴스가 아직 없습니다", "No news by sector yet")
        }
        (Part::Stocks, _) if has_others => {
            tr!("종목을 다룬 뉴스가 아직 없습니다", "No news on stocks yet")
        }
        (_, Link::Failed(_)) => tr!("뉴스를 받지 못했습니다", "News could not be loaded"),
        (_, Link::Connecting) => tr!("뉴스를 받고 있습니다", "Loading news"),
        (_, Link::Missing | Link::Connected) => tr!("아직 받은 뉴스가 없습니다", "No news yet"),
    };
    let words = match link {
        // The index says it below the others.
        _ if spot.open.is_some() => String::new(),
        Link::Failed(why) if has_others => lost(why),
        Link::Failed(why) => why.clone(),
        _ if has_others && spot.part == Part::Stocks => tr!(
            "보유 종목과 관심 종목, 오늘 눈에 띄는 종목의 뉴스를 찾아 여기에 모읍니다.",
            "News on your holdings, your watchlist and today's notable stocks will appear here."
        )
        .into(),
        _ => String::new(),
    };
    page::statement(ui, grid, title, &words);
}

/// For as long as those from before are all there is.
fn lost(why: &str) -> String {
    trf!(
        "새 뉴스를 받지 못했습니다. {why}",
        "New articles could not be loaded. {why}"
    )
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
        title: &ASK,
        leave: tr!("브리핑 닫기", "Close briefing"),
        is_sample: cx.store.news.iter().any(|n| n.origin == Origin::Sample),
        is_wide: true,
        ..Place::default()
    };
    if ai::section(ui, cx, job, &place) {
        state.is_briefed = false;
    }
}
