//! All groups of a part, with how much there is of each and how important it is.

use eframe::egui::{Align2, Color32, Rect, RectAlign, Response, Ui, pos2, remap_clamp, vec2};
use vs_core::{Decimal, Sector, Store, Symbol, Theme, is_english, tr, trf};

use super::groups::{self, About, Group, Part, Tie};
use super::{Spot, State, article};
use crate::app::Cx;
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::menus;
use crate::ui::page::{self, Grid};
use crate::ui::text;
use crate::ui::widgets::{Trend, paint_change};

/// So many stocks at most. There may be a hundred, and the others are in a menu.
const MOST: usize = 9;
/// What the number takes at the end.
const NUMBER: f32 = 44.0;
/// Where the bars begin.
const BAR: f32 = 130.0;
/// In front of the name of a stock, for what it is to the user.
const TIE: f32 = 44.0;
/// The English words are longer.
const ENGLISH_TIE: f32 = 64.0;

fn tie_room() -> f32 {
    match is_english() {
        true => ENGLISH_TIE,
        false => TIE,
    }
}

/// What all groups of a part are called.
pub fn all_name(part: Part) -> &'static str {
    match part {
        Part::Market => tr!("모든 주제", "All topics"),
        Part::Fields => tr!("모든 분야", "All sectors"),
        Part::Stocks => tr!("모든 종목", "All stocks"),
    }
}

/// One line for each group, which opens it, and one for all of them. `spot` is what these
/// groups are of.
pub fn show(ui: &mut Ui, cx: &Cx, grid: &Grid, state: &mut State, spot: &Spot, groups: &[Group]) {
    let store = cx.store;
    let height = remap_clamp(grid.spare, -180.0..=0.0, 26.0..=28.0).round();
    let (listed, others) = match spot.part {
        Part::Stocks if groups.len() > MOST => groups.split_at(MOST - 1),
        _ => (groups, &[][..]),
    };
    let open = state.spot().open.clone();
    let is_open = |group: &&Group| Some(&group.about) == open.as_ref();
    // What is open has its line, wherever it was chosen.
    let listed = listed.iter().chain(others.iter().find(is_open));
    let all = (groups.len() > 1).then_some(None);
    let rows: Vec<Option<&Group>> = all.into_iter().chain(listed.map(Some)).collect();
    let chosen = rows
        .iter()
        .position(|row| row.as_ref().is_some_and(is_open));
    let chosen = chosen.unwrap_or(0);
    let look = Look {
        height,
        most: groups.iter().map(|g| g.news.len()).max().unwrap_or(1),
        has_ties: groups.iter().any(Group::is_own),
    };
    let mut tie = None;
    for (i, row) in rows.iter().enumerate() {
        let is_clicked = match row {
            Some(group) => {
                let is_first = tie != group.tie;
                tie = group.tie;
                look.group(ui, store, group, i == chosen, is_first)
            }
            None => look.all(ui, all_name(spot.part), groups::count(groups), chosen == 0),
        };
        // There is nothing else to see if it is the only one.
        if is_clicked && rows.len() > 1 {
            let open = row.map(|group| group.about.clone());
            state.open(Spot::of(spot.part, open), i > chosen);
        }
    }
    if !others.is_empty() {
        let text = trf!("다른 종목 {}개", "{} other stocks", others.len());
        let button = look.others(ui, &text);
        menus::menu(
            &button,
            tr!("다른 종목", "Other stocks"),
            RectAlign::BOTTOM_START,
            |ui| {
                let mut tie = None;
                for group in others {
                    if look.has_ties && tie != group.tie {
                        tie = group.tie;
                        menus::heading(ui, tie.map_or("", Tie::title));
                    }
                    let (name, count) = (group.about.name(store), group.news.len());
                    let note = match is_english() {
                        true => format!("{count} article{}", format::plural(count)),
                        false => format!("기사 {count}건"),
                    };
                    if menus::choice(ui, name, &note, is_open(&group)).clicked() {
                        state.open(Spot::of(spot.part, Some(group.about.clone())), true);
                    }
                }
            },
        );
    }
    if let Some(words) = silent(store, spot.part, groups).or_else(|| hint(store, spot.part)) {
        ui.add_space(8.0);
        text::paragraph(ui, &words, 13.5, theme::muted());
    }
}

/// What the lines have in common.
struct Look {
    height: f32,
    /// Articles of the largest group.
    most: usize,
    /// Whether some are about stocks of the user.
    has_ties: bool,
}

impl Look {
    fn all(&self, ui: &mut Ui, name: &str, count: usize, is_chosen: bool) -> bool {
        let label = match is_english() {
            true => format!("{name}, {count} article{}", format::plural(count)),
            false => format!("{name}, 기사 {count}건"),
        };
        let id = ("group", None::<&About>);
        let row = page::choice_row(ui, id, self.height, &label, is_chosen, |ui, rect, on| {
            let (left, room) = (rect.left_center(), rect.width() - NUMBER);
            text::paint_choice(ui, left, room, name, 15.0, on);
            paint_count(ui, rect, count);
        });
        row.clicked()
    }

    /// `is_first` is whether it is the first one of what its stock is to the user.
    fn group(
        &self,
        ui: &mut Ui,
        store: &Store,
        group: &Group,
        is_chosen: bool,
        is_first: bool,
    ) -> bool {
        let (name, count) = (group.about.name(store), group.news.len());
        let change = match &group.about {
            About::Stock(symbol) => change(store, symbol),
            _ => None,
        };
        let mut label = name.to_owned();
        if let Some(tie) = group.tie.filter(|tie| *tie != Tie::Other) {
            label += &format!(", {}", tie.name());
        }
        if let Some(rate) = change {
            label += &format!(", {}", format::signed_percent(rate));
        }
        label += &match is_english() {
            true => format!(", {count} article{}", format::plural(count)),
            false => format!(", 기사 {count}건"),
        };
        let id = ("group", Some(&group.about));
        let row = page::choice_row(ui, id, self.height, &label, is_chosen, |ui, rect, on| {
            let (mut left, right) = (rect.left_center(), rect.right_center());
            if let Some(tie) = group.tie.filter(|_| self.has_ties) {
                if is_first {
                    let (font, color) = (theme::regular(14.0), theme::muted());
                    text::paint(ui, left, Align2::LEFT_CENTER, tie.name(), font, color);
                }
                left.x += tie_room();
            }
            paint_count(ui, rect, count);
            let mut end = right.x - NUMBER;
            if let Some(rate) = change {
                let text = format::percent_fine(rate.abs());
                let (at, trend) = (pos2(end, right.y), Trend::of(rate));
                let place = paint_change(ui, at, Align2::RIGHT_CENTER, &text, trend, 14.0);
                end = place.left() - 10.0;
            }
            if group.tie.is_none() {
                self.bar(ui, rect, group);
                end = rect.left() + BAR - 8.0;
            }
            text::paint_choice(ui, left, end - left.x, name, 15.0, on);
        });
        if group.tie.is_none() {
            let text = trf!(
                "가장 중요한 기사의 중요도 {} / 100",
                "Its most important article has an importance of {} / 100",
                group.importance()
            );
            menus::hint_beside(&row, &text);
        }
        row.clicked()
    }

    /// As long as there are articles, and the darker the more important the first one is.
    fn bar(&self, ui: &Ui, rect: Rect, group: &Group) {
        let (start, end) = (rect.left() + BAR, rect.right() - NUMBER);
        let share = group.news.len() as f32 / self.most.max(1) as f32;
        let width = ((end - start) * share).max(4.0);
        let size = vec2(if group.news.is_empty() { 0.0 } else { width }, 4.0);
        let bar = Align2::LEFT_CENTER.anchor_size(pos2(start, rect.center().y), size);
        ui.painter()
            .rect_filled(bar, 2.0, shade(group.importance()));
    }

    /// Opens the list of those that have no line of their own.
    fn others(&self, ui: &mut Ui, words: &str) -> Response {
        let label = trf!("{words} 보기", "Show {words}");
        page::row(ui, "others", self.height, &label, |ui, rect, touch| {
            let left = if self.has_ties { tie_room() } else { 0.0 };
            let at = rect.left_center() + vec2(left, 0.0);
            let color = theme::muted().lerp_to_gamma(theme::text(), touch.hover);
            let font = theme::regular(15.0);
            let end = text::paint(ui, at, Align2::LEFT_CENTER, words, font, color);
            let at = pos2(end.right() + 13.0, rect.center().y);
            paint_icon(ui.painter(), at, 12.0, Icon::Choose, color);
        })
    }
}

fn paint_count(ui: &Ui, rect: Rect, count: usize) {
    let (at, font) = (rect.right_center(), theme::semibold(14.0));
    let (right, text) = (Align2::RIGHT_CENTER, count.to_string());
    text::paint_number(ui, at, right, &text, font, theme::text());
}

/// In the same steps as the bars in front of an article.
fn shade(importance: u8) -> Color32 {
    match article::step(importance) {
        4 => theme::text(),
        3 => theme::text().gamma_multiply(0.8),
        2 => theme::data().gamma_multiply(0.55),
        _ => theme::track(),
    }
}

/// How the price of a stock has changed today.
pub fn change(store: &Store, symbol: &Symbol) -> Option<Decimal> {
    let quote = store
        .quotes
        .get(symbol)
        .and_then(|quote| quote.change_rate());
    let notable = || store.notable.iter().find(|n| n.symbol == *symbol);
    quote.or_else(|| notable()?.change_rate)
}

/// What the user has and watches.
fn own(store: &Store) -> impl Iterator<Item = &Symbol> {
    let held = store.portfolio().into_iter().flat_map(|p| &p.holdings);
    held.map(|holding| &holding.symbol).chain(&store.watched)
}

/// What nobody has written about. Of stocks only those of the user are missed.
fn silent(store: &Store, part: Part, groups: &[Group]) -> Option<String> {
    const MOST: usize = 7;
    let all: Vec<About> = match part {
        Part::Market => Theme::ALL.map(|theme| About::Theme(Some(theme))).into(),
        Part::Fields => Sector::ALL.map(About::Field).into(),
        Part::Stocks => own(store).cloned().map(About::Stock).collect(),
    };
    let mut names: Vec<&str> = Vec::new();
    for about in &all {
        let name = about.name(store);
        // The user may have and watch the same one.
        if groups.iter().all(|group| group.about != *about) && !names.contains(&name) {
            names.push(name);
        }
    }
    let more = names.len().saturating_sub(MOST);
    names.truncate(MOST);
    let names = names.join(", ");
    match (names.as_str(), more) {
        ("", _) => None,
        (names, 0) => Some(trf!(
            "최근 기사 없음: {names}",
            "No recent articles: {names}"
        )),
        (names, more) => Some(trf!(
            "최근 기사 없음: {names} 외 {more}개",
            "No recent articles: {names} and {more} more"
        )),
    }
}

/// Stocks of the user would come first if there were any.
fn hint(store: &Store, part: Part) -> Option<String> {
    let has_none = part == Part::Stocks && own(store).next().is_none();
    has_none.then(|| {
        tr!(
            "보유 종목과 관심 종목의 뉴스가 있으면 맨 위에 표시합니다.",
            "News on your holdings and watchlist comes first when there is any."
        )
        .into()
    })
}
