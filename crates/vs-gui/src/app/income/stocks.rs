//! What each stock brings, in a table: those that the user has, by what is expected of them, and
//! then those that they have sold, of which there only is what has come.

use std::cmp::Reverse;

use eframe::egui::emath::TSTransform;
use eframe::egui::{Align2, Rect, Ui, pos2, vec2};
use vs_core::{Country, Decimal, Holding, Link, Source as From, Store, Symbol, tr, trf};

use super::sums::{Book, Each, Source, held};
use super::{Found, Sums, Table, head, name_of, paint, percent, row};
use crate::app::{Act, Cx, Page, lists};
use crate::format::{self, own};
use crate::theme;
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::page::{self, Note};
use crate::ui::text;
use crate::ui::wheels::Faces;
use crate::ui::widgets::{Button, skeleton};

const ROW: f32 = 46.0;
const SIZE: f32 = 15.0;
/// What stands in front of the first stock of each group.
const GROUP: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Quantity,
    PerShare,
    Yield,
    Expected,
    OnCost,
    Received,
}

/// A stock, and what there is to say about it.
struct Stock<'a> {
    group: &'static str,
    symbol: Option<&'a Symbol>,
    held: Option<(&'a Holding, Each<'a>)>,
    got: Option<&'a Source>,
}

/// All of them in their order. As long as some are on their way that is the one of their
/// values, or the rows would jump with every answer.
fn all<'a>(
    store: &'a Store,
    sums: &'a Sums,
    book: Option<&'a Book>,
    korea: bool,
) -> Vec<Stock<'a>> {
    let got = |symbol: &Symbol| {
        let mut all = book?.stocks.iter();
        all.find(|source| source.symbol.as_ref() == Some(symbol))
    };
    let mut stocks: Vec<Stock> = held(sums.portfolio)
        .map(|h| Stock {
            group: lists::country_name(h.country),
            symbol: Some(&h.symbol),
            held: Some((h, Each::of(store, &h.symbol))),
            got: got(&h.symbol),
        })
        .collect();
    let is_waiting = |stock: &Stock| matches!(stock.held, Some((_, Each::Waiting)));
    let is_told = !stocks.iter().any(is_waiting);
    stocks.sort_by_key(|stock| {
        let (h, each) = stock.held.expect("these are held");
        let (kind, sum) = match each {
            _ if !is_told => (0, Decimal::ZERO),
            Each::Known(each) if each.is_zero() => (2, each),
            Each::Known(each) => (0, each.saturating_mul(h.quantity)),
            _ => (1, Decimal::ZERO),
        };
        let is_second = (h.country == Country::Kr) != korea;
        (is_second, kind, Reverse(sum), Reverse(h.value), &h.symbol)
    });
    let is_held = |source: &Source| {
        let symbol = source.symbol.as_ref();
        symbol.is_some_and(|symbol| held(sums.portfolio).any(|h| h.symbol == *symbol))
    };
    let sold = book.into_iter().flat_map(|book| &book.stocks);
    stocks.extend(sold.filter(|source| !is_held(source)).map(|source| Stock {
        group: tr!("판 종목", "Sold"),
        symbol: source.symbol.as_ref(),
        held: None,
        got: Some(source),
    }));
    stocks
}

pub fn show(ui: &mut Ui, cx: &mut Cx, sums: &Sums, found: &Found, edge: f32) {
    use Cell::*;
    const LEFT: [(Cell, f32); 3] = [(Quantity, 72.0), (PerShare, 104.0), (Yield, 92.0)];
    const RIGHT: [(Cell, f32); 3] = [(Expected, 128.0), (OnCost, 100.0), (Received, 126.0)];
    let store = cx.store;
    let book = match found {
        Found::Known(book, _) => Some(*book),
        _ => None,
    };
    let stocks = all(store, sums, book, cx.choices.holds_korea_first);
    if stocks.is_empty() {
        return;
    }
    let about = match stocks.len() {
        count @ 7.. => trf!("{count}개", "{count}"),
        _ => String::new(),
    };
    let top = ui.cursor().top();
    page::section_about(ui, tr!("종목별", "By stock"), &about, false, |_| {});
    let line = Rect::from_min_size(
        pos2(ui.cursor().left(), top),
        vec2(ui.available_width(), 20.0),
    );
    let table = Table::of(line, edge, GROUP, &LEFT, &RIGHT);
    for &(cell, right, _) in table.cells.iter().rev() {
        let (name, what) = match cell {
            Quantity => continue,
            PerShare => (
                tr!("주당 배당", "Per share"),
                tr!(
                    "한 주에 최근 1년 동안 나온 배당입니다. 세금을 떼기 전입니다.",
                    "Dividends of one share over the last 12 months, before tax."
                ),
            ),
            Yield => (
                tr!("주가 대비", "Yield"),
                tr!(
                    "주당 배당을 지금 주가로 나눈 값입니다.",
                    "Dividends per share divided by the current price."
                ),
            ),
            Expected => (
                tr!("1년 예상", "Next 12 mo"),
                tr!(
                    "지금 가진 수량에 주당 배당을 곱했습니다. 앞으로도 최근 1년만큼 나온다는 뜻은 \
                 아닙니다.",
                    "Dividends per share times the shares you hold now. That doesn't mean they will go on as in the last 12 months."
                ),
            ),
            OnCost => (
                tr!("산 가격 대비", "Yield on cost"),
                tr!(
                    "주당 배당을 내가 산 평균 가격으로 나눈 값입니다.",
                    "Dividends per share divided by your average cost."
                ),
            ),
            Received => (
                tr!("지금까지 받음", "Received"),
                tr!(
                    "이 계좌에 들어온 배당을 모두 더했습니다. 달러로 받은 배당을 원화로 볼 때는 받은 \
                 날의 환율을 씁니다.",
                    "All dividends paid into this account. In KRW, those in USD are counted at the exchange rate of their day."
                ),
            ),
        };
        head(ui, pos2(right, line.center().y), name, what);
    }
    page::rows(ui, stocks.len(), ROW, |ui, i| {
        let stock = &stocks[i];
        if i == 0 || stocks[i - 1].group != stock.group {
            let at = ui.cursor().min + vec2(0.0, ROW / 2.0);
            let font = theme::regular(13.5);
            let left = Align2::LEFT_CENTER;
            text::paint(ui, at, left, stock.group, font, theme::muted());
        }
        if stock_row(ui, store, sums, &table, stock, i, found)
            && let Some(symbol) = stock.symbol
        {
            cx.act(Act::Open(symbol.clone()));
        }
    });
    unknown(ui, cx, &stocks);
}

fn stock_row(
    ui: &mut Ui,
    store: &Store,
    sums: &Sums,
    table: &Table<Cell>,
    stock: &Stock,
    i: usize,
    found: &Found,
) -> bool {
    let id = ui.id().with(("stock", stock.symbol, stock.held.is_some()));
    // One that gets another place goes over there.
    let target = i as f32 * ROW;
    let way = motion::follow(ui.ctx(), id.with("place"), target, Spring::SMOOTH) - target;
    let name = name_of(store, stock.symbol);
    let cells: Vec<_> = table.cells.iter().rev().collect();
    let texts: Vec<Text> = cells
        .iter()
        .map(|(cell, ..)| text_of(sums, stock, *cell, found))
        .collect();
    let spoken = spoken(
        name,
        stock,
        cells.iter().map(|(cell, ..)| *cell).zip(&texts),
    );
    let why = match stock.held {
        Some((_, Each::Unknown(why))) => Some(why),
        _ => None,
    };
    let is_way = stock.symbol.is_some();
    motion::moved(ui, TSTransform::from_translation(vec2(0.0, way)), |ui| {
        let response = row(ui, id, ROW, &spoken, is_way, |ui, rect| {
            let y = rect.center().y;
            for ((_, right, width), text) in cells.iter().zip(&texts) {
                let at = pos2(*right, y);
                let (font, color) = match text.is_strong {
                    true => (theme::semibold as fn(f32) -> _, theme::text()),
                    false if text.is_quiet => (theme::regular as fn(f32) -> _, theme::muted()),
                    false => (theme::regular as fn(f32) -> _, theme::text()),
                };
                match &text.faces {
                    Some(faces) => {
                        paint(ui, at, faces, (font, SIZE), width - 8.0, color);
                    }
                    None => skeleton(ui, at - vec2(52.0, 0.0), 52.0, 11.0),
                }
            }
            // A long name may use what a short quantity leaves of its column.
            let quantity = texts.first().and_then(|text| text.faces.as_ref());
            let taken = quantity.map_or(0.0, |text| {
                text::number(ui, text.front(), theme::regular(SIZE))
                    .size()
                    .x
            });
            let end = cells
                .first()
                .map_or(table.name.max, |(_, right, _)| right - taken);
            let at = pos2(table.name.min, y);
            let room = end - 16.0 - at.x;
            text::paint_elided(ui, at, room, name, theme::semibold(SIZE), theme::text());
        });
        if let Some(why) = why {
            menus::explain(&response, 320.0, |ui| {
                text::paragraph(ui, why, 13.5, theme::text());
            });
        }
        response.clicked()
    })
}

/// What stands in a column. Nothing at all while it is on its way.
struct Text {
    faces: Option<Faces<String>>,
    is_strong: bool,
    is_quiet: bool,
}

fn text_of(sums: &Sums, stock: &Stock, cell: Cell, found: &Found) -> Text {
    let quiet = |text: &str| Text {
        faces: Some(text.to_owned().into()),
        is_strong: false,
        is_quiet: true,
    };
    let plain = |text: String| Text {
        faces: Some(text.into()),
        is_strong: false,
        is_quiet: false,
    };
    const WAITING: Text = Text {
        faces: None,
        is_strong: false,
        is_quiet: false,
    };
    if cell == Cell::Received {
        return match (stock.got, found) {
            (Some(got), _) => Text {
                faces: Some(sums.of(got.currency, got.own, got.both[0])),
                is_strong: false,
                is_quiet: false,
            },
            (None, Found::Known(..)) => quiet(tr!("없음", "None")),
            (None, Found::Unknown(_)) => quiet(format::UNKNOWN),
            (None, Found::Waiting) => WAITING,
        };
    }
    // Of what was sold there is nothing to expect.
    let Some((h, each)) = stock.held else {
        return quiet("");
    };
    if cell == Cell::Quantity {
        return quiet(&own::shares(h.quantity));
    }
    let each = match each {
        Each::Known(each) => each,
        Each::Unknown(_) => return quiet(format::UNKNOWN),
        Each::Waiting => return WAITING,
    };
    if each.is_zero() {
        return quiet(if cell == Cell::PerShare {
            tr!("없음", "None")
        } else {
            ""
        });
    }
    let rate = |price: Decimal| {
        let price = Some(price).filter(|price| *price > Decimal::ZERO);
        let rate = price.and_then(|price| each.checked_div(price));
        rate.map_or_else(|| quiet(format::UNKNOWN), |rate| plain(percent(rate)))
    };
    match cell {
        Cell::PerShare => plain(format::per_share(h.currency, each)),
        Cell::Yield => rate(h.price),
        Cell::OnCost => rate(h.average_price),
        _ => match each.checked_mul(h.quantity) {
            Some(sum) => Text {
                faces: Some(sums.now(h.currency, sum)),
                is_strong: true,
                is_quiet: false,
            },
            None => quiet(format::UNKNOWN),
        },
    }
}

/// The row as screen readers say it.
fn spoken<'a>(name: &str, stock: &Stock, cells: impl Iterator<Item = (Cell, &'a Text)>) -> String {
    let mut words = match stock.symbol {
        Some(_) => trf!("{name} 종목 보기", "{name}, open stock page"),
        None => name.to_owned(),
    };
    if stock.held.is_none() {
        words += tr!(", 판 종목", ", sold");
    }
    for (cell, text) in cells {
        let name = match cell {
            Cell::Quantity => tr!("보유", "Held"),
            Cell::PerShare => tr!("주당 배당", "Per share"),
            Cell::Yield => tr!("주가 대비", "Yield"),
            Cell::Expected => tr!("1년 예상", "Next 12 mo"),
            Cell::OnCost => tr!("산 가격 대비", "Yield on cost"),
            Cell::Received => tr!("지금까지 받음", "Received"),
        };
        let text = text
            .faces
            .as_ref()
            .map_or(tr!("확인 중", "checking"), |faces| faces.front());
        match text {
            "" => {}
            format::UNKNOWN => words += &trf!(", {name} 알 수 없음", ", {name} unknown"),
            text => words += &format!(", {name} {text}"),
        }
    }
    words
}

/// Says once why there are stocks of which nobody knows what they pay, and what would help.
fn unknown(ui: &mut Ui, cx: &mut Cx, stocks: &[Stock]) {
    const MOST: usize = 4;
    let mut reasons: Vec<(&str, Vec<&Symbol>)> = Vec::new();
    for stock in stocks {
        let (Some((_, Each::Unknown(why))), Some(symbol)) = (stock.held, stock.symbol) else {
            continue;
        };
        match reasons.iter_mut().find(|(other, _)| *other == why) {
            Some((_, symbols)) => symbols.push(symbol),
            None => reasons.push((why, vec![symbol])),
        }
    }
    if reasons.is_empty() {
        return;
    }
    let is_keyless = |symbols: &[&Symbol]| {
        symbols.iter().any(|symbol| {
            let source = match symbol.country() {
                Country::Us => From::Tiingo,
                Country::Kr => From::Dart,
            };
            cx.store.link(source) == &Link::Missing
        })
    };
    // What the button helps against stands right above it.
    reasons.sort_by_key(|(_, symbols)| is_keyless(symbols));
    let is_keyless = reasons
        .last()
        .is_some_and(|(_, symbols)| is_keyless(symbols));
    ui.add_space(22.0);
    ui.scope(|ui| {
        ui.set_max_width(ui.available_width().min(page::READABLE + 120.0));
        for (why, symbols) in &reasons {
            let names: Vec<&str> = symbols
                .iter()
                .take(MOST)
                .map(|s| cx.store.name(s))
                .collect();
            let others = match symbols.len().checked_sub(MOST) {
                Some(others @ 1..) => trf!(" 외 {others}개", " and {others} more"),
                _ => String::new(),
            };
            let words = trf!(
                "예상에서 뺀 종목: {}{others}. {why}",
                "Not in the estimate: {}{others}. {why}",
                names.join(", ")
            );
            page::note(ui, &words, Note::Hint);
            ui.add_space(8.0);
        }
    });
    if is_keyless
        && Button::new(tr!("설정 열기", "Open settings"))
            .small()
            .show(ui)
            .clicked()
    {
        cx.act(Act::Go(Page::Settings));
    }
}
