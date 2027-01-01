//! The second step of an order: exactly what will be sent, for thirty seconds.

use std::time::Duration;

use eframe::egui::{Align, Align2, Context, CornerRadius, Layout, Rect, Sense, Ui, pos2, vec2};
use vs_core::{Command, Currency, Decimal, OrderPrice, OrderSize, Side, Ticket, TradeMode};

use super::{Act, Cx, order_name};
use crate::format;
use crate::theme;

use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::page;
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{Button, Emphasis, close_button, ring, slide_to_confirm};

/// How long a ticket is valid.
const SECONDS: f32 = 30.0;

pub(crate) struct State {
    ticket: Ticket,
    /// An expired one is being checked again.
    is_asking: bool,
}

impl State {
    pub fn new(ticket: Ticket) -> Self {
        Self {
            ticket,
            is_asking: false,
        }
    }
}

/// Returns whether the sheet stays.
pub(super) fn show(
    ctx: &Context,
    cx: &mut Cx,
    state: &mut State,
    is_new: bool,
    from: Option<Rect>,
) -> bool {
    let left = (state.ticket.expires - cx.now).num_milliseconds() as f32 / 1000.0;
    if left > 0.0 {
        // The seconds count down.
        let wait = left.fract().max(0.05);
        ctx.request_repaint_after(Duration::from_secs_f32(wait));
    }
    let sheet = Sheet {
        width: 400.0,
        from,
        is_new,
        keeps_input: false,
        top: None,
    };
    let shown = sheet::show(ctx, "ticket", sheet, |ui| contents(ui, cx, state, left));
    shown.inner && !shown.is_left
}

fn contents(ui: &mut Ui, cx: &mut Cx, state: &mut State, left: f32) -> bool {
    let ticket = &state.ticket;
    let is_live = ticket.mode == TradeMode::Live;
    ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
    // The title and the button name the kind of money, and real money has a slider.
    let title = format!("{} 주문", order_name(ticket.mode, ticket.draft.side));
    let mut stays = !head(ui, &title);
    what(ui, ticket);
    facts(ui, cx, ticket);
    for text in &ticket.blocks {
        note(ui, text, Note::Block);
    }
    for text in &ticket.warnings {
        note(ui, text, Note::Warning);
    }
    let is_over = left <= 0.0;
    if !ticket.blocks.is_empty() {
        let button = Button::new("돌아가기").large().width(ui.available_width());
        return stays && !button.show(ui).clicked();
    }
    countdown(ui, left);
    if is_over {
        let text = if state.is_asking {
            "확인하는 중"
        } else {
            "다시 확인하기"
        };
        let button = Button::new(text)
            .icon(Icon::Refresh)
            .enabled(!state.is_asking)
            .large()
            .width(ui.available_width());
        if button.show(ui).clicked() {
            cx.act(Act::Check(ticket.draft.clone()));
            state.is_asking = true;
        }
        return stays;
    }
    let id = ticket.id;
    let is_confirmed = if is_live {
        // Real money only moves when somebody pulls.
        let text = format!("밀어서 {}", order_name(ticket.mode, ticket.draft.side));
        ui.push_id(id, |ui| {
            slide_to_confirm(ui, &text, ui.available_width(), true)
        })
        .inner
    } else {
        paper_buttons(ui, ticket, &mut stays)
    };
    if is_confirmed {
        cx.send(Command::ConfirmOrder(id));
        return false;
    }
    stays
}

fn paper_buttons(ui: &mut Ui, ticket: &Ticket, stays: &mut bool) -> bool {
    let text = format!("{} 주문 넣기", order_name(ticket.mode, ticket.draft.side));
    let emphasis = match ticket.draft.side {
        Side::Buy => Emphasis::Buy,
        Side::Sell => Emphasis::Sell,
    };
    let width = ui.available_width();
    ui.horizontal(|ui| {
        const CANCEL: f32 = 104.0;
        let cancel = Button::new("취소").large().width(CANCEL);
        *stays &= !cancel.show(ui).clicked();
        let button = Button::new(&text)
            .emphasis(emphasis)
            .large()
            .width(width - CANCEL - 8.0);
        button.show(ui).clicked()
    })
    .inner
}

/// The title of a sheet and the button that closes it. Returns whether it was clicked.
pub(super) fn head(ui: &mut Ui, title: &str) -> bool {
    let size = vec2(ui.available_width(), 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        eframe::egui::WidgetInfo::labeled(eframe::egui::WidgetType::Label, true, title)
    });
    let at = rect.left_center();
    let font = theme::semibold(18.0);
    let galley = text::elided(ui, title, font, rect.width() - 40.0);
    text::put(ui.painter(), at, Align2::LEFT_CENTER, galley, theme::TEXT);
    let layout = Layout::right_to_left(Align::Center);
    inside(ui, "close", rect, layout, |ui| close_button(ui).clicked())
}

/// The order in large letters.
fn what(ui: &mut Ui, ticket: &Ticket) {
    let size = vec2(ui.available_width(), 84.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let round = CornerRadius::from(16.0);
    ui.painter().rect_filled(rect, round, theme::WELL);
    let inner = rect.shrink2(vec2(16.0, 0.0));
    let (first, second) = (rect.top() + 26.0, rect.top() + 55.0);
    let left = Align2::LEFT_CENTER;
    let symbol = ticket.draft.symbol.as_str();
    let symbol = text::line(ui, symbol, theme::regular(13.0));
    let room = inner.width() - symbol.size().x - 8.0;
    let font = theme::semibold(15.0);
    let at = pos2(inner.left(), first);
    let (name, _) = text::paint_elided(ui, at, room, &ticket.name, font, theme::TEXT);
    let at = pos2(name.right() + 8.0, first);
    text::put(ui.painter(), at, left, symbol, theme::MUTED);
    let side = ticket.draft.side;
    let font = theme::semibold(22.0);
    let at = pos2(inner.left(), second);
    let color = super::trade::side_color(side);
    let side = text::paint(ui, at, left, format::side(side), font, color);
    let size = format::order_size(ticket.draft.size);
    let price = format::order_price(ticket.currency, ticket.draft.price);
    let text = match ticket.draft.price {
        OrderPrice::Limit(_) => format!("{size} · 지정가 {price}"),
        OrderPrice::Market => format!("{size} · {price}"),
    };
    let at = pos2(side.right() + 9.0, second);
    let room = inner.right() - at.x;
    let galley = text::fitted_number(ui, &text, theme::semibold, 22.0, 12.0, room);
    text::put(ui.painter(), at, left, galley, theme::TEXT);
}

fn facts(ui: &mut Ui, cx: &Cx, ticket: &Ticket) {
    let currency = ticket.currency;
    let money = |value: Decimal| format::sum(currency, value);
    let is_market = matches!(ticket.draft.price, OrderPrice::Market);
    let about = if is_market {
        "예상 금액"
    } else {
        "주문 금액"
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        page::fact(ui, about, &money(ticket.amount), theme::TEXT);
        if let OrderSize::Amount(_) = ticket.draft.size {
            page::fact(ui, "방식", "금액만큼 시장가로", theme::TEXT);
        }
        match ticket.fee {
            Some(fee) => page::fact(ui, "예상 수수료", &money(fee), theme::TEXT),
            None => page::fact(ui, "예상 수수료", "알 수 없음", theme::QUIET),
        };
        if let Some(fee) = ticket.fee {
            let (label, sum) = match ticket.draft.side {
                Side::Buy => ("모두 합해", ticket.amount + fee),
                Side::Sell => ("받는 금액", ticket.amount - fee),
            };
            page::fact(ui, label, &money(sum), theme::TEXT);
            let rate = cx.store.portfolio_of(ticket.mode).and_then(|p| p.usd_krw);
            if let (Currency::Usd, Some(rate)) = (currency, rate)
                && let Some(won) = sum.checked_mul(rate)
            {
                let text = format!(
                    "{} (1달러 {}원)",
                    format::sum(Currency::Krw, won.round()),
                    format::index(rate)
                );
                page::fact(ui, "원화로", &text, theme::MUTED);
            }
        }
        if let Some(available) = ticket.available {
            page::fact(ui, "주문 가능", &money(available), theme::MUTED);
        }
    });
}

/// What a few words in a well are about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Note {
    /// What to do next.
    Hint,
    /// Something to know before going on.
    Warning,
    /// Something hasn't worked.
    Problem,
    /// Why it can't be done.
    Block,
}

/// Only what has gone wrong has a color, and only in its icon.
pub(super) fn note(ui: &mut Ui, text: &str, note: Note) {
    let width = ui.available_width();
    let galley = text::wrapped(ui, text, theme::regular(13.0), width - 52.0, 8);
    let size = vec2(width, galley.size().y + 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        eframe::egui::WidgetInfo::labeled(eframe::egui::WidgetType::Label, true, text)
    });
    let painter = ui.painter();
    let round = CornerRadius::from(theme::RADIUS + 1.0);
    painter.rect_filled(rect, round, theme::WELL);
    let (icon, color) = match note {
        Note::Hint => (Icon::Info, theme::MUTED),
        Note::Warning => (Icon::Warning, theme::TEXT),
        Note::Problem => (Icon::Warning, theme::CAUTION),
        Note::Block => (Icon::Blocked, theme::CAUTION),
    };
    let at = pos2(rect.left() + 20.0, rect.top() + 19.0);
    paint_icon(painter, at, 15.0, icon, color);
    let at = pos2(rect.left() + 38.0, rect.top() + 10.0);
    painter.galley(at, galley, theme::TEXT);
}

/// How long the order can still be sent as it stands here.
fn countdown(ui: &mut Ui, left: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let center = pos2(rect.left() + 12.0, rect.center().y);
    let is_over = left <= 0.0;
    ring(ui, center, 8.0, left.ceil() / SECONDS, theme::MUTED);
    let text = if is_over {
        "시간이 지나 무효가 됐습니다. 가격을 다시 확인해 주세요.".into()
    } else {
        format!(
            "{}초 안에 확인해야 이 내용대로 주문합니다.",
            left.ceil() as i64
        )
    };
    let at = pos2(rect.left() + 30.0, rect.center().y);
    let font = theme::regular(13.0);
    text::paint_number(ui, at, Align2::LEFT_CENTER, &text, font, theme::MUTED);
}
