//! The form for a new rule, and what a rule for real money is confirmed with. The form only
//! makes a draft, and nothing trades before it is created.

use std::time::Duration;

use eframe::egui::{
    Align, Align2, Color32, Context, Id, Key, Layout, Pos2, Rect, RectAlign, Sense, Shape, Stroke,
    Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use vs_core::chrono::{Datelike, Months, NaiveDate};
use vs_core::{
    AiState, AiTask, Command, Country, Currency, Decimal, OrderPrice, RuleDraft, RuleTicket, Side,
    Store, Symbol, TradeMode, Trigger, tr, trf,
};

use super::{Act, Cx, ai, order_name};
use crate::format::{self, own, particle};
use crate::theme;
use crate::ui::chrome;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::inside;
use crate::ui::menus;
use crate::ui::page::{self, Note, note, point};
use crate::ui::sheet::{self, Sheet};
use crate::ui::text;
use crate::ui::widgets::{AROUND_WORD, Button, Choice, Emphasis, Field, slide_to_confirm, words};

/// Seconds after which an answer doesn't come any more.
const PATIENCE: f64 = 10.0;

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
            Fall => tr!("가격이 내려오면", "Price falls"),
            Rise => tr!("가격이 오르면", "Price rises"),
            Bracket => tr!("손절·익절", "Stop-loss/take-profit"),
            Golden => tr!("골든크로스", "Golden cross"),
            Dead => tr!("데드크로스", "Death cross"),
            RsiLow => tr!("RSI가 낮아지면", "RSI falls"),
            RsiHigh => tr!("RSI가 높아지면", "RSI rises"),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Fall => tr!("정한 가격 이하에서 주문", "Orders at a price or lower"),
            Rise => tr!("정한 가격 이상에서 주문", "Orders at a price or higher"),
            Bracket => tr!("먼저 닿는 쪽에서 매도", "Sells at whichever comes first"),
            Golden => tr!("짧은 평균이 위로 지날 때", "Short average crosses above"),
            Dead => tr!("짧은 평균이 아래로 지날 때", "Short average crosses below"),
            RsiLow => tr!("정한 값 이하일 때", "At a value or lower"),
            RsiHigh => tr!("정한 값 이상일 때", "At a value or higher"),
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
    /// The limits of the two orders of a bracket. An empty one is the price that is waited for.
    loss: String,
    profit: String,
    until: Until,
    /// Empty as long as the user hasn't typed one. The rule then gets a fitting one.
    name: String,
    /// A rule for real money is confirmed on a page of its own.
    confirming: Option<Proposal>,
    wish: Wish,
}

/// A rule for real money that waits for a pull. What is shown with it is what starts, whatever
/// happens to the form, and only after it was checked.
pub(crate) struct Proposal {
    draft: RuleDraft,
    /// When it was asked for, in seconds.
    asked_at: Option<f64>,
    ticket: Option<RuleTicket>,
}

impl Proposal {
    pub fn new(draft: RuleDraft) -> Self {
        Self {
            draft,
            asked_at: None,
            ticket: None,
        }
    }

    /// The answer may be to a question that nobody asks any more.
    pub fn take(&mut self, ticket: RuleTicket) {
        if self.ticket.is_none() && ticket.draft == self.draft {
            // What starts is what the broker gets, and the page says so.
            self.draft.price = ticket.price;
            self.ticket = Some(ticket);
        }
    }

    /// Asks once what there is to know. Returns whether the answer doesn't come any more.
    fn ask(&mut self, ui: &Ui, cx: &mut Cx) -> bool {
        let now = ui.input(|i| i.time);
        if self.ticket.is_some() {
            return false;
        }
        let asked_at = *self.asked_at.get_or_insert_with(|| {
            cx.send(Command::CheckRule(self.draft.clone()));
            now
        });
        let left = asked_at + PATIENCE - now;
        if left > 0.0 {
            let wait = Duration::from_secs_f64(left + 0.01);
            ui.ctx().request_repaint_after(wait);
        }
        left <= 0.0
    }
}

/// What the user has written in their own words, for an assistant that fills in the form.
#[derive(Default)]
struct Wish {
    text: String,
    /// What the assistant is working on.
    asked: Option<AiTask>,
    /// Whose values are in the form.
    filled_by: Option<String>,
    /// What it could not do, or needs to know.
    problem: Option<String>,
}

impl Editor {
    /// What the user is asked about, after the form.
    pub fn proposal(&mut self) -> Option<&mut Proposal> {
        self.confirming.as_mut()
    }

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
            loss: String::new(),
            profit: String::new(),
            until: Until::Months(3),
            name: String::new(),
            confirming: None,
            wish: Wish::default(),
        }
    }

    /// Takes a draft over that comes from somewhere else. The user still has to create it.
    fn fill(&mut self, draft: &RuleDraft) {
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
        self.loss.clear();
        self.profit = draft.profit_limit.map(price).unwrap_or_default();
        if let OrderPrice::Limit(value) = draft.price {
            match self.template {
                Bracket => self.loss = price(value),
                _ => self.limit = price(value),
            }
        }
        self.until = Until::Day(draft.until);
        self.name = draft.name.clone();
    }

    /// Takes over what the assistant has answered, once.
    fn take_answer(&mut self, store: &Store) {
        let Some(task) = &self.wish.asked else {
            return;
        };
        let state = ai::find(store, task).map(|job| &job.state);
        match state {
            Some(AiState::Working) => return,
            Some(AiState::Done(answer)) => match &answer.rule {
                // Another stock has other prices.
                Some(rule) if rule.symbol == self.symbol => {
                    self.fill(rule);
                    self.wish.filled_by = Some(ai::author(answer));
                }
                _ => {
                    self.wish.problem = Some(
                        tr!(
                            "이 종목의 규칙으로 옮기지 못했습니다.",
                            "Couldn't turn this into a rule for this stock."
                        )
                        .into(),
                    )
                }
            },
            Some(AiState::Failed(why)) => self.wish.problem = Some(why.clone()),
            // It was canceled.
            Some(AiState::Canceled) | None => {}
        }
        self.wish.asked = None;
    }

    /// Nobody needs an answer any more when the form is gone.
    fn cancel(&mut self, cx: &mut Cx) {
        let task = self.wish.asked.take();
        let job = task.and_then(|task| ai::find(cx.store, &task));
        if let Some(job) = job.filter(|job| job.state == AiState::Working) {
            cx.send(Command::CancelAi(job.id));
        }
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

    /// The broker takes the two orders of a bracket only with limits.
    fn is_limit_only(&self, store: &Store) -> bool {
        self.template == Bracket && store.mode == TradeMode::Live
    }

    /// What the order is made for, and the one that takes a profit if that is another one.
    fn prices(
        &self,
        trigger: Trigger,
        is_market: bool,
    ) -> Result<(OrderPrice, Option<Decimal>), &'static str> {
        let known = |text: &str| format::parse(text).filter(|v| *v > Decimal::ZERO);
        if is_market {
            return Ok((OrderPrice::Market, None));
        }
        let Trigger::Bracket {
            stop_loss,
            take_profit,
        } = trigger
        else {
            let limit = known(&self.limit)
                .ok_or(tr!("주문 가격을 입력해 주세요.", "Enter an order price."))?;
            return Ok((OrderPrice::Limit(limit), None));
        };
        // Above the price that starts it an order would wait, and the other one is gone.
        let limit = |text: &str, at: Decimal, wrong| match text.trim() {
            "" => Ok(at),
            text => known(text).filter(|price| *price <= at).ok_or(wrong),
        };
        let wrong = tr!(
            "손절 주문 가격은 손절 가격과 같거나 낮아야 합니다.",
            "The order price of the stop-loss must be at or below the stop-loss price."
        );
        let loss = limit(&self.loss, stop_loss, wrong)?;
        let wrong = tr!(
            "익절 주문 가격은 익절 가격과 같거나 낮아야 합니다.",
            "The order price of the take-profit must be at or below the take-profit \
             price."
        );
        let profit = limit(&self.profit, take_profit, wrong)?;
        Ok((OrderPrice::Limit(loss), Some(profit)))
    }

    fn trigger(&self) -> Result<Trigger, &'static str> {
        let known = |text: &str| format::parse(text).filter(|v| *v > Decimal::ZERO);
        let price = || {
            known(&self.price).ok_or(tr!("기준 가격을 입력해 주세요.", "Enter a trigger price."))
        };
        let (short, long) = self.averages;
        let period = self.period;
        let rsi = || {
            let value =
                known(&self.rsi).ok_or(tr!("RSI 값을 입력해 주세요.", "Enter an RSI value."))?;
            if value < Decimal::ONE_HUNDRED {
                Ok(value)
            } else {
                Err(tr!(
                    "RSI는 0에서 100 사이입니다.",
                    "The RSI is between 0 and 100."
                ))
            }
        };
        Ok(match self.template {
            Fall => Trigger::PriceAtMost(price()?),
            Rise => Trigger::PriceAtLeast(price()?),
            Bracket => {
                let stop_loss = known(&self.stop).ok_or(tr!(
                    "손절 가격을 입력해 주세요.",
                    "Enter a stop-loss price."
                ))?;
                let take_profit = known(&self.take).ok_or(tr!(
                    "익절 가격을 입력해 주세요.",
                    "Enter a take-profit price."
                ))?;
                if stop_loss >= take_profit {
                    return Err(tr!(
                        "손절 가격은 익절 가격보다 낮아야 합니다.",
                        "The stop-loss price must be lower than the take-profit price."
                    ));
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
        let quantity =
            known(&self.shares).ok_or(tr!("수량을 입력해 주세요.", "Enter the quantity."))?;
        if !quantity.fract().is_zero() {
            return Err(tr!(
                "규칙은 1주 단위로만 주문합니다.",
                "Rules only order whole shares."
            ));
        }
        let is_market = self.is_market && !self.is_limit_only(store);
        let (price, profit_limit) = self.prices(trigger, is_market)?;
        let until = self.until.day(today);
        if until < today {
            return Err(tr!(
                "기간이 이미 지났습니다.",
                "This date has already passed."
            ));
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
            profit_limit,
            until,
        })
    }

    fn fitting_name(&self, name: &str, trigger: Trigger) -> String {
        let side = format::side(self.side);
        let money = |value| format::money(self.currency(), value);
        match trigger {
            Trigger::PriceAtMost(price) => trf!(
                "{name} {} 이하 {side}",
                "{side} {name} at {} or lower",
                money(price)
            ),
            Trigger::PriceAtLeast(price) => trf!(
                "{name} {} 이상 {side}",
                "{side} {name} at {} or higher",
                money(price)
            ),
            Trigger::Bracket { .. } => trf!("{name} 손절·익절", "{name} stop-loss/take-profit"),
            Trigger::GoldenCross { .. } => {
                trf!("{name} 골든크로스 {side}", "{side} {name} on golden cross")
            }
            Trigger::DeadCross { .. } => {
                trf!("{name} 데드크로스 {side}", "{side} {name} on death cross")
            }
            Trigger::RsiAtMost { value, .. } => {
                trf!(
                    "{name} RSI {} 이하 {side}",
                    "{side} {name} at RSI {} or lower",
                    format::quantity(value)
                )
            }
            Trigger::RsiAtLeast { value, .. } => {
                trf!(
                    "{name} RSI {} 이상 {side}",
                    "{side} {name} at RSI {} or higher",
                    format::quantity(value)
                )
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
            trf!(
                "{name} 현재가가 {} 이하가 되면",
                "When the price of {name} is {} or lower",
                money(price)
            )
        }
        Trigger::PriceAtLeast(price) => {
            trf!(
                "{name} 현재가가 {} 이상이 되면",
                "When the price of {name} is {} or higher",
                money(price)
            )
        }
        Trigger::Bracket {
            stop_loss,
            take_profit,
        } => trf!(
            "{name} 현재가가 {} 이하로 내려가거나 {} 이상으로 오르면",
            "When the price of {name} falls to {} or lower or rises to {} or higher",
            money(stop_loss),
            money(take_profit)
        ),
        Trigger::GoldenCross { short, long } => {
            trf!(
                "{name}의 {short}일 평균선이 {long}일 평균선을 위로 지나면",
                "When the {short}-day average of {name} crosses above its {long}-day \
                 average"
            )
        }
        Trigger::DeadCross { short, long } => {
            trf!(
                "{name}의 {short}일 평균선이 {long}일 평균선을 아래로 지나면",
                "When the {short}-day average of {name} crosses below its {long}-day \
                 average"
            )
        }
        Trigger::RsiAtMost { period, value } => {
            let value = format::quantity(value);
            trf!(
                "{name}의 {period}일 RSI가 {value} 이하가 되면",
                "When the {period}-day RSI of {name} is {value} or lower"
            )
        }
        Trigger::RsiAtLeast { period, value } => {
            let value = format::quantity(value);
            trf!(
                "{name}의 {period}일 RSI가 {value} 이상이 되면",
                "When the {period}-day RSI of {name} is {value} or higher"
            )
        }
    };
    let shares = own::shares(draft.quantity);
    let object = particle(&shares, "을", "를");
    let how = match (draft.trigger, draft.price, draft.profit_price()) {
        (Trigger::Bracket { .. }, OrderPrice::Limit(loss), OrderPrice::Limit(profit)) => trf!(
            "손절은 {}, 익절은 {}에 지정가로",
            "with a limit of {} for the stop-loss and {} for the take-profit",
            money(loss),
            money(profit)
        ),
        (_, OrderPrice::Market, _) => tr!("시장가로", "at the market price").into(),
        (_, OrderPrice::Limit(price), _) => {
            trf!("{}에 지정가로", "with a limit of {}", money(price))
        }
    };
    let side = format::side(draft.side);
    let low = side.to_lowercase();
    trf!(
        "{when} {shares}{object} {how} {side}합니다.",
        "{when}, {low} {shares} {how}."
    )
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
        width: if editor.confirming.is_some() {
            480.0
        } else {
            860.0
        },
        from,
        is_new,
        keeps_input: true,
        top: None,
    };
    editor.take_answer(cx.store);
    let shown = sheet::show(ctx, "rule", sheet, |ui| {
        let is_confirming = editor.confirming.is_some();
        sheet::scroll(ui, is_confirming, sheet::room(ctx), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
            match editor.confirming.take() {
                Some(proposal) => confirm(ui, cx, editor, proposal),
                None => form(ui, cx, editor),
            }
        })
    });
    let stays = shown.inner && !shown.is_left;
    if !stays {
        editor.cancel(cx);
    }
    stays
}

/// Whose money a rule moves, and how long it works.
fn mode_line(ui: &mut Ui, is_live: bool) {
    let about = match is_live {
        true => tr!(
            "실제 돈으로 주문하고, 앱을 꺼도 계속 작동합니다",
            "Orders with real money, and goes on even if the app is closed"
        ),
        false => tr!(
            "실제 주문이 아니며, 앱이 켜져 있는 동안만 작동합니다",
            "Not real orders, and only works while the app is running"
        ),
    };
    chrome::mode_line(ui, is_live, about);
}

fn form(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor) -> bool {
    /// The width of the list of templates.
    const TEMPLATES: f32 = 256.0;
    const BETWEEN: f32 = 44.0;
    let stays = !sheet::head(ui, tr!("새 자동매매 규칙", "New rule"));
    mode_line(ui, cx.store.mode == TradeMode::Live);
    ui.add_space(6.0);
    // What to wait for on the left, its values and the button on the right.
    let whole = ui.available_rect_before_wrap();
    let left = whole.with_max_x(whole.left() + TEMPLATES);
    let list = inside(ui, "templates", left, Layout::default(), |ui| {
        templates(ui, editor);
        ui.min_rect().height()
    });
    let right = whole.with_min_x(left.right() + BETWEEN);
    let (height, is_made) = inside(ui, "values", right, Layout::default(), |ui| {
        let is_made = fields(ui, cx, editor);
        (ui.min_rect().height(), is_made)
    });
    ui.allocate_exact_size(vec2(whole.width(), height.max(list)), Sense::hover());
    stays && !is_made
}

/// Returns whether the rule has been created.
fn fields(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor) -> bool {
    let store = cx.store;
    let today = cx.now.date_naive();
    stock(ui, store, editor);
    if ai::is_on(store) {
        wish(ui, cx, editor);
    }
    values(ui, store, editor, today);
    let draft = editor.draft(store, today);
    preview(ui, store, editor, draft.as_ref().map_err(|e| *e));
    let is_live = store.mode == TradeMode::Live;
    let (text, emphasis) = match is_live {
        true => (
            tr!("다음: 실거래 규칙 확인", "Next: review live rule"),
            Emphasis::Normal,
        ),
        false => (
            tr!("모의 규칙 만들기", "Create paper rule"),
            Emphasis::Primary,
        ),
    };
    let button = Button::new(text)
        .emphasis(emphasis)
        .enabled(draft.is_ok())
        .large()
        .width(ui.available_width());
    let (true, Ok(draft)) = (button.show(ui).clicked(), draft) else {
        return false;
    };
    if is_live {
        // An answer that comes from now on has nothing to fill in any more.
        editor.cancel(cx);
        editor.confirming = Some(Proposal::new(draft));
        return false;
    }
    cx.send(Command::CreateRule(draft));
    true
}

/// A sentence that the assistant turns into values of the form below. It creates nothing.
fn wish(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor) {
    const BUTTON: f32 = 104.0;
    let store = cx.store;
    let size = vec2(ui.available_width(), FIELD);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let job = editor.wish.asked.as_ref();
    let job = job.and_then(|task| ai::find(store, task));
    let passed = job.map(|job| ai::duration(ai::seconds(ui.ctx(), cx.now, job)));
    let place = rect.with_max_x(rect.right() - BUTTON - 8.0);
    let field = Field {
        hint: match editor.currency() {
            Currency::Usd => tr!(
                "말로 적기: 150달러까지 떨어지면 10주 매수",
                "In words: buy 10 shares if it falls to $150"
            ),
            Currency::Krw => tr!(
                "말로 적기: 7만원까지 떨어지면 10주 매수",
                "In words: buy 10 shares if it falls to ₩70,000"
            ),
        },
        unit: passed.as_deref().unwrap_or_default(),
        inset: [40.0, 14.0],
        ..Field::new(
            tr!("규칙을 말로 적기", "Describe the rule in words"),
            place.width(),
        )
    };
    let response = field.put(ui, Id::new("rule wish"), place, &mut editor.wish.text);
    let is_entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let at = pos2(place.left() + 20.0, place.center().y);
    let color = match job {
        Some(_) => theme::text(),
        None => theme::muted(),
    };
    paint_icon(ui.painter(), at, 16.0, Icon::Sparkle, color);
    let text = editor.wish.text.trim().to_owned();
    let is_ready = job.is_some() || !text.is_empty();
    let place = rect.with_min_x(rect.right() - BUTTON);
    let is_clicked = inside(ui, "fill in", place, Layout::default(), |ui| {
        let (text, name) = match job {
            Some(_) => (
                tr!("취소", "Cancel"),
                tr!("양식 채우기 취소", "Cancel filling in"),
            ),
            None => (
                tr!("양식 채우기", "Fill in"),
                tr!("AI로 양식 채우기", "Fill in with AI"),
            ),
        };
        let button = Button::new(text).named(name).width(BUTTON).height(FIELD);
        button.enabled(is_ready).show(ui).clicked()
    });
    match job {
        Some(_) if is_clicked => editor.cancel(cx),
        None if is_ready && (is_clicked || is_entered) => {
            let task = AiTask::Rule(editor.symbol.clone(), text);
            cx.act(Act::Explain(task.clone()));
            editor.wish = Wish {
                text: std::mem::take(&mut editor.wish.text),
                asked: Some(task),
                ..Wish::default()
            };
        }
        _ => {}
    }
    if let Some(problem) = &editor.wish.problem {
        note(ui, problem, Note::Problem);
    } else if let Some(name) = &editor.wish.filled_by {
        let text = trf!(
            "AI({name})가 아래 양식을 채웠습니다. 값이 맞는지 확인한 뒤 만들어 주세요.",
            "AI ({name}) has filled in the form below. Check the values before you \
                 create the rule."
        );
        point(ui, Icon::Check, &text);
    }
}

/// What a rule for real money means, and the slide that creates it.
fn confirm(ui: &mut Ui, cx: &mut Cx, editor: &mut Editor, mut proposal: Proposal) -> bool {
    let stays = !sheet::head(ui, tr!("실거래 규칙 확인", "Review live rule"));
    mode_line(ui, true);
    let draft = &proposal.draft;
    said(ui, &sentence(draft, cx.store.name(&draft.symbol)), 20.0);
    amounts(ui, cx.store, &proposal);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        let until = format::full_day(draft.until);
        let once = match draft.trigger.is_daily() {
            // The broker looks at it every day, until the app takes it back after its order.
            true => tr!(
                "앱이 켜져 있으면 한 번 주문하고 끝납니다",
                "it ends after one order if the app is running"
            ),
            false => tr!("한 번 주문하면 끝납니다", "it ends after one order"),
        };
        for (icon, text) in [
            (
                Icon::Bolt,
                tr!(
                    "앱을 닫거나 컴퓨터를 꺼도 계속 실행됩니다. 규칙은 토스증권에 등록됩니다.",
                    "It goes on even if the app is closed or the computer is off. The \
                     rule is registered at Toss Securities."
                )
                .into(),
            ),
            (
                Icon::Warning,
                tr!(
                    "조건이 맞으면 다시 묻지 않고 실제 돈으로 주문합니다.",
                    "Once the condition is met, it orders with real money without asking \
                     again."
                )
                .into(),
            ),
            (
                Icon::Clock,
                trf!(
                    "{until}까지 기다리며, {once}.",
                    "It waits until {until}, and {once}."
                ),
            ),
            (
                Icon::Stop,
                tr!(
                    "'모두 중지'를 누르면 이 규칙도 멈춥니다.",
                    "'Stop all' pauses this rule as well."
                )
                .into(),
            ),
        ] {
            point(ui, icon, &text);
        }
        session_note(ui, draft);
    });
    let text = trf!(
        "밀어서 {} 규칙 시작",
        "Slide to start {} rule",
        order_name(TradeMode::Live, draft.side).to_lowercase()
    );
    if start(ui, cx, &mut proposal, &text) {
        cx.send(Command::CreateRule(proposal.draft));
        return false;
    }
    let back = Button::new(tr!("뒤로", "Back")).width(ui.available_width());
    if !back.show(ui).clicked() {
        editor.confirming = Some(proposal);
    }
    stays
}

/// The broker waits for an American price at any time, but doesn't take every order at any time.
/// Only sales are at the market price.
fn session_note(ui: &mut Ui, draft: &RuleDraft) {
    let is_american = draft.symbol.country() == Country::Us;
    let is_market = (draft.side, draft.price) == (Side::Sell, OrderPrice::Market);
    if is_american && !draft.trigger.is_daily() {
        let text = match is_market {
            true => tr!(
                "정규장이 아닐 때 조건이 맞으면 시장가 주문이 거부될 수 있습니다.",
                "If the condition is met outside the regular session, the market order \
                 may be refused."
            ),
            false => tr!(
                "정규장이 아닐 때도 조건이 맞으면 주문하고, 그때 체결될 수 있습니다.",
                "It also orders if the condition is met outside the regular session, and \
                 may be filled then."
            ),
        };
        point(ui, Icon::Info, text);
    }
}

/// A paused rule for real money goes on, which is as serious as a new one. Returns whether the
/// sheet stays.
pub(super) fn resume(
    ctx: &Context,
    cx: &mut Cx,
    (id, proposal): (&str, &mut Proposal),
    is_new: bool,
    from: Option<Rect>,
) -> bool {
    let sheet = Sheet {
        width: 440.0,
        from,
        is_new,
        keeps_input: false,
        top: None,
    };
    let shown = sheet::show(ctx, "resume", sheet, |ui| {
        sheet::scroll(ui, "contents", sheet::room(ctx), |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
            let stays = !sheet::head(
                ui,
                tr!(
                    "실거래 규칙을 다시 시작할까요?",
                    "Start the live rule again?"
                ),
            );
            chrome::order_line(ui, true);
            let draft = &proposal.draft;
            said(ui, &sentence(draft, cx.store.name(&draft.symbol)), 18.0);
            amounts(ui, cx.store, proposal);
            let about = tr!(
                "앱을 닫아도 계속 실행되고, 조건이 맞으면 다시 묻지 않고 실제 돈으로 주문합니다.",
                "It goes on even if the app is closed, and orders with real money \
                     without asking again once the condition is met."
            );
            point(ui, Icon::Bolt, about);
            session_note(ui, &proposal.draft);
            if start(
                ui,
                cx,
                proposal,
                tr!("밀어서 실거래 규칙 시작", "Slide to start live rule"),
            ) {
                cx.send(Command::SetRuleActive(id.to_owned(), true));
                return false;
            }
            stays
        })
    });
    shown.inner && !shown.is_left
}

/// What the order comes to, or both orders of a bracket.
fn amounts(ui: &mut Ui, store: &Store, proposal: &Proposal) {
    let rate = store.portfolio_of(TradeMode::Live).and_then(|p| p.usd_krw);
    let text = |ticket: &RuleTicket, amount: Option<Decimal>| {
        let amount = amount?;
        let text = own::sum(ticket.currency, amount);
        let won = match ticket.currency {
            Currency::Usd => rate.and_then(|rate| amount.checked_mul(rate)),
            Currency::Krw => None,
        };
        Some(match won {
            Some(won) => format!("{text} · {}", own::sum(Currency::Krw, won.round())),
            None => text,
        })
    };
    let row = |ui: &mut Ui, label: &str, amount: fn(&RuleTicket) -> Option<Decimal>| {
        let ticket = proposal.ticket.as_ref();
        match ticket.map(|ticket| text(ticket, amount(ticket))) {
            Some(Some(text)) => page::fact(ui, label, &text, theme::text()),
            Some(None) => page::fact(ui, label, tr!("알 수 없음", "Unknown"), theme::muted()),
            None => page::fact(ui, label, tr!("확인하는 중", "Checking"), theme::muted()),
        };
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Trigger::Bracket { .. } = proposal.draft.trigger {
            row(
                ui,
                tr!(
                    "손절 예상 금액 (수수료·세금 제외)",
                    "Stop-loss estimate (before fees and taxes)"
                ),
                |t| t.amount,
            );
            row(
                ui,
                tr!(
                    "익절 예상 금액 (수수료·세금 제외)",
                    "Take-profit estimate (before fees and taxes)"
                ),
                |t| t.profit_amount,
            );
        } else {
            row(
                ui,
                tr!(
                    "예상 금액 (수수료·세금 제외)",
                    "Estimated amount (before fees and taxes)"
                ),
                |t| t.amount,
            );
        }
    });
}

/// What speaks against the rule and what to know about it, and the slide that starts it if it
/// can start. Returns whether it was pulled.
fn start(ui: &mut Ui, cx: &mut Cx, proposal: &mut Proposal, text: &str) -> bool {
    let is_late = proposal.ask(ui, cx);
    let blocks = proposal.ticket.iter().flat_map(|t| &t.blocks);
    for text in blocks {
        note(ui, text, Note::Block);
    }
    let warnings = proposal.ticket.iter().flat_map(|t| &t.warnings);
    for text in warnings {
        note(ui, text, Note::Warning);
    }
    if is_late {
        let text = tr!(
            "규칙을 확인하지 못했습니다. 확인한 뒤에 시작할 수 있습니다.",
            "Couldn't check the rule. It can be started once it is checked."
        );
        note(ui, text, Note::Problem);
        let button = Button::new(tr!("다시 확인하기", "Check again"))
            .icon(Icon::Refresh)
            .large();
        if button.width(ui.available_width()).show(ui).clicked() {
            proposal.asked_at = None;
        }
        return false;
    }
    if proposal
        .ticket
        .as_ref()
        .is_some_and(|t| !t.blocks.is_empty())
    {
        return false;
    }
    // A pull belongs to the rule that it was begun for.
    let slide = ui.push_id(format!("{:?}", proposal.draft), |ui| {
        let is_checked = proposal.ticket.is_some();
        slide_to_confirm(ui, text, ui.available_width(), is_checked)
    });
    slide.inner
}

/// A sentence in letters that stand out.
fn said(ui: &mut Ui, text: &str, size: f32) {
    let width = ui.available_width();
    let galley = text::wrapped(ui, text, theme::semibold(size), width, 8);
    let size = vec2(width, galley.size().y + 6.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    ui.painter()
        .galley(rect.min + vec2(0.0, 3.0), galley, theme::text());
}

/// The first line of both halves of the form.
const HEAD: f32 = 40.0;

/// Which stock the rule is about. Only those that the user has to do with are offered, as
/// any other one can be chosen on the page below.
fn stock(ui: &mut Ui, store: &Store, editor: &mut Editor) {
    let name = store.name(&editor.symbol);
    let label = trf!("규칙의 종목: {name}", "Stock of the rule: {name}");
    let response = page::row(ui, "stock", HEAD, &label, |ui, rect, _| {
        let left = Align2::LEFT_CENTER;
        let mut right = rect.right();
        if let Some(quote) = store.quotes.get(&editor.symbol) {
            let price = format::money(editor.currency(), quote.price);
            let text = trf!("지금 {price}", "Now {price}");
            let galley = text::number(ui, &text, theme::regular(14.5));
            let at = rect.right_center();
            let end = Align2::RIGHT_CENTER;
            right = text::put(ui.painter(), at, end, galley, theme::muted()).left();
        }
        let symbol = text::line(ui, editor.symbol.as_str(), theme::regular(14.0));
        let room = right - rect.left() - symbol.size().x - 48.0;
        let font = theme::semibold(20.0);
        let (end, _) = text::paint_elided(ui, rect.left_center(), room, name, font, theme::text());
        let at = pos2(end.right() + 8.0, rect.center().y);
        let end = text::put(ui.painter(), at, left, symbol, theme::muted());
        let at = pos2(end.right() + 13.0, rect.center().y);
        paint_icon(ui.painter(), at, 12.0, Icon::Choose, theme::muted());
    });
    let held = store.portfolio_of(store.mode);
    let held = held.into_iter().flat_map(|p| &p.holdings);
    let mut all: Vec<(&Symbol, &str)> = held.map(|h| (&h.symbol, tr!("보유", "Holding"))).collect();
    for symbol in &store.watched {
        if all.iter().all(|(known, _)| *known != symbol) {
            all.push((symbol, tr!("관심", "Watchlist")));
        }
    }
    all.sort_by_key(|(symbol, _)| symbol.country() == Country::Kr);
    menus::menu(
        &response,
        tr!("종목 고르기", "Choose a stock"),
        RectAlign::BOTTOM_START,
        |ui| {
            for (symbol, note) in all {
                let is_chosen = *symbol == editor.symbol;
                if menus::choice(ui, store.name(symbol), note, is_chosen).clicked() && !is_chosen {
                    let template = editor.template;
                    let text = std::mem::take(&mut editor.wish.text);
                    *editor = Editor::new(store, symbol);
                    editor.choose(template);
                    editor.wish.text = text;
                }
            }
        },
    );
}

/// Those that follow the price, and below them those that are checked once a day.
fn templates(ui: &mut Ui, editor: &mut Editor) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for (when, list) in [
        (
            tr!(
                "장이 열려 있는 동안 계속 확인",
                "Checked while the market is open"
            ),
            &BY_PRICE[..],
        ),
        (
            tr!(
                "하루 한 번, 장 마감 전에 확인",
                "Checked once a day before the close"
            ),
            &DAILY[..],
        ),
    ] {
        // As high as the line with the stock beside the first one.
        let size = vec2(ui.available_width(), HEAD);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, when));
        let (at, font) = (rect.left_center(), theme::regular(13.0));
        text::paint(ui, at, Align2::LEFT_CENTER, when, font, theme::muted());
        for template in list {
            if template_row(ui, *template, editor.template == *template) {
                editor.choose(*template);
            }
        }
    }
}

fn template_row(ui: &mut Ui, template: Template, is_chosen: bool) -> bool {
    const HEIGHT: f32 = 50.0;
    let name = format!("{}: {}", template.title(), template.about());
    let id = ("template", template);
    let response = page::choice_row(ui, id, HEIGHT, &name, is_chosen, |ui, rect, on| {
        let place = Align2::LEFT_CENTER.anchor_size(rect.left_center(), vec2(44.0, 26.0));
        let color = theme::data().lerp_to_gamma(theme::text(), on);
        sketch(ui, place, template, color);
        let left = place.right() + 16.0;
        let room = rect.right() - left;
        let at = pos2(left, rect.center().y - 9.5);
        text::paint_choice(ui, at, room, template.title(), 14.5, on);
        let at = pos2(left, rect.center().y + 10.0);
        let font = theme::regular(13.0);
        text::paint_elided(ui, at, room, template.about(), font, theme::muted());
    });
    response.clicked()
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
        let line = Stroke::new(1.0, theme::data());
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
const FIELD: f32 = 40.0;

/// Fields next to each other with their names above. `widths` are shares of the room.
fn labeled(ui: &mut Ui, names: &[&str], widths: &[f32], mut add: impl FnMut(&mut Ui, usize, Rect)) {
    const SPACE: f32 = 16.0;
    let size = vec2(ui.available_width(), LABEL + FIELD);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let whole: f32 = widths.iter().sum();
    let room = rect.width() - (widths.len() - 1) as f32 * SPACE;
    let mut left = rect.left();
    for (i, (name, width)) in names.iter().zip(widths).enumerate() {
        let width = room * width / whole;
        let at = pos2(left, rect.top() + 8.0);
        let font = theme::regular(13.0);
        text::paint_elided(ui, at, width, name, font, theme::muted());
        let place = Rect::from_min_size(pos2(left, rect.top() + LABEL), vec2(width, FIELD));
        add(ui, i, place);
        left += width + SPACE;
    }
}

/// A few choices at the place of a field.
fn put_words<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    rect: Rect,
    value: &mut T,
    choices: &[Choice<T>],
) {
    let place = rect.with_min_x(rect.left() + AROUND_WORD);
    words(ui, name, (place, Align::Min), value, choices);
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
            trf!(
                " (지금보다 {})",
                " ({} from now)",
                format::signed_percent(rate)
            )
        }
        Some(_) => tr!(" (지금과 같음)", " (same as now)").into(),
        None => String::new(),
    }
}

fn money_field<'a>(name: &'a str, currency: Currency, width: f32) -> Field<'a> {
    Field {
        is_number: true,
        unit: match currency {
            Currency::Krw => tr!("원", "₩"),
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
            let name = trf!(
                "기준 가격{}",
                "Trigger price{}",
                distance(store, editor, &editor.price)
            );
            labeled(ui, &[&name], &[1.0], |ui, _, rect| {
                let field = money_field(tr!("기준 가격", "Trigger price"), currency, rect.width());
                field.put(ui, id.with("price"), rect, &mut editor.price);
            });
        }
        Bracket => {
            let stop = trf!(
                "손절 가격{}",
                "Stop-loss price{}",
                distance(store, editor, &editor.stop)
            );
            let take = trf!(
                "익절 가격{}",
                "Take-profit price{}",
                distance(store, editor, &editor.take)
            );
            labeled(ui, &[&stop, &take], &[1.0, 1.0], |ui, i, rect| match i {
                0 => {
                    let field =
                        money_field(tr!("손절 가격", "Stop-loss price"), currency, rect.width());
                    field.put(ui, id.with("stop"), rect, &mut editor.stop);
                }
                _ => {
                    let field = money_field(
                        tr!("익절 가격", "Take-profit price"),
                        currency,
                        rect.width(),
                    );
                    field.put(ui, id.with("take"), rect, &mut editor.take);
                }
            });
        }
        Golden | Dead => averages(ui, editor),
        RsiLow | RsiHigh => {
            let names = [
                tr!("RSI 기준값 (0~100)", "RSI level (0–100)"),
                tr!("RSI 기간", "RSI period"),
            ];
            labeled(ui, &names, &[1.0, 1.0], |ui, i, rect| match i {
                0 => {
                    let field = Field {
                        is_number: true,
                        ..Field::new(tr!("RSI 기준값", "RSI level"), rect.width())
                    };
                    field.put(ui, id.with("rsi"), rect, &mut editor.rsi);
                }
                _ => {
                    let mut choices = vec![
                        Choice::new(9, tr!("9일", "9 days")),
                        Choice::new(14, tr!("14일", "14 days")),
                        Choice::new(21, tr!("21일", "21 days")),
                    ];
                    let other = trf!("{}일", "{} days", editor.period);
                    if choices.iter().all(|c| c.value != editor.period) {
                        choices.push(Choice::new(editor.period, &other));
                    }
                    put_words(ui, "period", rect, &mut editor.period, &choices);
                }
            });
        }
    }
    match editor.template {
        Bracket => sales(ui, editor, currency, !editor.is_limit_only(store)),
        _ => order(ui, editor, currency),
    }
    ending(ui, editor, today);
}

fn averages(ui: &mut Ui, editor: &mut Editor) {
    labeled(
        ui,
        &[tr!("짧은 평균선과 긴 평균선", "Short and long average")],
        &[1.0],
        |ui, _, rect| {
            let mut choices = vec![
                Choice::new((5, 20), tr!("5일·20일", "5/20 days")),
                Choice::new((20, 60), tr!("20일·60일", "20/60 days")),
                Choice::new((60, 120), tr!("60일·120일", "60/120 days")),
            ];
            let (short, long) = editor.averages;
            let other = trf!("{short}일·{long}일", "{short}/{long} days");
            if choices.iter().all(|c| c.value != editor.averages) {
                choices.push(Choice::new(editor.averages, &other));
            }
            put_words(ui, "averages", rect, &mut editor.averages, &choices);
        },
    );
}

/// What can't be chosen, at the place where a field would be.
fn still(ui: &Ui, rect: Rect, text: &str) {
    let (at, font) = (rect.left_center(), theme::regular(14.0));
    text::paint_elided(ui, at, rect.width(), text, font, theme::text());
}

fn order(ui: &mut Ui, editor: &mut Editor, currency: Currency) {
    let id = Id::new("rule form");
    let names = [
        tr!("무엇을 하나", "Side"),
        tr!("수량", "Quantity"),
        tr!("주문 방식", "Order type"),
        tr!("주문 가격", "Order price"),
    ];
    labeled(ui, &names, &[1.0, 0.8, 1.1, 1.0], |ui, i, rect| match i {
        0 if editor.template == Bracket => still(ui, rect, tr!("매도", "Sell")),
        0 => {
            let sides = [
                Choice::new(Side::Buy, tr!("매수", "Buy")).color(theme::up()),
                Choice::new(Side::Sell, tr!("매도", "Sell")).color(theme::down()),
            ];
            put_words(ui, "side", rect, &mut editor.side, &sides);
        }
        1 => shares(ui, rect, editor),
        2 => kind(ui, rect, editor),
        _ if editor.is_market => still(ui, rect, tr!("그때의 가격", "Price at that time")),
        _ => {
            let field = money_field(
                tr!("규칙 주문 가격", "Order price of the rule"),
                currency,
                rect.width(),
            );
            field.put(ui, id.with("limit"), rect, &mut editor.limit);
        }
    });
}

fn shares(ui: &mut Ui, rect: Rect, editor: &mut Editor) {
    let field = Field {
        is_number: true,
        unit: tr!("주", "sh"),
        ..Field::new(tr!("규칙 수량", "Quantity of the rule"), rect.width())
    };
    let id = Id::new("rule form").with("shares");
    field.put(ui, id, rect, &mut editor.shares);
}

fn kind(ui: &mut Ui, rect: Rect, editor: &mut Editor) {
    let kinds = [
        Choice::new(true, tr!("시장가", "Market")),
        Choice::new(false, tr!("지정가", "Limit")),
    ];
    put_words(ui, "kind", rect, &mut editor.is_market, &kinds);
}

/// The two orders of a bracket, each with a price of its own. That both sell is in its name.
fn sales(ui: &mut Ui, editor: &mut Editor, currency: Currency, can_be_market: bool) {
    let id = Id::new("rule form");
    let names = [
        tr!("수량", "Quantity"),
        tr!("주문 방식", "Order type"),
        tr!("손절 주문 가격", "Stop-loss order at"),
        tr!("익절 주문 가격", "Take-profit order at"),
    ];
    labeled(ui, &names, &[0.8, 1.1, 1.0, 1.0], |ui, i, rect| match i {
        0 => shares(ui, rect, editor),
        1 if !can_be_market => still(ui, rect, tr!("지정가", "Limit")),
        1 => kind(ui, rect, editor),
        _ if can_be_market && editor.is_market => {
            still(ui, rect, tr!("그때의 가격", "Price at that time"))
        }
        i => {
            // Empty it is the price that is waited for.
            let (name, hint, text) = match i {
                2 => (
                    tr!("손절 주문 가격", "Stop-loss order price"),
                    &editor.stop,
                    &mut editor.loss,
                ),
                _ => (
                    tr!("익절 주문 가격", "Take-profit order price"),
                    &editor.take,
                    &mut editor.profit,
                ),
            };
            let field = Field {
                hint,
                ..money_field(name, currency, rect.width())
            };
            field.put(ui, id.with(name), rect, text);
        }
    });
}

fn ending(ui: &mut Ui, editor: &mut Editor, today: NaiveDate) {
    let until = editor.until.day(today);
    let term = trf!("기간 ({}까지)", "Term (until {})", format::short_day(until));
    labeled(
        ui,
        &[
            &term,
            tr!("이름 (비워 두면 자동)", "Name (empty: automatic)"),
        ],
        &[1.9, 1.0],
        |ui, i, rect| {
            if i == 1 {
                let field = Field::new(tr!("규칙 이름", "Name of the rule"), rect.width());
                field.put(ui, Id::new("rule name"), rect, &mut editor.name);
                return;
            }
            let mut choices: Vec<Choice<Until>> = [
                (1, tr!("1개월", "1 mo")),
                (3, tr!("3개월", "3 mo")),
                (6, tr!("6개월", "6 mo")),
                (12, tr!("1년", "1 yr")),
            ]
            .map(|(count, text)| Choice::new(Until::Months(count), text))
            .into();
            let text;
            if let Until::Day(day) = editor.until {
                // The whole date is in the label above.
                text = trf!("{}.{}까지", "to {}/{}", day.month(), day.day());
                choices.push(Choice::new(editor.until, &text));
            }
            put_words(ui, "until", rect, &mut editor.until, &choices);
        },
    );
}

fn preview(ui: &mut Ui, store: &Store, editor: &Editor, draft: Result<&RuleDraft, &'static str>) {
    match draft {
        Ok(draft) => said(ui, &sentence(draft, store.name(&editor.symbol)), 16.0),
        Err(missing) => note(ui, missing, Note::Hint),
    }
}

#[cfg(test)]
mod tests {
    use vs_core::rust_decimal::dec;
    use vs_core::sample::{self, SampleService};
    use vs_core::{Language, OrderPrice, Service, speak_here};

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
            profit_limit: None,
            until: sample::now().date_naive(),
        };
        assert_eq!(
            sentence(&draft, "엔비디아"),
            "엔비디아 현재가가 $150.00 이하가 되면 10주를 시장가로 매수합니다."
        );
        let bracket = RuleDraft {
            trigger: Trigger::Bracket {
                stop_loss: dec!(150),
                take_profit: dec!(200),
            },
            side: Side::Sell,
            price: OrderPrice::Limit(dec!(149)),
            profit_limit: Some(dec!(199.5)),
            ..draft
        };
        assert_eq!(
            sentence(&bracket, "엔비디아"),
            "엔비디아 현재가가 $150.00 이하로 내려가거나 $200.00 이상으로 오르면 10주를 손절은 \
             $149.00, 익절은 $199.50에 지정가로 매도합니다."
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
            profit_limit: None,
            until: today + vs_core::chrono::Duration::days(45),
        };
        editor.fill(&draft);
        assert_eq!(editor.draft(&store, today), Ok(draft.clone()));
        let bracket = RuleDraft {
            trigger: Trigger::Bracket {
                stop_loss: dec!(210),
                take_profit: dec!(260),
            },
            side: Side::Sell,
            price: OrderPrice::Limit(dec!(209)),
            profit_limit: Some(dec!(259)),
            ..draft
        };
        editor.fill(&bracket);
        assert_eq!(editor.draft(&store, today), Ok(bracket));
    }

    #[test]
    fn no_order_of_a_bracket_waits_above_the_price_that_starts_it() {
        let store = store();
        let today = sample::now().date_naive();
        let mut editor = Editor::new(&store, &Symbol::new("AAPL"));
        editor.choose(Bracket);
        editor.is_market = false;
        (editor.stop, editor.take) = ("210".into(), "260".into());
        for (loss, profit, is_right) in [
            ("", "", true),
            ("209", "259", true),
            ("211", "", false),
            ("", "261", false),
            ("0", "", false),
        ] {
            (editor.loss, editor.profit) = (loss.into(), profit.into());
            assert_eq!(
                editor.draft(&store, today).is_ok(),
                is_right,
                "{loss} {profit}"
            );
        }
    }

    #[test]
    fn a_rule_is_an_english_sentence() {
        speak_here(Language::English);
        let store = store();
        let today = sample::now().date_naive();
        let mut editor = Editor::new(&store, &Symbol::new("NVDA"));
        editor.choose(Fall);
        editor.price = "150".into();
        let draft = editor.draft(&store, today).unwrap();
        assert_eq!(draft.name, "Buy NVIDIA at $150.00 or lower");
        assert_eq!(
            sentence(&draft, "NVIDIA"),
            "When the price of NVIDIA is $150.00 or lower, buy 1 share at the market price."
        );
        for template in BY_PRICE.into_iter().chain(DAILY) {
            editor.choose(template);
            let draft = editor.draft(&store, today).unwrap();
            let text = sentence(&draft, "NVIDIA") + &draft.name;
            assert!(text.is_ascii() && text.contains("NVIDIA"), "{text}");
        }
    }

    /// The history of a rule as `vs-toss` writes it. The prices stay, as everybody knows them.
    #[test]
    fn an_english_history_hides_amounts() {
        speak_here(Language::English);
        own::hide(true);
        for (text, seen) in [
            (
                "Price $149.50, trigger $150.00 or lower. Paper buy of 3 shares filled",
                "Price $149.50, trigger $150.00 or lower. Paper buy of •••• filled",
            ),
            (
                "Registered at Toss Securities. It only orders while you hold 12 shares and at a \
                 price of $172.10 or lower.",
                "Registered at Toss Securities. It only orders while you hold •••• and at a price \
                 of $172.10 or lower.",
            ),
            (
                "The number of shares you hold changed from 12 shares to 1 share, so it doesn't \
                 order any more.",
                "The number of shares you hold changed from •••• to ••••, so it doesn't order any \
                 more.",
            ),
            (
                "Apple Inc, buy 3 shares, limit $190.00: 2 shares, average price $189.50",
                "Apple Inc, buy ••••, limit $190.00: ••••, average price $189.50",
            ),
            (
                "Buy NVIDIA at $150.00 or lower",
                "Buy NVIDIA at $150.00 or lower",
            ),
        ] {
            assert_eq!(own::told(text), seen);
        }
    }
}
