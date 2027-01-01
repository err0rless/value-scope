//! Finds a stock from everywhere, with the keyboard alone if somebody likes.

use std::time::Duration;

use eframe::egui::{Align2, Context, Id, Key, Modifiers, Rect, Sense, Ui, pos2, vec2};
use vs_core::{Command, Country, Stock, Store, Symbol};

use super::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::page;
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{Field, Trend, paint_change, tinted_icon_button};

const ROW: f32 = 50.0;
/// The engine is asked when the user pauses for that long.
const PAUSE: f64 = 0.14;

pub(super) struct State {
    text: String,
    /// What the engine has been asked for.
    asked: String,
    changed_at: f64,
    /// The row that Enter opens.
    chosen: usize,
    is_new: bool,
    recent: Vec<Symbol>,
    /// Keeps the page and only changes the stock of the order panel.
    is_for_order: bool,
}

impl State {
    pub fn new(recent: Vec<Symbol>, is_for_order: bool) -> Self {
        Self {
            text: String::new(),
            asked: String::new(),
            changed_at: 0.0,
            chosen: 0,
            is_new: true,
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
    let sheet = Sheet {
        width: 560.0,
        from: Some(from),
        is_new: std::mem::take(&mut state.is_new),
        keeps_input: false,
        top: Some((ctx.content_rect().height() * 0.11).round()),
    };
    ask(ctx, cx, state);
    let store = cx.store;
    let (wanted, recent) = (state.text.trim().to_owned(), state.recent.clone());
    let lines = lines(store, &wanted, &recent);
    let stocks: Vec<&Symbol> = lines
        .iter()
        .filter_map(|line| match line {
            Line::Stock(symbol, _) => Some(*symbol),
            Line::Title(_) => None,
        })
        .collect();
    let moved = ctx.input_mut(|i| {
        let mut count = |key| i.count_and_consume_key(Modifiers::NONE, key) as isize;
        count(Key::ArrowDown) - count(Key::ArrowUp)
    });
    let last = stocks.len().saturating_sub(1);
    state.chosen = state.chosen.saturating_add_signed(moved).min(last);
    let is_entered = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let shown = sheet::show(ctx, "search", sheet, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
        field(ui, state);
        let height = (ctx.content_rect().height() * 0.62).min(470.0);
        list(ui, cx, state, &lines, height, moved != 0)
    });
    if shown.inner {
        return false;
    }
    if let (true, Some(symbol)) = (is_entered, stocks.get(state.chosen)) {
        state.open(cx, symbol);
        return false;
    }
    !shown.is_left
}

/// Asks the engine once the user pauses.
fn ask(ctx: &Context, cx: &mut Cx, state: &mut State) {
    let wanted = state.text.trim();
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

fn field(ui: &mut Ui, state: &mut State) {
    let id = Id::new("search field");
    let field = Field {
        hint: "종목 이름이나 코드",
        height: 46.0,
        inset: [44.0, 14.0],
        ..Field::new("종목 검색", ui.available_width())
    };
    let response = field.show(ui, id, &mut state.text);
    if response.changed() {
        state.chosen = 0;
        state.changed_at = ui.input(|i| i.time);
    }
    // The field always has the focus here, as there is nothing else to type into.
    if !response.has_focus() {
        response.request_focus();
    }
    let at = pos2(response.rect.left() - 21.0, response.rect.center().y);
    paint_icon(ui.painter(), at, 18.0, Icon::Search, theme::muted());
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
        ("최근에 본 종목", recent.iter().collect()),
        ("보유 종목", held.map(|h| &h.symbol).collect()),
        ("관심 종목", store.watched.iter().collect()),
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

/// Returns whether a stock has been opened.
fn list(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut State,
    lines: &[Line],
    height: f32,
    has_moved: bool,
) -> bool {
    let wanted = state.text.trim();
    if lines.is_empty() {
        let is_waiting = !wanted.is_empty()
            && cx
                .store
                .found
                .as_ref()
                .is_none_or(|(text, _)| text != wanted);
        let text = match (wanted.is_empty(), is_waiting) {
            (true, _) => "종목 이름, 코드, 미국 티커로 찾을 수 있습니다.".into(),
            (_, true) => "찾고 있습니다.".into(),
            _ => format!("'{wanted}'에 맞는 종목이 없습니다."),
        };
        page::empty(ui, &text, None);
        return false;
    }
    let mut is_opened = false;
    sheet::scroll(ui, "found", height, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut index = 0;
        for line in lines {
            match line {
                Line::Title(title) => {
                    let size = vec2(ui.available_width(), 34.0);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let at = pos2(rect.left(), rect.center().y + 3.0);
                    let font = theme::regular(13.0);
                    text::paint(ui, at, Align2::LEFT_CENTER, title, font, theme::muted());
                }
                Line::Stock(symbol, stock) => {
                    let is_chosen = index == state.chosen;
                    if row(ui, cx, symbol, *stock, is_chosen, has_moved) {
                        state.open(cx, symbol);
                        is_opened = true;
                    }
                    index += 1;
                }
            }
        }
    });
    is_opened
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
    let (icon, label, color) = if is_watched {
        (Icon::StarFilled, format!("{name} 관심 해제"), theme::text())
    } else {
        (Icon::Star, format!("{name} 관심 등록"), theme::data())
    };
    let id = Id::new(("star", symbol));
    // The row reaches farther than its text.
    let at = response.rect.right_center() - vec2(6.0, 0.0);
    let is_star = page::at_end(ui, id, at, 34.0, |ui| {
        tinted_icon_button(ui, icon, &label, true, color).clicked()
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
