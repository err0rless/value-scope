//! Every payment that has come, by month. It tells what was taken for taxes only where the
//! broker has told it.

use eframe::egui::{Align2, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use vs_core::chrono::{Datelike, NaiveDate};
use vs_core::{Currency, Decimal, Received, is_english, tr, trf};

use super::sums::{Book, Both, Line};
use super::{LINE, SIZE, Sums, Table, head, name_of, paint, row};
use crate::app::{Act, Cx};
use crate::format;
use crate::theme;
use crate::ui::icons::Icon;
use crate::ui::page;
use crate::ui::text;
use crate::ui::wheels::Faces;
use crate::ui::widgets::icon_button;

/// What the day takes in front of the name.
const DAY: f32 = 56.0;

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Rate,
    Before,
    Tax,
    Net,
}

/// Returns whether the user has seen enough.
pub fn show(
    ui: &mut Ui,
    cx: &mut Cx,
    sums: &Sums,
    book: &Book,
    all: &[Received],
    edge: f32,
) -> bool {
    use Cell::*;
    let mut is_enough = false;
    let about = trf!("{}건", "{}", all.len());
    page::section_about(
        ui,
        tr!("모든 내역", "All payments"),
        &about,
        false,
        |ui| {
            ui.add_space(-8.0);
            is_enough = icon_button(
                ui,
                Icon::Close,
                tr!("모든 내역 접기", "Close all payments"),
                true,
            )
            .clicked();
        },
    );
    // Without any taxes what was paid is what has come.
    let has_tax = all.iter().any(|r| r.tax > Decimal::ZERO);
    let has_rate = all.iter().any(|r| r.usd_krw.is_some());
    let mut left = Vec::new();
    if has_rate {
        left.push((Rate, 110.0));
    }
    let mut right = vec![(Net, 130.0)];
    if has_tax {
        left.push((Before, 130.0));
        right.insert(0, (Tax, 110.0));
    }
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    // An English day has its month with it.
    let day = if is_english() { 66.0 } else { DAY };
    let table = Table::of(line, edge, day, &left, &right);
    for &(cell, right, _) in table.cells.iter().rev() {
        let (name, what) = match cell {
            Rate => (
                tr!("환율", "FX rate"),
                tr!(
                    "달러로 받은 배당을 원화로 계산할 때 증권사가 쓴 그날의 환율입니다.",
                    "The exchange rate of that day that your broker used to count a dividend in USD as KRW."
                ),
            ),
            Before => (
                tr!("세전", "Before tax"),
                tr!("세금을 떼기 전의 배당입니다.", "The dividend before taxes."),
            ),
            Tax => (
                tr!("세금", "Tax"),
                tr!(
                    "증권사가 알려 준 세금입니다. 알려 주지 않은 배당은 –로 표시합니다.",
                    "Taxes reported by your broker. – means that it has reported none."
                ),
            ),
            Net => (
                tr!("받은 금액", "Received"),
                tr!(
                    "계좌에 실제로 들어온 금액입니다.",
                    "What was actually paid into your account."
                ),
            ),
        };
        head(ui, pos2(right, line.center().y), name, what);
    }
    page::rows(ui, book.lines.len(), LINE, |ui, i| match book.lines[i] {
        Line::Month(first, sum) => month(ui, sums, first, sum),
        Line::Payment(at) => {
            let (r, both) = (&all[at], book.each[at]);
            if payment(ui, cx, sums, &table, at, r, both)
                && let Some(symbol) = &r.symbol
            {
                cx.act(Act::Open(symbol.clone()));
            }
        }
    });
    is_enough
}

/// Nearer to its own payments than to the others.
fn month(ui: &mut Ui, sums: &Sums, first: NaiveDate, sum: Both) {
    let size = vec2(ui.available_width(), LINE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let name = format::year_month(first);
    let sum = sums.both(sum);
    response.widget_info(|| {
        let words = trf!("{name} 합계 {}", "{name} total {}", sum.front());
        WidgetInfo::labeled(WidgetType::Label, true, words)
    });
    let y = rect.bottom() - 13.0;
    let (left, font) = (Align2::LEFT_CENTER, theme::semibold(SIZE));
    text::paint_number(ui, pos2(rect.left(), y), left, &name, font, theme::text());
    let font = (theme::semibold as fn(f32) -> _, SIZE);
    paint(
        ui,
        pos2(rect.right(), y),
        &sum,
        font,
        0.3 * rect.width(),
        theme::text(),
    );
}

fn payment(
    ui: &mut Ui,
    cx: &Cx,
    sums: &Sums,
    table: &Table<Cell>,
    at: usize,
    r: &Received,
    both: Both,
) -> bool {
    let name = name_of(cx.store, r.symbol.as_ref());
    // Everything in the row goes by the same rate.
    let share = |part: Decimal| {
        let won = both[0].and_then(|won| won.checked_div(r.net)?.checked_mul(part));
        sums.of(r.currency, part, won)
    };
    let text = |cell: Cell| match cell {
        Cell::Rate => r
            .usd_krw
            .filter(|_| r.currency == Currency::Usd)
            .map(|rate| {
                let text = format::number(rate, 2);
                text.into()
            }),
        Cell::Before => Some(share(r.amount)),
        Cell::Tax => Some(match r.tax > Decimal::ZERO {
            true => share(r.tax),
            false => format::UNKNOWN.to_owned().into(),
        }),
        Cell::Net => Some(sums.of(r.currency, r.net, both[0])),
    };
    let texts: Vec<_> = table.cells.iter().map(|(cell, ..)| text(*cell)).collect();
    let spoken = spoken(
        r,
        name,
        table.cells.iter().map(|(cell, ..)| *cell).zip(&texts),
    );
    let is_way = r.symbol.is_some();
    let response = row(ui, ("payment", at), LINE, &spoken, is_way, |ui, rect| {
        let left = Align2::LEFT_CENTER;
        let day = match is_english() {
            true => format::month_day(r.day),
            false => format!("{}일", r.day.day()),
        };
        let font = theme::regular(SIZE);
        let at = rect.left_center();
        text::paint_number(ui, at, left, &day, font, theme::muted());
        for ((cell, right, width), text) in table.cells.iter().zip(&texts) {
            let Some(text) = text else { continue };
            let (font, color) = match cell {
                Cell::Net => (theme::semibold as fn(f32) -> _, theme::text()),
                Cell::Before => (theme::regular as fn(f32) -> _, theme::text()),
                _ => (theme::regular as fn(f32) -> _, theme::muted()),
            };
            let at = pos2(*right, rect.center().y);
            paint(ui, at, text, (font, SIZE), width - 8.0, color);
        }
        let at = pos2(table.name.min, rect.center().y);
        let room = table.name.span() - 12.0;
        text::paint_elided(ui, at, room, name, theme::regular(SIZE), theme::text());
    });
    response.clicked()
}

fn spoken<'a>(
    r: &Received,
    name: &str,
    cells: impl Iterator<Item = (Cell, &'a Option<Faces<String>>)>,
) -> String {
    let mut words = format!("{} {name}", format::full_day(r.day));
    for (cell, text) in cells {
        let name = match cell {
            Cell::Rate => tr!("환율", "FX rate"),
            Cell::Before => tr!("세전", "Before tax"),
            Cell::Tax => tr!("세금", "Tax"),
            Cell::Net => tr!("받은 금액", "Received"),
        };
        let Some(text) = text else { continue };
        match text.front().as_str() {
            format::UNKNOWN => words += &trf!(", {name} 알 수 없음", ", {name} unknown"),
            text => words += &format!(", {name} {text}"),
        }
    }
    words
}
