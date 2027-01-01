//! The form for a new rule. It only makes a draft, and nothing trades before it is created.

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, Id, Layout, Pos2, Rect, RectAlign,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::{Months, NaiveDate};
use vs_core::{
    Command, Country, Currency, Decimal, OrderPrice, RuleDraft, Side, Store, Symbol, TradeMode,
    Trigger,
};

use super::ticket::head;
use super::{Cx, order_name};
use crate::format::{self, particle};
use crate::theme;
use crate::ui::chrome;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::motion::{self, Spring};
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{
    Button, Choice, Emphasis, Field, Touch, focus_ring, segmented, slide_to_confirm,
};

/// What can start an order, in everyday words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Template {
    Fall,
    Rise,
    Bracket,
    Golden,
    Dead,
    RsiLow,
    RsiHigh,
}

use Template::*;

const BY_PRICE: [Template; 3] = [Fall, Rise, Bracket];
const DAILY: [Template; 4] = [Golden, Dead, RsiLow, RsiHigh];

impl Template {
    fn title(self) -> &'static str {
        match self {
            Fall => "가격이 내려오면",
            Rise => "가격이 오르면",
            Bracket => "손절·익절",
            Golden => "골든크로스",
            Dead => "데드크로스",
            RsiLow => "RSI가 낮아지면",
            RsiHigh => "RSI가 높아지면",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Fall => "정한 가격 이하에서 주문",
            Rise => "정한 가격 이상에서 주문",
            Bracket => "먼저 닿는 쪽에서 매도",
            Golden => "짧은 평균이 위로 지날 때",
            Dead => "짧은 평균이 아래로 지날 때",
            RsiLow => "정한 값 이하일 때",
            RsiHigh => "정한 값 이상일 때",
        }
    }

    fn of(trigger: Trigger) -> Self {
        match trigger {
            Trigger::PriceAtMost(_) => Fall,
            Trigger::PriceAtLeast(_) => Rise,
            Trigger::Bracket { .. } => Bracket,
            Trigger::GoldenCross { .. } => Golden,
            Trigger::DeadCross { .. } => Dead,
            Trigger::RsiAtMost { .. } => RsiLow,
            Trigger::RsiAtLeast { .. } => RsiHigh,
        }
    }
}

/// How long the rule waits.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Until {
    Months(u32),
    /// From a draft that somebody else has made.
    Day(NaiveDate),
}

impl Until {
    fn day(self, today: NaiveDate) -> NaiveDate {
        match self {
            Self::Months(count) => today
                .checked_add_months(Months::new(count))
                .unwrap_or(today),
            Self::Day(day) => day,
        }
    }
}

pub(crate) struct Editor {
    symbol: Symbol,
    template: Template,
    price: String,
    stop: String,
    take: String,
    averages: (u16, u16),
    period: u16,
    rsi: String,
    side: Side,
    shares: String,
    is_market: bool,
    limit: String,
    until: Until,
    /// Empty as long as the user hasn't typed one. The rule then gets a fitting one.
    name: String,
    /// A rule for real money is confirmed on a page of its own.
    is_confirming: bool,
}

impl Editor {
    /// With values near the present price, so the form is never empty.
    pub fn new(store: &Store, symbol: &Symbol) -> Self {
        let held = store.holding(symbol, store.mode);
        let is_etf = store.stocks.get(symbol).is_some_and(|s| s.is_etf);
        let now = store.quotes.get(symbol).map(|q| q.price);
        let near = |percent: i64| {
            let Some(now) = now else {
                return String::new();
            };
            let price = now * Decimal::new(100 + percent, 2);
            let price = format::on_tick(symbol, is_etf, price);
            format::price(symbol.country().currency(), price)
        };
        let whole = held.map(|h| h.quantity.floor());
        let shares = whole.filter(|q| !q.is_zero()).unwrap_or(Decimal::ONE);
        Self {
            symbol: symbol.clone(),
            template: if whole.is_some() { Bracket } else { Fall },
            price: near(-5),
            stop: near(-8),
            take: near(15),
            averages: (20, 60),
            period: 14,
            rsi: "30".into(),
            side: if whole.is_some() {
                Side::Sell
            } else {
                Side::Buy
            },
            shares: format::quantity(shares),
            is_market: true,
            limit: near(0),
            until: Until::Months(3),
            name: String::new(),
            is_confirming: false,
        }
    }

    /// Takes a draft over that comes from somewhere else. The user still has to create it.
    #[allow(dead_code)]
    pub fn fill(&mut self, draft: &RuleDraft) {
        let currency = self.currency();
        let price = |value| format::price(currency, value);
        self.template = Template::of(draft.trigger);
        match draft.trigger {
            Trigger::PriceAtMost(value) | Trigger::PriceAtLeast(value) => self.price = price(value),
            Trigger::Bracket {
                stop_loss,
                take_profit,
            } => {
                self.stop = price(stop_loss);
                self.take = price(take_profit);
            }
            Trigger::GoldenCross { short, long } | Trigger::DeadCross { short, long } => {
                self.averages = (short, long);
            }
            Trigger::RsiAtMost { period, value } | Trigger::RsiAtLeast { period, value } => {
                self.period = period;
                self.rsi = format::quantity(value);
            }
        }
        self.side = draft.side;
        self.shares = format::quantity(draft.quantity);
        self.is_market = matches!(draft.price, OrderPrice::Market);
        if let OrderPrice::Limit(value) = draft.price {
            self.limit = price(value);
        }
        self.until = Until::Day(draft.until);
        self.name = draft.name.clone();
    }

    fn currency(&self) -> Currency {
        self.symbol.country().currency()
    }

    fn choose(&mut self, template: Template) {
        self.template = template;
        // Values of the other direction would be reached at once.
        match template {
            Bracket => self.side = Side::Sell,
            RsiLow if self.rsi == "70" => self.rsi = "30".into(),
            RsiHigh if self.rsi == "30" => self.rsi = "70".into(),
            _ => {}
        }
    }

    fn trigger(&self) -> Result<Trigger, &'static str> {
        let known = |text: &str| format::parse(text).filter(|v| *v > Decimal::ZERO);
        let price = || known(&self.price).ok_or("기준 가격을 입력해 주세요.");
        let (short, long) = self.averages;
        let period = self.period;
        let rsi = || {
            let value = known(&self.rsi).ok_or("RSI 값을 입력해 주세요.")?;
            if value < Decimal::ONE_HUNDRED {
                Ok(value)
            } else {
                Err("RSI는 0에서 100 사이입니다.")
            }
        };
        Ok(match self.template {
            Fall => Trigger::PriceAtMost(price()?),
            Rise => Trigger::PriceAtLeast(price()?),
            Bracket => {
                let stop_loss = known(&self.stop).ok_or("손절 가격을 입력해 주세요.")?;
                let take_profit = known(&self.take).ok_or("익절 가격을 입력해 주세요.")?;
                if stop_loss >= take_profit {
                    return Err("손절 가격은 익절 가격보다 낮아야 합니다.");
                }
                Trigger::Bracket {
                    stop_loss,
                    take_profit,
                }
            }
            Golden => Trigger::GoldenCross { short, long },
            Dead => Trigger::DeadCross { short, long },
            RsiLow => Trigger::RsiAtMost {
                period,
                value: rsi()?,
            },
            RsiHigh => Trigger::RsiAtLeast {
                period,
                value: rsi()?,
            },
        })
    }

    fn draft(&self, store: &Store, today: NaiveDate) -> Result<RuleDraft, &'static str> {
        let known = |text: &str| format::parse(text).filter(|v| *v > Decimal::ZERO);
        let trigger = self.trigger()?;
        let quantity = known(&self.shares).ok_or("수량을 입력해 주세요.")?;
        if !quantity.fract().is_zero() {
            return Err("규칙은 1주 단위로만 주문합니다.");
        }
        let price = if self.is_market {
            OrderPrice::Market
        } else {
            OrderPrice::Limit(known(&self.limit).ok_or("주문 가격을 입력해 주세요.")?)
        };
        let until = self.until.day(today);
        if until < today {
            return Err("기간이 이미 지났습니다.");
        }
        let name = match self.name.trim() {
            "" => self.fitting_name(store.name(&self.symbol), trigger),
            name => name.into(),
        };
        Ok(RuleDraft {
            name,
            symbol: self.symbol.clone(),
            trigger,
            side: self.side,
            quantity,
            price,
            until,
        })
    }

    fn fitting_name(&self, name: &str, trigger: Trigger) -> String {
        let side = format::side(self.side);
        let money = |value| format::money(self.currency(), value);
        match trigger {
            Trigger::PriceAtMost(price) => format!("{name} {} 이하 {side}", money(price)),
            Trigger::PriceAtLeast(price) => format!("{name} {} 이상 {side}", money(price)),
            Trigger::Bracket { .. } => format!("{name} 손절·익절"),
            Trigger::GoldenCross { .. } => format!("{name} 골든크로스 {side}"),
            Trigger::DeadCross { .. } => format!("{name} 데드크로스 {side}"),
            Trigger::RsiAtMost { value, .. } => {
                format!("{name} RSI {} 이하 {side}", format::quantity(value))
            }
            Trigger::RsiAtLeast { value, .. } => {
                format!("{name} RSI {} 이상 {side}", format::quantity(value))
            }
        }
    }
}

/// What the rule does, in one sentence.
pub(super) fn sentence(draft: &RuleDraft, name: &str) -> String {
    let currency = draft.symbol.country().currency();
    let money = |value| format::money(currency, value);
    let when = match draft.trigger {
        Trigger::PriceAtMost(price) => {
            format!("{name} 현재가가 {} 이하가 되면", money(price))
        }
        Trigger::PriceAtLeast(price) => {
            format!("{name} 현재가가 {} 이상이 되면", money(price))
        }
        Trigger::Bracket {
            stop_loss,
            take_profit,
        } => format!(
            "{name} 현재가가 {} 이하로 내려가거나 {} 이상으로 오르면",
            money(stop_loss),
            money(take_profit)
        ),
        Trigger::GoldenCross { short, long } => {
            format!("{name}의 {short}일 평균선이 {long}일 평균선을 위로 지나면")
        }
        Trigger::DeadCross { short, long } => {
            format!("{name}의 {short}일 평균선이 {long}일 평균선을 아래로 지나면")
        }
        Trigger::RsiAtMost { period, value } => {
            let value = format::quantity(value);
            format!("{name}의 {period}일 RSI가 {value} 이하가 되면")
        }
        Trigger::RsiAtLeast { period, value } => {
            let value = format::quantity(value);
            format!("{name}의 {period}일 RSI가 {value} 이상이 되면")
        }
    };
    let shares = format::shares(draft.quantity);
    let object = particle(&shares, "을", "를");
    let how = match draft.price {
        OrderPrice::Market => "시장가로".into(),
        OrderPrice::Limit(price) => format!("{}에 지정가로", money(price)),
    };
    let side = format::side(draft.side);
    format!("{when} {shares}{object} {how} {side}합니다.")
}

/// Returns whether the sheet stays.
pub(super) fn edit(
    ctx: &Context,
    cx: &mut Cx,
    editor: &mut Editor,
    is_new: bool,
    from: Option<Rect>,
) -> bool {
    let sheet = Sheet {
        width: 680.0,
        from,
        is_new,
        keeps_input: true,
        top: None,
    };
    let room = ctx.content_rect().height() - 92.0;
    let shown = sheet::show(ctx, "rule", sheet, |ui| {
        ScrollArea::vertical()
            .max_height(room)
            // Otherwise it stays as low as it was before something was added.
            .min_scrolled_height(room)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
                if editor.is_confirming {
                    confirm(ui, cx, editor)
                } else {
                    form(ui, cx, editor)
                }
            })
            .inner
    });
    shown.inner && !shown.is_left
}

fn form(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor) -> bool {
    let store = cx.store;
    let is_live = store.mode == TradeMode::Live;
    let stays = !head(ui, "새 자동매매 규칙");
    chrome::mode_band(ui, is_live);
    stock(ui, store, editor);
    templates(ui, editor);
    values(ui, store, editor, cx.now.date_naive());
    let draft = editor.draft(store, cx.now.date_naive());
    preview(ui, store, editor, draft.as_ref().map_err(|e| *e));
    let text = match is_live {
        true => "다음: 실거래 규칙 확인",
        false => "모의 규칙 만들기",
    };
    let emphasis = if is_live {
        Emphasis::Normal
    } else {
        Emphasis::Primary
    };
    let button = Button::new(text)
        .emphasis(emphasis)
        .enabled(draft.is_ok())
        .large()
        .width(ui.available_width());
    if let (true, Ok(draft)) = (button.show(ui).clicked(), draft) {
        if !is_live {
            cx.send(Command::CreateRule(draft));
            return false;
        }
        editor.is_confirming = true;
    }
    stays
}

/// What a rule for real money means, and the slide that creates it.
fn confirm(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor) -> bool {
    let store = cx.store;
    let stays = !head(ui, "실거래 규칙 확인");
    chrome::mode_band(ui, true);
    let Ok(draft) = editor.draft(store, cx.now.date_naive()) else {
        editor.is_confirming = false;
        return stays;
    };
    well(ui, &sentence(&draft, store.name(&draft.symbol)), 17.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        let until = format::full_day(draft.until);
        for (icon, text) in [
            (
                Icon::Bolt,
                "앱을 닫거나 컴퓨터를 꺼도 계속 실행됩니다. 규칙은 토스증권에 등록됩니다.".into(),
            ),
            (
                Icon::Warning,
                "조건이 맞으면 다시 묻지 않고 실제 돈으로 주문합니다.".into(),
            ),
            (
                Icon::Clock,
                format!("{until}까지 기다리며, 한 번 주문하면 끝납니다."),
            ),
            (
                Icon::Stop,
                "'모두 중지'를 누르면 이 규칙도 멈춥니다.".into(),
            ),
        ] {
            point(ui, icon, &text);
        }
    });
    let text = format!(
        "밀어서 {} 규칙 시작",
        order_name(TradeMode::Live, draft.side)
    );
    if slide_to_confirm(ui, &text, ui.available_width(), true) {
        cx.send(Command::CreateRule(draft));
        return false;
    }
    let back = Button::new("뒤로").width(ui.available_width());
    if back.show(ui).clicked() {
        editor.is_confirming = false;
    }
    stays
}

/// A line of an explanation.
pub(super) fn point(ui: &mut Ui, icon: Icon, text: &str) {
    let width = ui.available_width();
    let galley = text::wrapped(ui, text, theme::regular(14.0), width - 30.0, 6);
    let size = vec2(width, galley.size().y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    let at = pos2(rect.left() + 9.0, rect.top() + 9.0);
    paint_icon(ui.painter(), at, 16.0, icon, theme::MUTED);
    let at = pos2(rect.left() + 30.0, rect.top());
    ui.painter().galley(at, galley, theme::TEXT);
}

/// A sentence that stands out.
pub(super) fn well(ui: &mut Ui, text: &str, size: f32) -> Rect {
    let width = ui.available_width();
    let galley = text::wrapped(ui, text, theme::semibold(size), width - 32.0, 6);
    let size = vec2(width, galley.size().y + 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    let round = CornerRadius::from(14.0);
    ui.painter().rect_filled(rect, round, theme::WELL);
    let at = rect.min + vec2(16.0, 13.0);
    ui.painter().galley(at, galley, theme::TEXT);
    rect
}

/// Which stock the rule is about. Only those that the user has to do with are offered, as
/// any other one can be chosen on the page below.
fn stock(ui: &mut Ui, store: &Store, editor: &mut Editor) {
    let size = vec2(ui.available_width(), 42.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = store.name(&editor.symbol);
    response.widget_info(|| {
        let text = format!("규칙의 종목: {name}");
        WidgetInfo::labeled(WidgetType::Button, true, text)
    });
    let touch = Touch::of(ui, &response);
    let round = CornerRadius::from(theme::RADIUS + 1.0);
    ui.painter().rect_filled(rect, round, touch.fill());
    let inner = rect.shrink2(vec2(14.0, 0.0));
    let left = Align2::LEFT_CENTER;
    let at = inner.left_center();
    let galley = text::elided(ui, name, theme::semibold(15.0), inner.width() * 0.5);
    let end = text::put(ui.painter(), at, left, galley, theme::TEXT);
    let at = pos2(end.right() + 8.0, rect.center().y);
    let font = theme::regular(13.0);
    text::paint(ui, at, left, editor.symbol.as_str(), font, theme::MUTED);
    let at = pos2(inner.right() - 4.0, rect.center().y);
    paint_icon(ui.painter(), at, 11.0, Icon::Choose, theme::MUTED);
    if let Some(quote) = store.quotes.get(&editor.symbol) {
        let price = format::money(editor.currency(), quote.price);
        let text = format!("지금 {price}");
        let at = pos2(inner.right() - 20.0, rect.center().y);
        let font = theme::semibold(14.0);
        text::paint_number(ui, at, Align2::RIGHT_CENTER, &text, font, theme::TEXT);
    }
    focus_ring(ui, &response, rect, theme::RADIUS);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let held = store.portfolio_of(store.mode);
    let held = held.into_iter().flat_map(|p| &p.holdings);
    let mut all: Vec<(&Symbol, &str)> = held.map(|h| (&h.symbol, "보유")).collect();
    for symbol in &store.watched {
        if all.iter().all(|(known, _)| *known != symbol) {
            all.push((symbol, "관심"));
        }
    }
    all.sort_by_key(|(symbol, _)| symbol.country() == Country::Kr);
    menus::menu(&response, RectAlign::BOTTOM_START, |ui| {
        for (symbol, note) in all {
            let is_chosen = *symbol == editor.symbol;
            if menus::choice(ui, store.name(symbol), note, is_chosen).clicked() && !is_chosen {
                let template = editor.template;
                *editor = Editor::new(store, symbol);
                editor.choose(template);
            }
        }
    });
}

fn templates(ui: &mut Ui, editor: &mut Editor) {
    const CARD: f32 = 74.0;
    const SPACE: f32 = 8.0;
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), 2.0 * CARD + SPACE),
        Sense::hover(),
    );
    for (row, list) in [&BY_PRICE[..], &DAILY[..]].into_iter().enumerate() {
        let count = list.len() as f32;
        let width = (rect.width() - (count - 1.0) * SPACE) / count;
        for (i, template) in list.iter().enumerate() {
            let at = vec2(i as f32 * (width + SPACE), row as f32 * (CARD + SPACE));
            let place = Rect::from_min_size(rect.min + at, vec2(width, CARD));
            if card(ui, place, *template, editor.template == *template) {
                editor.choose(*template);
            }
        }
    }
}

fn card(ui: &mut Ui, rect: Rect, template: Template, is_chosen: bool) -> bool {
    let id = ui.id().with(("template", template));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        let name = format!("{}: {}", template.title(), template.about());
        WidgetInfo::selected(WidgetType::RadioButton, true, is_chosen, name)
    });
    let touch = Touch::of(ui, &response);
    let on = motion::on(ui.ctx(), id.with("on"), is_chosen, Spring::QUICK);
    let round = CornerRadius::from(14.0);
    let painter = ui.painter();
    painter.rect_filled(rect, round, touch.fill());
    let wash = theme::ACCENT.gamma_multiply(0.13 * on.clamp(0.0, 1.0));
    painter.rect_filled(rect, round, wash);
    let line = Stroke::new(1.5, theme::ACCENT.gamma_multiply(on.clamp(0.0, 1.0)));
    painter.rect_stroke(rect, round, line, StrokeKind::Inside);
    let inner = rect.shrink2(vec2(12.0, 10.0));
    let sketch = Rect::from_min_size(inner.min, vec2(46.0, 26.0));
    let color = theme::MUTED.lerp_to_gamma(theme::ACCENT, on);
    self::sketch(ui, sketch, template, color);
    let at = pos2(sketch.right() + 10.0, sketch.center().y);
    let room = inner.right() - at.x;
    let font = theme::semibold(13.5);
    text::paint_elided(ui, at, room, template.title(), font, theme::TEXT);
    let at = pos2(inner.left(), rect.bottom() - 17.0);
    let font = theme::regular(12.5);
    text::paint_elided(ui, at, inner.width(), template.about(), font, theme::MUTED);
    focus_ring(ui, &response, rect, 14.0);
    let is_clicked = response.clicked();
    response.on_hover_cursor(CursorIcon::PointingHand);
    is_clicked
}

/// A small drawing of what the rule waits for. Shares of the place, from the lower left.
fn sketch(ui: &Ui, rect: Rect, template: Template, color: Color32) {
    let painter = ui.painter();
    let at = |[x, y]: [f32; 2]| {
        pos2(
            rect.left() + x * rect.width(),
            rect.bottom() - y * rect.height(),
        )
    };
    let curve = |points: &[[f32; 2]], strength: f32| {
        let points: Vec<Pos2> = points.iter().map(|p| at(*p)).collect();
        painter.add(Shape::line(
            points,
            Stroke::new(1.75, color.gamma_multiply(strength)),
        ));
    };
    let level = |y: f32| {
        let ends = [at([0.0, y]), at([1.0, y])];
        let line = Stroke::new(1.0, theme::MUTED.gamma_multiply(0.8));
        painter.extend(Shape::dashed_line(&ends, line, 3.0, 3.0));
    };
    let dot = |place: [f32; 2]| {
        painter.circle_filled(at(place), 3.2, color);
    };
    match template {
        Fall => {
            level(0.25);
            curve(
                &[
                    [0.0, 0.85],
                    [0.2, 0.95],
                    [0.42, 0.55],
                    [0.58, 0.68],
                    [0.85, 0.25],
                ],
                1.0,
            );
            dot([0.85, 0.25]);
        }
        Rise => {
            level(0.78);
            curve(
                &[
                    [0.0, 0.15],
                    [0.2, 0.05],
                    [0.42, 0.45],
                    [0.58, 0.32],
                    [0.85, 0.78],
                ],
                1.0,
            );
            dot([0.85, 0.78]);
        }
        Bracket => {
            level(0.95);
            level(0.05);
            curve(
                &[
                    [0.0, 0.45],
                    [0.18, 0.62],
                    [0.36, 0.36],
                    [0.56, 0.66],
                    [0.8, 0.95],
                ],
                1.0,
            );
            curve(&[[0.56, 0.66], [0.66, 0.36], [0.84, 0.05]], 0.5);
            dot([0.8, 0.95]);
            dot([0.84, 0.05]);
        }
        Golden => {
            curve(&[[0.0, 0.62], [0.5, 0.48], [1.0, 0.52]], 0.5);
            curve(&[[0.0, 0.2], [0.3, 0.14], [0.58, 0.49], [1.0, 0.98]], 1.0);
            dot([0.58, 0.49]);
        }
        Dead => {
            curve(&[[0.0, 0.38], [0.5, 0.52], [1.0, 0.48]], 0.5);
            curve(&[[0.0, 0.8], [0.3, 0.86], [0.58, 0.51], [1.0, 0.02]], 1.0);
            dot([0.58, 0.51]);
        }
        RsiLow => {
            level(0.3);
            curve(
                &[
                    [0.0, 0.6],
                    [0.2, 0.86],
                    [0.45, 0.45],
                    [0.7, 0.12],
                    [1.0, 0.42],
                ],
                1.0,
            );
            dot([0.57, 0.3]);
        }
        RsiHigh => {
            level(0.7);
            curve(
                &[
                    [0.0, 0.4],
                    [0.2, 0.14],
                    [0.45, 0.55],
                    [0.7, 0.88],
                    [1.0, 0.58],
                ],
                1.0,
            );
            dot([0.57, 0.7]);
        }
    }
}

const LABEL: f32 = 22.0;
const FIELD: f32 = 38.0;

/// Fields next to each other with their names above. `widths` are shares of the room.
fn labeled(ui: &mut Ui, names: &[&str], widths: &[f32], mut add: impl FnMut(&mut Ui, usize, Rect)) {
    const SPACE: f32 = 12.0;
    let size = vec2(ui.available_width(), LABEL + FIELD);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let whole: f32 = widths.iter().sum();
    let room = rect.width() - (widths.len() - 1) as f32 * SPACE;
    let mut left = rect.left();
    for (i, (name, width)) in names.iter().zip(widths).enumerate() {
        let width = room * width / whole;
        let at = pos2(left + 2.0, rect.top() + 8.0);
        let font = theme::regular(12.5);
        text::paint_elided(ui, at, width, name, font, theme::MUTED);
        let place = Rect::from_min_size(pos2(left, rect.top() + LABEL), vec2(width, FIELD));
        add(ui, i, place);
        left += width + SPACE;
    }
}

fn put_segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    rect: Rect,
    value: &mut T,
    choices: &[Choice<T>],
) {
    let salt = ("segments", rect.left() as i32, rect.top() as i32);
    inside(ui, salt, rect, Layout::default(), |ui| {
        segmented(ui, value, choices, FIELD, Some(rect.width()));
    });
}

/// How far a price is from the present one.
fn distance(store: &Store, editor: &Editor, text: &str) -> String {
    let now = store.quotes.get(&editor.symbol).map(|q| q.price);
    let rate = format::parse(text)
        .filter(|v| !v.is_zero())
        .zip(now)
        .and_then(|(price, now)| (price - now).checked_div(now));
    match rate {
        Some(rate) if !rate.round_dp(4).is_zero() => {
            format!(" (지금보다 {})", format::signed_percent(rate))
        }
        Some(_) => " (지금과 같음)".into(),
        None => String::new(),
    }
}

fn money_field<'a>(name: &'a str, currency: Currency, width: f32) -> Field<'a> {
    Field {
        is_number: true,
        unit: match currency {
            Currency::Krw => "원",
            Currency::Usd => "$",
        },
        ..Field::new(name, width)
    }
}

fn values(ui: &mut Ui, store: &Store, editor: &mut Editor, today: NaiveDate) {
    let currency = editor.currency();
    let id = Id::new("rule form");
    match editor.template {
        Fall | Rise => {
            let name = format!("기준 가격{}", distance(store, editor, &editor.price));
            labeled(
                ui,
                &[&name, "언제 확인하나"],
                &[1.0, 1.0],
                |ui, i, rect| match i {
                    0 => {
                        let field = money_field("기준 가격", currency, rect.width());
                        field.put(ui, id.with("price"), rect, &mut editor.price);
                    }
                    _ => still(ui, rect, "장이 열려 있는 동안 계속"),
                },
            );
        }
        Bracket => {
            let stop = format!("손절 가격{}", distance(store, editor, &editor.stop));
            let take = format!("익절 가격{}", distance(store, editor, &editor.take));
            labeled(ui, &[&stop, &take], &[1.0, 1.0], |ui, i, rect| match i {
                0 => {
                    let field = money_field("손절 가격", currency, rect.width());
                    field.put(ui, id.with("stop"), rect, &mut editor.stop);
                }
                _ => {
                    let field = money_field("익절 가격", currency, rect.width());
                    field.put(ui, id.with("take"), rect, &mut editor.take);
                }
            });
        }
        Golden | Dead => averages(ui, editor),
        RsiLow | RsiHigh => {
            let names = ["RSI 기준값 (0~100)", "RSI 기간", "언제 확인하나"];
            labeled(ui, &names, &[0.8, 1.2, 1.2], |ui, i, rect| match i {
                0 => {
                    let field = Field {
                        is_number: true,
                        ..Field::new("RSI 기준값", rect.width())
                    };
                    field.put(ui, id.with("rsi"), rect, &mut editor.rsi);
                }
                1 => {
                    let mut choices = vec![
                        Choice::new(9, "9일"),
                        Choice::new(14, "14일"),
                        Choice::new(21, "21일"),
                    ];
                    let other = format!("{}일", editor.period);
                    if choices.iter().all(|c| c.value != editor.period) {
                        choices.push(Choice::new(editor.period, &other));
                    }
                    put_segmented(ui, rect, &mut editor.period, &choices);
                }
                _ => still(ui, rect, "하루 한 번, 장 마감 전"),
            });
        }
    }
    order(ui, editor, currency);
    ending(ui, editor, today);
}

fn averages(ui: &mut Ui, editor: &mut Editor) {
    let names = ["짧은 평균선과 긴 평균선", "언제 확인하나"];
    labeled(ui, &names, &[1.7, 1.0], |ui, i, rect| match i {
        0 => {
            let mut choices = vec![
                Choice::new((5, 20), "5일·20일"),
                Choice::new((20, 60), "20일·60일"),
                Choice::new((60, 120), "60일·120일"),
            ];
            let (short, long) = editor.averages;
            let other = format!("{short}일·{long}일");
            if choices.iter().all(|c| c.value != editor.averages) {
                choices.push(Choice::new(editor.averages, &other));
            }
            put_segmented(ui, rect, &mut editor.averages, &choices);
        }
        _ => still(ui, rect, "하루 한 번, 장 마감 전"),
    });
}

/// What can't be chosen, at the place where a field would be.
fn still(ui: &Ui, rect: Rect, text: &str) {
    let round = CornerRadius::from(theme::RADIUS);
    ui.painter()
        .rect_filled(rect, round, theme::FILL.gamma_multiply(0.6));
    let at = rect.left_center() + vec2(12.0, 0.0);
    let font = theme::regular(13.5);
    text::paint_elided(ui, at, rect.width() - 20.0, text, font, theme::MUTED);
}

fn order(ui: &mut Ui, editor: &mut Editor, currency: Currency) {
    let id = Id::new("rule form");
    let names = ["무엇을 하나", "수량", "주문 방식", "주문 가격"];
    labeled(ui, &names, &[1.0, 0.8, 1.1, 1.0], |ui, i, rect| match i {
        0 if editor.template == Bracket => still(ui, rect, "매도"),
        0 => {
            let sides = [
                Choice::new(Side::Buy, "매수").fill(theme::UP_FILL),
                Choice::new(Side::Sell, "매도").fill(theme::DOWN_FILL),
            ];
            put_segmented(ui, rect, &mut editor.side, &sides);
        }
        1 => {
            let field = Field {
                is_number: true,
                unit: "주",
                ..Field::new("규칙 수량", rect.width())
            };
            field.put(ui, id.with("shares"), rect, &mut editor.shares);
        }
        2 => {
            let kinds = [Choice::new(true, "시장가"), Choice::new(false, "지정가")];
            put_segmented(ui, rect, &mut editor.is_market, &kinds);
        }
        _ if editor.is_market => still(ui, rect, "그때의 가격"),
        _ => {
            let field = money_field("규칙 주문 가격", currency, rect.width());
            field.put(ui, id.with("limit"), rect, &mut editor.limit);
        }
    });
}

fn ending(ui: &mut Ui, editor: &mut Editor, today: NaiveDate) {
    let until = editor.until.day(today);
    let term = format!("기간 ({}까지)", format::short_day(until));
    labeled(
        ui,
        &[&term, "이름 (비워 두면 자동)"],
        &[1.5, 1.0],
        |ui, i, rect| {
            if i == 1 {
                let field = Field::new("규칙 이름", rect.width());
                field.put(ui, Id::new("rule name"), rect, &mut editor.name);
                return;
            }
            let mut choices: Vec<Choice<Until>> =
                [(1, "1개월"), (3, "3개월"), (6, "6개월"), (12, "1년")]
                    .map(|(count, text)| Choice::new(Until::Months(count), text))
                    .into();
            let text;
            if let Until::Day(day) = editor.until {
                text = format::short_day(day);
                choices.push(Choice::new(editor.until, &text));
            }
            put_segmented(ui, rect, &mut editor.until, &choices);
        },
    );
}

fn preview(ui: &mut Ui, store: &Store, editor: &Editor, draft: Result<&RuleDraft, &'static str>) {
    match draft {
        Ok(draft) => {
            well(ui, &sentence(draft, store.name(&editor.symbol)), 14.5);
        }
        Err(missing) => super::ticket::note(ui, missing, false),
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::sample::{self, SampleService};
    use vs_core::{OrderPrice, Service};

    use super::*;

    fn store() -> Store {
        let mut store = Store::default();
        for event in SampleService::new().poll() {
            store.apply(event);
        }
        store
    }

    #[test]
    fn every_template_makes_a_rule() {
        let store = store();
        let today = sample::now().date_naive();
        let mut editor = Editor::new(&store, &Symbol::new("NVDA"));
        for template in BY_PRICE.into_iter().chain(DAILY) {
            editor.choose(template);
            let draft = editor.draft(&store, today).unwrap();
            assert_eq!(Template::of(draft.trigger), template);
            assert!(sentence(&draft, "엔비디아").contains("합니다."));
            assert!(draft.until > today);
        }
    }

    #[test]
    fn a_rule_reads_like_a_sentence() {
        let draft = RuleDraft {
            name: String::new(),
            symbol: Symbol::new("NVDA"),
            trigger: Trigger::PriceAtMost(dec!(150)),
            side: Side::Buy,
            quantity: dec!(10),
            price: OrderPrice::Market,
            until: sample::now().date_naive(),
        };
        assert_eq!(
            sentence(&draft, "엔비디아"),
            "엔비디아 현재가가 $150.00 이하가 되면 10주를 시장가로 매수합니다."
        );
    }

    #[test]
    fn a_stop_above_the_target_is_refused() {
        let store = store();
        let mut editor = Editor::new(&store, &Symbol::new("AAPL"));
        editor.choose(Bracket);
        editor.stop = "300".into();
        assert!(editor.draft(&store, sample::now().date_naive()).is_err());
    }

    #[test]
    fn a_draft_from_elsewhere_fills_the_form() {
        let store = store();
        let today = sample::now().date_naive();
        let mut editor = Editor::new(&store, &Symbol::new("AAPL"));
        let draft = RuleDraft {
            name: "하락 시 매수".into(),
            symbol: Symbol::new("AAPL"),
            trigger: Trigger::RsiAtMost {
                period: 10,
                value: dec!(25),
            },
            side: Side::Buy,
            quantity: dec!(3),
            price: OrderPrice::Limit(dec!(200)),
            until: today + vs_core::chrono::Duration::days(45),
        };
        editor.fill(&draft);
        assert_eq!(editor.draft(&store, today), Ok(draft));
    }
}
