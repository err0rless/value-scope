//! Finds a stock from everywhere, with the keyboard alone if somebody likes.

use std::time::Duration;

use eframe::egui::{Align2, Context, Id, Rect, Ui, pos2, vec2};
use vs_core::{Command, Country, Stock, Store, Symbol, tr, trf};

use super::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::lookup::{self, Lookup};
use crate::ui::page;
use crate::ui::sheet;
use crate::ui::text;
use crate::ui::widgets::{Trend, paint_change, star_button};

const ROW: f32 = 50.0;
/// The engine is asked when the user pauses for that long.
const PAUSE: f64 = 0.14;

pub(super) struct State {
    lookup: Lookup,
    /// What the engine has been asked for.
    asked: String,
    changed_at: f64,
    recent: Vec<Symbol>,
    /// Keeps the page and only changes the stock of the order panel.
    is_for_order: bool,
}

impl State {
    pub fn new(recent: Vec<Symbol>, is_for_order: bool) -> Self {
        Self {
            lookup: Lookup::new(),
            asked: String::new(),
            changed_at: 0.0,
            recent,
            is_for_order,
        }
    }

    fn open(&self, cx: &mut Cx, symbol: &Symbol) {
        cx.act(if self.is_for_order {
            Act::Choose(symbol.clone())
        } else {
            Act::Open(symbol.clone())
        });
    }
}

/// One line of the list: a stock, or the name of a part of it.
enum Line<'a> {
    Title(&'static str),
    Stock(&'a Symbol, Option<&'a Stock>),
}

/// Returns whether the sheet stays.
pub(super) fn show(ctx: &Context, cx: &mut Cx, state: &mut State, from: Rect) -> bool {
    ask(ctx, cx, state);
    let store = cx.store;
    let (wanted, recent) = (state.lookup.text.trim().to_owned(), state.recent.clone());
    let lines = lines(store, &wanted, &recent);
    let stocks: Vec<&Symbol> = lines
        .iter()
        .filter_map(|line| match line {
            Line::Stock(symbol, _) => Some(*symbol),
            Line::Title(_) => None,
        })
        .collect();
    let keys = state.lookup.keys(ctx, stocks.len());
    let shown = state.lookup.show(ctx, "search", Some(from), |ui, lookup| {
        if lookup.field(
            ui,
            tr!("종목 검색", "Search stocks"),
            tr!("종목 이름이나 코드", "Name or ticker"),
        ) {
            state.changed_at = ui.input(|i| i.time);
        }
        list(ui, cx, lookup, &lines, keys.has_moved)
    });
    let entered = stocks.get(state.lookup.chosen).filter(|_| keys.is_entered);
    if let Some(symbol) = shown.inner.as_ref().or(entered.copied()) {
        state.open(cx, symbol);
        return false;
    }
    !shown.is_left
}

/// Asks the engine once the user pauses.
fn ask(ctx: &Context, cx: &mut Cx, state: &mut State) {
    let wanted = state.lookup.text.trim();
    if wanted == state.asked {
        return;
    }
    let now = ctx.input(|i| i.time);
    let waited = now - state.changed_at;
    if waited < PAUSE {
        ctx.request_repaint_after(Duration::from_secs_f64(PAUSE - waited));
        return;
    }
    state.asked = wanted.to_owned();
    if !wanted.is_empty() {
        cx.send(Command::Search(state.asked.clone()));
    }
}

/// What was found, or before somebody types, what they are likely to want.
fn lines<'a>(store: &'a Store, wanted: &str, recent: &'a [Symbol]) -> Vec<Line<'a>> {
    if !wanted.is_empty() {
        let Some((_, found)) = &store.found else {
            return Vec::new();
        };
        let mut found: Vec<&Stock> = found.iter().collect();
        // American stocks are what this is mostly about.
        found.sort_by_key(|s| s.symbol.country() == Country::Kr);
        let line = |s: &'a Stock| Line::Stock(&s.symbol, Some(s));
        return found.into_iter().map(line).collect();
    }
    let held = store.portfolio().into_iter().flat_map(|p| &p.holdings);
    let groups: [(&'static str, Vec<&Symbol>); 3] = [
        (
            tr!("최근에 본 종목", "Recently viewed"),
            recent.iter().collect(),
        ),
        (
            tr!("보유 종목", "Holdings"),
            held.map(|h| &h.symbol).collect(),
        ),
        (
            tr!("관심 종목", "Watchlist"),
            store.watched.iter().collect(),
        ),
    ];
    let mut lines = Vec::new();
    let mut known: Vec<&Symbol> = Vec::new();
    for (i, (title, mut symbols)) in groups.into_iter().enumerate() {
        symbols.retain(|s| !known.contains(s));
        if symbols.is_empty() {
            continue;
        }
        if i > 0 {
            symbols.sort_by_key(|s| s.country() == Country::Kr);
        }
        known.extend(&symbols);
        lines.push(Line::Title(title));
        let line = |s| Line::Stock(s, store.stocks.get(s));
        lines.extend(symbols.into_iter().map(line));
    }
    lines
}

/// Returns the stock that was clicked.
fn list(
    ui: &mut Ui,
    cx: &mut Cx,
    lookup: &Lookup,
    lines: &[Line],
    has_moved: bool,
) -> Option<Symbol> {
    let wanted = lookup.text.trim();
    if lines.is_empty() {
        let is_waiting = !wanted.is_empty()
            && cx
                .store
                .found
                .as_ref()
                .is_none_or(|(text, _)| text != wanted);
        let text = match (wanted.is_empty(), is_waiting) {
            (true, _) => tr!(
                "종목 이름, 코드, 미국 티커로 찾을 수 있습니다.",
                "Search by name, Korean code or US ticker."
            )
            .into(),
            (_, true) => tr!("찾고 있습니다.", "Searching.").into(),
            _ => trf!(
                "'{wanted}'에 맞는 종목이 없습니다.",
                "No stock matches '{wanted}'."
            ),
        };
        page::empty(ui, &text, None);
        return None;
    }
    let mut opened = None;
    let height = lookup::height(ui.ctx());
    sheet::scroll(ui, "found", height, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut index = 0;
        for line in lines {
            match line {
                Line::Title(title) => lookup::title(ui, title),
                Line::Stock(symbol, stock) => {
                    let is_chosen = index == lookup.chosen;
                    if row(ui, cx, symbol, *stock, is_chosen, has_moved) {
                        opened = Some((*symbol).clone());
                    }
                    index += 1;
                }
            }
        }
    });
    opened
}

fn row(
    ui: &mut Ui,
    cx: &mut Cx,
    symbol: &Symbol,
    stock: Option<&Stock>,
    is_chosen: bool,
    has_moved: bool,
) -> bool {
    /// What the star takes at the end.
    const STAR: f32 = 44.0;
    let store = cx.store;
    let name = stock.map_or(symbol.as_str(), |s| &s.name);
    let label = format!("{name} {symbol}");
    let id = ("found", symbol);
    let response = page::choice_row(ui, id, ROW, &label, is_chosen, |ui, rect, _| {
        if is_chosen && has_moved {
            ui.scroll_to_rect(rect, None);
        }
        let (first, second) = (rect.center().y - 10.0, rect.center().y + 10.0);
        let end = rect.right() - STAR;
        let width = (end - rect.left()) * 0.62;
        let at = pos2(rect.left(), first);
        let font = theme::semibold(15.0);
        text::paint_elided(ui, at, width, name, font, theme::text());
        let about = match stock {
            Some(stock) if !stock.market.is_empty() => {
                format!("{symbol} · {}", format::exchange(&stock.market))
            }
            _ => symbol.to_string(),
        };
        let at = pos2(rect.left(), second);
        text::paint_elided(ui, at, width, &about, theme::regular(13.5), theme::muted());
        let Some(quote) = store.quotes.get(symbol) else {
            return;
        };
        let right = Align2::RIGHT_CENTER;
        let price = format::money(symbol.country().currency(), quote.price);
        let room = end - rect.left() - width - 8.0;
        let galley = text::fitted_number(ui, &price, theme::semibold, 15.0, 10.0, room);
        text::put(ui.painter(), pos2(end, first), right, galley, theme::text());
        if let Some(rate) = quote.change_rate() {
            let text = format::percent_fine(rate.abs());
            let trend = Trend::of(rate.round_dp(4));
            paint_change(ui, pos2(end, second), right, &text, trend, 13.5);
        }
    });
    let is_watched = store.is_watched(symbol);
    let label = match is_watched {
        true => trf!("{name} 관심 해제", "Remove {name} from watchlist"),
        false => trf!("{name} 관심 등록", "Add {name} to watchlist"),
    };
    let id = Id::new(("star", symbol));
    // The row reaches farther than its text.
    let at = response.rect.right_center() - vec2(6.0, 0.0);
    let is_star = page::at_end(ui, id, at, 34.0, |ui| {
        star_button(ui, &label, is_watched, theme::data()).clicked()
    });
    if is_star {
        cx.send(Command::Watch(symbol.clone(), !is_watched));
    }
    response.clicked()
}

#[cfg(test)]
mod tests {
    use vs_core::Service;
    use vs_core::sample::SampleService;

    use super::*;

    #[test]
    fn american_stocks_come_first() {
        let service = SampleService::new();
        service.send(Command::Search("a".into()));
        let mut store = Store::default();
        for event in service.poll() {
            store.apply(event);
        }
        let recent = [Symbol::new("005930")];
        let country = |line: &Line| match line {
            Line::Stock(symbol, _) => Some(symbol.country()),
            Line::Title(_) => None,
        };
        let before = lines(&store, "", &recent);
        // What was seen last, then what is held: first the American ones.
        assert_eq!(country(&before[1]), Some(Country::Kr));
        assert_eq!(country(&before[3]), Some(Country::Us));
        let found = lines(&store, "a", &recent);
        let first_korean = found.iter().position(|l| country(l) == Some(Country::Kr));
        let last_american = found.iter().rposition(|l| country(l) == Some(Country::Us));
        assert!(first_korean.is_none_or(|k| last_american.is_some_and(|a| a < k)));
    }
}
