//! The second step of an order: exactly what will be sent, for thirty seconds.

use std::time::Duration;

use eframe::egui::{Align2, Context, Rect, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use vs_core::{
    Command, Currency, Decimal, OrderPrice, OrderSize, Side, Ticket, TradeMode, tr, trf,
};

use super::{Act, Cx, order_name};
use crate::format::{self, own};
use crate::theme;
use crate::ui::chrome;
use crate::ui::icons::Icon;
use crate::ui::page::{self, Note, note};
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{Button, Emphasis, ring, slide_to_confirm};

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
    ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
    // The title and the button name the kind of money, and real money has a slider.
    let title = trf!(
        "{} 주문",
        "{} order",
        order_name(ticket.mode, ticket.draft.side)
    );
    let mut stays = !sheet::head(ui, &title);
    chrome::order_line(ui, is_live);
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
        let button = Button::new(tr!("돌아가기", "Back"))
            .large()
            .width(ui.available_width());
        return stays && !button.show(ui).clicked();
    }
    countdown(ui, left);
    if is_over {
        let text = if state.is_asking {
            tr!("확인하는 중", "Checking")
        } else {
            tr!("다시 확인하기", "Check again")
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
        let text = trf!(
            "밀어서 {}",
            "Slide to place {}",
            order_name(ticket.mode, ticket.draft.side).to_lowercase()
        );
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
    let text = trf!(
        "{} 주문 넣기",
        "Place {} order",
        order_name(ticket.mode, ticket.draft.side).to_lowercase()
    );
    let emphasis = match ticket.draft.side {
        Side::Buy => Emphasis::Buy,
        Side::Sell => Emphasis::Sell,
    };
    let width = ui.available_width();
    ui.horizontal(|ui| {
        const CANCEL: f32 = 104.0;
        let cancel = Button::new(tr!("취소", "Cancel")).large().width(CANCEL);
        *stays &= !cancel.show(ui).clicked();
        let button = Button::new(&text)
            .emphasis(emphasis)
            .large()
            .width(width - CANCEL - 8.0);
        button.show(ui).clicked()
    })
    .inner
}

/// The order in large letters.
fn what(ui: &mut Ui, ticket: &Ticket) {
    /// How far the middles of the three lines are below the upper edge.
    const LINES: [f32; 3] = [10.0, 44.0, 79.0];
    let size = vec2(ui.available_width(), 90.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let draft = &ticket.draft;
    let (side, size) = (format::side(draft.side), own::order_size(draft.size));
    let price = format::order_price(ticket.currency, draft.price);
    let price = match draft.price {
        OrderPrice::Limit(_) => trf!("지정가 {price}", "Limit {price}"),
        OrderPrice::Market => price,
    };
    response.widget_info(|| {
        let text = format!("{} {side} {size} · {price}", ticket.name);
        WidgetInfo::labeled(WidgetType::Label, true, text)
    });
    let at = LINES.map(|y| pos2(rect.left(), rect.top() + y));
    let left = Align2::LEFT_CENTER;
    let symbol = text::line(ui, draft.symbol.as_str(), theme::regular(14.0));
    let room = rect.width() - symbol.size().x - 8.0;
    let font = theme::semibold(15.0);
    let (name, _) = text::paint_elided(ui, at[0], room, &ticket.name, font, theme::text());
    let after = pos2(name.right() + 8.0, at[0].y);
    text::put(ui.painter(), after, left, symbol, theme::muted());
    let color = super::trade::side_color(draft.side);
    let side = text::paint(ui, at[1], left, side, theme::semibold(34.0), color);
    let after = pos2(side.right() + 10.0, at[1].y);
    let room = rect.right() - after.x;
    let galley = text::fitted_number(ui, &size, theme::semibold, 34.0, 15.0, room);
    text::put(ui.painter(), after, left, galley, theme::text());
    let galley = text::fitted_number(ui, &price, theme::semibold, 17.0, 12.0, rect.width());
    text::put(ui.painter(), at[2], left, galley, theme::text());
}

fn facts(ui: &mut Ui, cx: &Cx, ticket: &Ticket) {
    let currency = ticket.currency;
    let money = |value: Decimal| own::sum(currency, value);
    let is_market = matches!(ticket.draft.price, OrderPrice::Market);
    let about = if is_market {
        tr!("예상 금액", "Estimated amount")
    } else {
        tr!("주문 금액", "Order amount")
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        page::fact(ui, about, &money(ticket.amount), theme::text());
        if let OrderSize::Amount(_) = ticket.draft.size {
            page::fact(
                ui,
                tr!("방식", "Type"),
                tr!("금액만큼 시장가로", "For an amount, at market"),
                theme::text(),
            );
        }
        match ticket.fee {
            Some(fee) => page::fact(
                ui,
                tr!("예상 수수료", "Estimated fee"),
                &money(fee),
                theme::text(),
            ),
            None => page::fact(
                ui,
                tr!("예상 수수료", "Estimated fee"),
                tr!("알 수 없음", "Unknown"),
                theme::muted(),
            ),
        };
        if let Some(fee) = ticket.fee {
            let (label, sum) = match ticket.draft.side {
                Side::Buy => (tr!("모두 합해", "Total"), ticket.amount + fee),
                Side::Sell => (tr!("받는 금액", "You receive"), ticket.amount - fee),
            };
            page::fact(ui, label, &money(sum), theme::text());
            let rate = cx.store.portfolio_of(ticket.mode).and_then(|p| p.usd_krw);
            if let (Currency::Usd, Some(rate)) = (currency, rate)
                && let Some(won) = sum.checked_mul(rate)
            {
                let text = trf!(
                    "{} (1달러 {}원)",
                    "{} ($1 = ₩{})",
                    own::sum(Currency::Krw, won.round()),
                    format::index(rate)
                );
                page::fact(ui, tr!("원화로", "In won"), &text, theme::muted());
            }
        }
        if let Some(available) = ticket.available {
            page::fact(
                ui,
                tr!("주문 가능", "Buying power"),
                &money(available),
                theme::muted(),
            );
        }
    });
}

/// How long the order can still be sent as it stands here.
fn countdown(ui: &mut Ui, left: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let center = pos2(rect.left() + 8.0, rect.center().y);
    let is_over = left <= 0.0;
    ring(ui, center, 7.0, left.ceil() / SECONDS, theme::muted());
    let text = if is_over {
        tr!(
            "시간이 지나 무효가 됐습니다. 가격을 다시 확인해 주세요.",
            "The time is up, so this is void. Check the price again."
        )
        .into()
    } else {
        trf!(
            "{}초 안에 확인해야 이 내용대로 주문합니다.",
            "Confirm within {} s to order exactly this.",
            left.ceil() as i64
        )
    };
    let at = pos2(rect.left() + 27.0, rect.center().y);
    let font = theme::regular(14.0);
    text::paint_number(ui, at, Align2::LEFT_CENTER, &text, font, theme::muted());
}
